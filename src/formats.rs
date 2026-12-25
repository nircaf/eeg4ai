//! Input formats. Every command reads recordings through [`read_raw`] / [`read_info`]:
//!
//! | extension | format | notes |
//! |---|---|---|
//! | `.edf`, `.bdf` | EDF / EDF+ / BDF | MNE-identical decoding (`src/edf.rs`), annotations, measurement date |
//! | `.vhdr` (+ `.eeg`, `.vmrk`) | BrainVision | binary INT_16 / INT_32 / IEEE_FLOAT_32, multiplexed or vectorized, per-channel resolution and unit; markers become annotations. Passing the `.eeg` file works too (its `.vhdr` is found) |
//! | `.csv`, `.tsv`, `.txt` | delimited text | one column per channel, header row with channel names; optional time column (`time`, `time_s`, `t`, `seconds`, `timestamp`) gives the sampling rate |
//!
//! Text files: comma, tab, semicolon or whitespace separated (auto-detected). Leading `#` lines may set
//! `# sfreq = 256` and `# unit = uV` (V, mV, uV, nV). Without them the sampling rate comes from the time
//! column or `--sfreq`, and values are taken as microvolts (`--unit` to change), the usual unit of text
//! exports. All channels start as EEG; `rename_channels` then marks ECG / EOG / EMG by name, exactly as
//! for EDF.

use crate::edf::{EdfAnnotation, EdfInfo};
use crate::raw::{ChType, Raw};
use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// File extensions picked up when walking input folders (`.eeg` / `.vmrk` are reached via `.vhdr`).
pub const EXTENSIONS: [&str; 6] = ["edf", "bdf", "vhdr", "csv", "tsv", "txt"];

/// Defaults for text inputs without `# sfreq` / `# unit` lines (set from the CLI).
#[derive(Clone, Debug)]
pub struct TextDefaults {
    pub sfreq: Option<f64>,
    pub unit: String,
}

static TEXT: RwLock<Option<TextDefaults>> = RwLock::new(None);

pub fn set_text_defaults(sfreq: Option<f64>, unit: &str) {
    *TEXT.write().unwrap() = Some(TextDefaults { sfreq, unit: unit.to_string() });
}

fn text_defaults() -> TextDefaults {
    TEXT.read().unwrap().clone().unwrap_or(TextDefaults { sfreq: None, unit: "uV".into() })
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Whether a path is a recording neeg4speed reads (for folder walks).
pub fn is_recording(p: &Path) -> bool {
    let e = ext(p);
    if e == "eeg" {
        // a lone .eeg without its header is reported by read_raw; with a header the .vhdr is used
        return !p.with_extension("vhdr").exists() && !p.with_extension("VHDR").exists();
    }
    EXTENSIONS.contains(&e.as_str())
}

/// Resolve `x.eeg` to its BrainVision header.
fn header_of(p: &Path) -> Result<PathBuf> {
    for e in ["vhdr", "VHDR", "ahdr"] {
        let h = p.with_extension(e);
        if h.exists() {
            return Ok(h);
        }
    }
    bail!("{}: BrainVision data file without its .vhdr header next to it", p.display())
}

pub fn read_raw(path: &Path) -> Result<Raw> {
    match ext(path).as_str() {
        "edf" | "bdf" => crate::edf::read_edf(path),
        "vhdr" | "ahdr" => Ok(read_brainvision(path)?.0),
        "eeg" => Ok(read_brainvision(&header_of(path)?)?.0),
        "csv" | "tsv" | "txt" => Ok(read_text(path)?.0),
        e => bail!("{}: unsupported file type .{e} (supported: edf, bdf, vhdr/eeg, csv, tsv, txt)", path.display()),
    }
}

pub fn read_info(path: &Path) -> Result<EdfInfo> {
    match ext(path).as_str() {
        "edf" | "bdf" => crate::edf::read_edf_info(path),
        "vhdr" | "ahdr" => Ok(read_brainvision(path)?.1),
        "eeg" => Ok(read_brainvision(&header_of(path)?)?.1),
        "csv" | "tsv" | "txt" => Ok(read_text(path)?.1),
        e => bail!("{}: unsupported file type .{e}", path.display()),
    }
}

fn unit_scale(u: &str) -> Result<f64> {
    let u = u.trim().replace('µ', "u").replace('μ', "u");
    Ok(match u.as_str() {
        "" | "uV" | "uv" | "microvolt" | "microvolts" => 1e-6,
        "V" | "v" | "volt" | "volts" => 1.0,
        "mV" | "mv" => 1e-3,
        "nV" | "nv" => 1e-9,
        _ => bail!("unknown unit {u:?} (use V, mV, uV or nV)"),
    })
}

// ------------------------------------------------------------------------------------------------
// BrainVision

fn ini(text: &str) -> Vec<(String, String, String)> {
    // (section, key, value)
    let mut sec = String::new();
    let mut out = vec![];
    for l in text.lines() {
        let l = l.trim();
        if l.is_empty() || l.starts_with(';') {
            continue;
        }
        if l.starts_with('[') && l.ends_with(']') {
            sec = l[1..l.len() - 1].trim().to_lowercase();
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            out.push((sec.clone(), k.trim().to_string(), v.trim().to_string()));
        }
    }
    out
}

fn read_latin1(p: &Path) -> Result<String> {
    let b = std::fs::read(p).with_context(|| format!("read {}", p.display()))?;
    Ok(match String::from_utf8(b.clone()) {
        Ok(s) => s,
        Err(_) => b.iter().map(|&c| c as char).collect(),
    })
}

pub fn read_brainvision(vhdr: &Path) -> Result<(Raw, EdfInfo)> {
    let kv = ini(&read_latin1(vhdr)?);
    let get = |s: &str, k: &str| kv.iter().find(|(a, b, _)| a == s && b.eq_ignore_ascii_case(k)).map(|x| x.2.clone());
    let dir = vhdr.parent().unwrap_or(Path::new("."));
    let data_file = dir.join(get("common infos", "DataFile").ok_or_else(|| anyhow!("{}: no DataFile", vhdr.display()))?);
    let data_file = if data_file.exists() { data_file } else { vhdr.with_extension("eeg") };
    let fmt = get("common infos", "DataFormat").unwrap_or_else(|| "BINARY".into()).to_uppercase();
    if fmt != "BINARY" {
        bail!("{}: DataFormat={fmt} not supported (only BINARY)", vhdr.display());
    }
    let orient = get("common infos", "DataOrientation").unwrap_or_else(|| "MULTIPLEXED".into()).to_uppercase();
    let nch: usize = get("common infos", "NumberOfChannels").ok_or_else(|| anyhow!("no NumberOfChannels"))?.parse()?;
    let interval_us: f64 = get("common infos", "SamplingInterval").ok_or_else(|| anyhow!("no SamplingInterval"))?.parse()?;
    let sfreq = 1e6 / interval_us;
    let bin = get("binary infos", "BinaryFormat").unwrap_or_else(|| "INT_16".into()).to_uppercase();
    let (bps, dec): (usize, fn(&[u8]) -> f64) = match bin.as_str() {
        "INT_16" => (2, |b| i16::from_le_bytes([b[0], b[1]]) as f64),
        "UINT_16" => (2, |b| u16::from_le_bytes([b[0], b[1]]) as f64),
        "INT_32" => (4, |b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64),
        "IEEE_FLOAT_32" => (4, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64),
        f => bail!("{}: BinaryFormat={f} not supported", vhdr.display()),
    };
    let mut names = vec![];
    let mut scale = vec![];
    for i in 1..=nch {
        let v = get("channel infos", &format!("Ch{i}")).ok_or_else(|| anyhow!("no Ch{i} in [Channel Infos]"))?;
        // name,reference,resolution,unit  (commas inside names are written as \1)
        let f: Vec<String> = v.split(',').map(|s| s.replace("\\1", ",")).collect();
        let res: f64 = f.get(2).filter(|s| !s.trim().is_empty()).map(|s| s.trim().parse()).transpose()?.unwrap_or(1.0);
        let unit = f.get(3).map(|s| s.as_str()).unwrap_or("uV");
        names.push(f[0].trim().to_string());
        scale.push(res * unit_scale(unit)?);
    }
    let bytes = std::fs::read(&data_file).with_context(|| format!("read {}", data_file.display()))?;
    let n_times = bytes.len() / (bps * nch);
    let mut data = vec![vec![0.0; n_times]; nch];
    if orient == "VECTORIZED" {
        for (c, row) in data.iter_mut().enumerate() {
            let base = c * n_times * bps;
            for (t, x) in row.iter_mut().enumerate() {
                *x = dec(&bytes[base + t * bps..]) * scale[c];
            }
        }
    } else {
        for t in 0..n_times {
            let base = t * nch * bps;
            for (c, row) in data.iter_mut().enumerate() {
                row[t] = dec(&bytes[base + c * bps..]) * scale[c];
            }
        }
    }
    // markers
    let mut annotations = vec![];
    let mut meas_date = None;
    if let Some(m) = get("common infos", "MarkerFile") {
        let mp = dir.join(m);
        let mp = if mp.exists() { mp } else { vhdr.with_extension("vmrk") };
        if let Ok(txt) = read_latin1(&mp) {
            for (sec, _k, v) in ini(&txt) {
                if sec != "marker infos" {
                    continue;
                }
                let f: Vec<&str> = v.split(',').collect();
                if f.len() < 3 {
                    continue;
                }
                let pos: f64 = f[2].trim().parse().unwrap_or(1.0);
                let size: f64 = f.get(3).and_then(|s| s.trim().parse().ok()).unwrap_or(1.0);
                if f[0].trim().eq_ignore_ascii_case("New Segment") {
                    if let Some(d) = f.get(5).map(|s| s.trim()).filter(|s| s.len() >= 14 && *s != "00000000000000000000") {
                        meas_date = chrono::NaiveDateTime::parse_from_str(&d[..14], "%Y%m%d%H%M%S").ok();
                    }
                }
                let desc = if f[1].trim().is_empty() { f[0].trim().to_string() } else { format!("{}/{}", f[0].trim(), f[1].trim()) };
                annotations.push(EdfAnnotation {
                    onset: (pos - 1.0) / sfreq,
                    duration: if size > 1.0 { size / sfreq } else { 0.0 },
                    description: desc,
                    ch_names: vec![],
                });
            }
        }
    }
    let types = vec![ChType::Eeg; nch];
    let info = EdfInfo { meas_date, highpass: 0.0, lowpass: sfreq / 2.0, sfreq, n_times, ch_names: names.clone(), annotations };
    Ok((Raw { data, sfreq, ch_names: names, ch_types: types }, info))
}

/// Write a BrainVision triplet (IEEE_FLOAT_32, multiplexed, µV): `<stem>.vhdr/.eeg/.vmrk`.
pub fn write_brainvision(raw: &Raw, vhdr: &Path) -> Result<()> {
    use std::io::Write;
    let stem = vhdr.file_stem().unwrap().to_string_lossy().to_string();
    let mut h = format!(
        "Brain Vision Data Exchange Header File Version 1.0\n\n[Common Infos]\nCodepage=UTF-8\nDataFile={stem}.eeg\nMarkerFile={stem}.vmrk\nDataFormat=BINARY\nDataOrientation=MULTIPLEXED\nNumberOfChannels={}\nSamplingInterval={}\n\n[Binary Infos]\nBinaryFormat=IEEE_FLOAT_32\n\n[Channel Infos]\n",
        raw.ch_names.len(),
        1e6 / raw.sfreq
    );
    for (i, c) in raw.ch_names.iter().enumerate() {
        h.push_str(&format!("Ch{}={},,1,µV\n", i + 1, c.replace(',', "\\1")));
    }
    std::fs::write(vhdr, h)?;
    std::fs::write(vhdr.with_extension("vmrk"), format!("Brain Vision Data Exchange Marker File, Version 1.0\n\n[Common Infos]\nCodepage=UTF-8\nDataFile={stem}.eeg\n\n[Marker Infos]\nMk1=New Segment,,1,1,0\n"))?;
    let mut w = std::io::BufWriter::new(std::fs::File::create(vhdr.with_extension("eeg"))?);
    for t in 0..raw.n_times() {
        for row in &raw.data {
            w.write_all(&((row[t] * 1e6) as f32).to_le_bytes())?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------
// Text

const TIME_COLS: [&str; 6] = ["time", "time_s", "t", "seconds", "timestamp", "time (s)"];

pub fn read_text(path: &Path) -> Result<(Raw, EdfInfo)> {
    let txt = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let d = text_defaults();
    let mut sfreq = d.sfreq;
    let mut unit = d.unit.clone();
    let mut lines = txt.lines().filter(|l| !l.trim().is_empty()).peekable();
    while let Some(l) = lines.peek() {
        let Some(c) = l.trim_start().strip_prefix('#') else { break };
        if let Some((k, v)) = c.split_once(['=', ':']) {
            match k.trim().to_lowercase().as_str() {
                "sfreq" | "fs" | "sampling_rate" | "srate" => sfreq = Some(v.trim().trim_end_matches("Hz").trim().parse()?),
                "unit" | "units" => unit = v.trim().to_string(),
                _ => {}
            }
        }
        lines.next();
    }
    let header = lines.next().ok_or_else(|| anyhow!("{}: empty file", path.display()))?;
    let delim: Option<char> = if header.contains('\t') {
        Some('\t')
    } else if header.contains(',') {
        Some(',')
    } else if header.contains(';') {
        Some(';')
    } else {
        None
    };
    let split = |l: &str| -> Vec<String> {
        match delim {
            Some(c) => l.split(c).map(|s| s.trim().trim_matches('"').to_string()).collect(),
            None => l.split_whitespace().map(|s| s.trim_matches('"').to_string()).collect(),
        }
    };
    let cols = split(header);
    if cols.iter().all(|c| c.parse::<f64>().is_ok()) {
        bail!("{}: the first line must name the channels (e.g. `time,Fp1,Fp2,...,ECG`)", path.display());
    }
    let tcol = cols.iter().position(|c| TIME_COLS.contains(&c.to_lowercase().as_str()));
    let ch_idx: Vec<usize> = (0..cols.len()).filter(|&i| Some(i) != tcol).collect();
    let mut data = vec![Vec::new(); ch_idx.len()];
    let mut times = vec![];
    for (ln, l) in lines.enumerate() {
        let f = split(l);
        if f.len() < cols.len() {
            bail!("{}: row {} has {} fields, header has {}", path.display(), ln + 2, f.len(), cols.len());
        }
        let num = |s: &str| -> f64 { s.parse::<f64>().unwrap_or(f64::NAN) };
        if let Some(ti) = tcol {
            times.push(num(&f[ti]));
        }
        for (k, &i) in ch_idx.iter().enumerate() {
            data[k].push(num(&f[i]));
        }
    }
    let n_times = data.first().map_or(0, |v| v.len());
    if n_times < 2 {
        bail!("{}: fewer than 2 samples", path.display());
    }
    let sfreq = match sfreq {
        Some(s) => s,
        None if times.len() >= 2 => {
            let dt = (times[times.len() - 1] - times[0]) / (times.len() - 1) as f64;
            let dt = if dt > 10.0 { dt / 1000.0 } else { dt }; // milliseconds
            if !(dt > 0.0) {
                bail!("{}: cannot infer the sampling rate from the time column", path.display());
            }
            (1.0 / dt * 1e6).round() / 1e6
        }
        None => bail!("{}: no sampling rate; add a time column, a `# sfreq = 256` line, or pass --sfreq", path.display()),
    };
    let s = unit_scale(&unit)?;
    for row in &mut data {
        for x in row.iter_mut() {
            *x *= s;
        }
    }
    let names: Vec<String> = ch_idx.iter().map(|&i| cols[i].clone()).collect();
    let types = vec![ChType::Eeg; names.len()];
    let info = EdfInfo { meas_date: None, highpass: 0.0, lowpass: sfreq / 2.0, sfreq, n_times, ch_names: names.clone(), annotations: vec![] };
    Ok((Raw { data, sfreq, ch_names: names, ch_types: types }, info))
}

/// Write a CSV (`time_s` + one column per channel, volts written as µV with full precision).
pub fn write_text(raw: &Raw, path: &Path) -> Result<()> {
    use std::io::Write;
    let mut w = std::io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(w, "# sfreq = {}\n# unit = uV", raw.sfreq)?;
    writeln!(w, "time_s,{}", raw.ch_names.join(","))?;
    for t in 0..raw.n_times() {
        write!(w, "{}", t as f64 / raw.sfreq)?;
        for row in &raw.data {
            write!(w, ",{:?}", row[t] * 1e6)?;
        }
        writeln!(w)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("neeg4speed_fmt_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    fn demo() -> Raw {
        let sf = 128.0;
        let n = 300;
        let data = (0..3).map(|c| (0..n).map(|t| ((t as f64 / sf) * (c as f64 + 1.0)).sin() * 1e-5).collect()).collect();
        Raw { data, sfreq: sf, ch_names: vec!["Fp1".into(), "Cz".into(), "ECG".into()], ch_types: vec![ChType::Eeg; 3] }
    }

    #[test]
    fn brainvision_roundtrip() {
        let r = demo();
        let p = tmp("bv.vhdr");
        write_brainvision(&r, &p).unwrap();
        for q in [p.clone(), p.with_extension("eeg")] {
            let back = read_raw(&q).unwrap();
            assert_eq!(back.ch_names, r.ch_names);
            assert_eq!(back.sfreq, 128.0);
            for (a, b) in back.data.iter().flatten().zip(r.data.iter().flatten()) {
                assert!((a - b).abs() < 1e-12, "{a} {b}");
            }
        }
        assert_eq!(read_info(&p).unwrap().annotations[0].description, "New Segment");
    }

    #[test]
    fn text_roundtrip_is_exact() {
        let r = demo();
        let p = tmp("x.csv");
        write_text(&r, &p).unwrap();
        let back = read_raw(&p).unwrap();
        assert_eq!(back.ch_names, r.ch_names);
        assert_eq!(back.sfreq, 128.0);
        for (a, b) in back.data.iter().flatten().zip(r.data.iter().flatten()) {
            assert!(((a - b) / b.abs().max(1e-30)).abs() < 1e-15);
        }
    }

    #[test]
    fn text_variants() {
        let p = tmp("y.tsv");
        std::fs::write(&p, "time\tC3\tC4\n0\t1\t2\n0.004\t3\t4\n0.008\t5\t6\n").unwrap();
        let r = read_raw(&p).unwrap();
        assert_eq!(r.sfreq, 250.0);
        assert_eq!(r.data[1], vec![2e-6, 4e-6, 6e-6]);
        let p = tmp("z.txt");
        std::fs::write(&p, "# fs: 100 Hz\n# unit = V\nFz Pz\n1 2\n3 4\n").unwrap();
        let r = read_raw(&p).unwrap();
        assert_eq!((r.sfreq, r.data[0].clone()), (100.0, vec![1.0, 3.0]));
        let p = tmp("w.csv");
        std::fs::write(&p, "1,2\n3,4\n").unwrap();
        assert!(read_raw(&p).is_err());
    }
}
