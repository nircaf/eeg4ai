//! A small typed data frame for the statistics module: CSV / TSV / Parquet in, numeric or text
//! columns out (a column is numeric when every non-missing cell parses as a number).

use anyhow::{bail, Context, Result};
use arrow::array::{Array, Float32Array, Float64Array, Int32Array, Int64Array, StringArray};
use arrow::datatypes::DataType;
use std::path::Path;

#[derive(Clone, Debug)]
pub enum Column {
    Num(Vec<f64>),
    Str(Vec<Option<String>>),
}

impl Column {
    pub fn len(&self) -> usize {
        match self {
            Column::Num(v) => v.len(),
            Column::Str(v) => v.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Cell as text (numbers formatted without a trailing `.0` when integral).
    pub fn text(&self, i: usize) -> Option<String> {
        match self {
            Column::Num(v) => {
                let x = v[i];
                if x.is_nan() {
                    None
                } else if x.fract() == 0.0 && x.abs() < 1e15 {
                    Some(format!("{}", x as i64))
                } else {
                    Some(format!("{x}"))
                }
            }
            Column::Str(v) => v[i].clone(),
        }
    }
    pub fn num(&self, i: usize) -> f64 {
        match self {
            Column::Num(v) => v[i],
            Column::Str(v) => v[i].as_deref().and_then(parse_num).unwrap_or(f64::NAN),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub names: Vec<String>,
    pub cols: Vec<Column>,
    pub n_rows: usize,
}

const MISSING: [&str; 12] = ["", "na", "n/a", "nan", "null", "none", ".", "-", "#n/a", "missing", "?", "nd"];

pub fn is_missing(s: &str) -> bool {
    MISSING.contains(&s.trim().to_ascii_lowercase().as_str())
}

pub fn parse_num(s: &str) -> Option<f64> {
    let t = s.trim();
    if is_missing(t) {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

impl Frame {
    pub fn col(&self, name: &str) -> Option<&Column> {
        self.idx(name).map(|i| &self.cols[i])
    }
    /// Column index by exact name, else case-insensitive / trimmed match.
    pub fn idx(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name).or_else(|| {
            let k = norm_name(name);
            self.names.iter().position(|n| norm_name(n) == k)
        })
    }

    pub fn read(path: &Path) -> Result<Frame> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        match ext.as_str() {
            "parquet" => read_parquet(path),
            "csv" | "tsv" | "txt" | "tab" => {
                let s = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
                Ok(parse_delimited(s.trim_start_matches('\u{feff}')))
            }
            "xlsx" | "xls" | "ods" => bail!("{}: save the sheet as CSV (File > Save As > CSV) and pass the .csv file", path.display()),
            _ => bail!("{}: unsupported table format (use .csv, .tsv or .parquet)", path.display()),
        }
    }
}

pub fn norm_name(s: &str) -> String {
    s.trim().to_ascii_lowercase().replace([' ', '-', '.'], "_")
}

fn split_line(line: &str, delim: char) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut q = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if q {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    q = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            q = true;
        } else if c == delim {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

/// Parse CSV / TSV / semicolon-separated text (delimiter sniffed from the header line).
pub fn parse_delimited(s: &str) -> Frame {
    let mut lines = s.lines().filter(|l| !l.trim().is_empty());
    let Some(header) = lines.next() else { return Frame::default() };
    let delim = [',', '\t', ';'].into_iter().max_by_key(|d| header.matches(*d).count()).unwrap_or(',');
    let names: Vec<String> = split_line(header, delim).into_iter().map(|h| h.trim().to_string()).collect();
    let mut cells: Vec<Vec<String>> = vec![vec![]; names.len()];
    let mut n = 0;
    for l in lines {
        let row = split_line(l, delim);
        for (j, c) in cells.iter_mut().enumerate() {
            c.push(row.get(j).map(|v| v.trim().to_string()).unwrap_or_default());
        }
        n += 1;
    }
    let cols = cells.into_iter().map(infer).collect();
    Frame { names, cols, n_rows: n }
}

fn infer(v: Vec<String>) -> Column {
    let numeric = v.iter().all(|s| is_missing(s) || parse_num(s).is_some()) && v.iter().any(|s| !is_missing(s));
    if numeric {
        Column::Num(v.iter().map(|s| parse_num(s).unwrap_or(f64::NAN)).collect())
    } else {
        Column::Str(v.into_iter().map(|s| if is_missing(&s) { None } else { Some(s) }).collect())
    }
}

fn read_parquet(path: &Path) -> Result<Frame> {
    let b = crate::recordings::combine_batches(&[path.to_path_buf()], None)?;
    let mut f = Frame { n_rows: b.num_rows(), ..Default::default() };
    for (field, col) in b.schema().fields().iter().zip(b.columns()) {
        let n = col.len();
        let c = match col.data_type() {
            DataType::Float64 => {
                let a = col.as_any().downcast_ref::<Float64Array>().unwrap();
                Column::Num((0..n).map(|i| if a.is_null(i) { f64::NAN } else { a.value(i) }).collect())
            }
            DataType::Float32 => {
                let a = col.as_any().downcast_ref::<Float32Array>().unwrap();
                Column::Num((0..n).map(|i| if a.is_null(i) { f64::NAN } else { a.value(i) as f64 }).collect())
            }
            DataType::Int64 => {
                let a = col.as_any().downcast_ref::<Int64Array>().unwrap();
                Column::Num((0..n).map(|i| if a.is_null(i) { f64::NAN } else { a.value(i) as f64 }).collect())
            }
            DataType::Int32 => {
                let a = col.as_any().downcast_ref::<Int32Array>().unwrap();
                Column::Num((0..n).map(|i| if a.is_null(i) { f64::NAN } else { a.value(i) as f64 }).collect())
            }
            _ => {
                let s = arrow::compute::cast(col, &DataType::Utf8)?;
                let a = s.as_any().downcast_ref::<StringArray>().unwrap();
                infer((0..n).map(|i| if a.is_null(i) { String::new() } else { a.value(i).to_string() }).collect())
            }
        };
        f.names.push(field.name().clone());
        f.cols.push(c);
    }
    Ok(f)
}

pub fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn fmt_num(x: f64) -> String {
    if x.is_nan() {
        String::new()
    } else {
        format!("{x}")
    }
}

/// Write rows of text cells as CSV.
pub fn write_csv(path: &Path, header: &[String], rows: &[Vec<String>]) -> Result<()> {
    let mut s = header.iter().map(|h| csv_escape(h)).collect::<Vec<_>>().join(",");
    s.push('\n');
    for r in rows {
        s.push_str(&r.iter().map(|c| csv_escape(c)).collect::<Vec<_>>().join(","));
        s.push('\n');
    }
    std::fs::write(path, s).with_context(|| format!("writing {}", path.display()))
}
