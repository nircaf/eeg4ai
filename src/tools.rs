//! Helper subcommands: `cohort` (merge every run's research table) and `inspect` (EDF overview).

use crate::recordings::{combine_batches, find_edfs, write_batch, write_batch_csv};
use anyhow::{bail, Result};
use arrow::array::{Array, Float64Array, Int64Array, StringArray};
use arrow::datatypes::DataType;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Merge `results/*/research_table.parquet` into
/// `cohort/research_table_long.{parquet,csv}` (one row per project x stage x patient, union of
/// columns) and `cohort/research_table_wide.{parquet,csv}` (one row per project x patient, every
/// stage-specific column prefixed `<stage>__`). Returns the paths written.
pub fn cohort(out: &Path, projects: &[String], stages: &[String]) -> Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = vec![];
    if let Ok(rd) = std::fs::read_dir(out.join("results")) {
        for e in rd.flatten() {
            let f = e.path().join("research_table.parquet");
            if !f.exists() {
                continue;
            }
            let meta: serde_json::Value =
                std::fs::read_to_string(e.path().join("run_meta.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!({}));
            let (p, s) = (meta["project"].as_str().unwrap_or(""), meta["stage"].as_str().unwrap_or(""));
            if (!projects.is_empty() && !projects.iter().any(|x| x == p)) || (!stages.is_empty() && !stages.iter().any(|x| x == s)) {
                continue;
            }
            files.push(f);
        }
    }
    files.sort();
    if files.is_empty() {
        bail!("no research_table.parquet under {}/results (run `neeg4speed run` first)", out.display());
    }
    let long = combine_batches(&files, None)?;
    let dir = out.join("cohort");
    std::fs::create_dir_all(&dir)?;
    let mut written = vec![dir.join("research_table_long.parquet"), dir.join("research_table_long.csv")];
    write_batch(&long, &written[0])?;
    write_batch_csv(&long, &written[1])?;

    // wide: (project, patient_id) rows
    let col_str = |n: &str| -> Option<StringArray> { long.column_by_name(n)?.as_any().downcast_ref::<StringArray>().cloned() };
    let (Some(pr), Some(st), Some(pi)) = (col_str("project"), col_str("stage"), col_str("patient_id")) else {
        bail!("research tables lack project/stage/patient_id columns");
    };
    let mut keys: Vec<(String, String)> = vec![];
    let mut row_of: BTreeMap<(String, String), usize> = BTreeMap::new();
    for i in 0..long.num_rows() {
        let k = (pr.value(i).to_string(), pi.value(i).to_string());
        if !row_of.contains_key(&k) {
            row_of.insert(k.clone(), keys.len());
            keys.push(k);
        }
    }
    let mut stage_order: Vec<String> = vec![];
    for i in 0..long.num_rows() {
        if !stage_order.iter().any(|s| s == st.value(i)) {
            stage_order.push(st.value(i).to_string());
        }
    }
    let n = keys.len();
    let mut t = crate::output::Table::default();
    t.str("project", keys.iter().map(|k| k.0.clone()).collect());
    t.str("patient_id", keys.iter().map(|k| k.1.clone()).collect());
    let schema = long.schema();
    for stg in &stage_order {
        for (ci, f) in schema.fields().iter().enumerate() {
            let name = f.name();
            if matches!(name.as_str(), "project" | "stage" | "patient_id") {
                continue;
            }
            let a = long.column(ci);
            let wide_name = format!("{stg}__{name}");
            match a.data_type() {
                DataType::Float64 | DataType::Int64 => {
                    let mut v = vec![f64::NAN; n];
                    let mut any = false;
                    for i in 0..long.num_rows() {
                        if st.value(i) != stg || a.is_null(i) {
                            continue;
                        }
                        let x = match a.data_type() {
                            DataType::Float64 => a.as_any().downcast_ref::<Float64Array>().unwrap().value(i),
                            _ => a.as_any().downcast_ref::<Int64Array>().unwrap().value(i) as f64,
                        };
                        v[row_of[&(pr.value(i).to_string(), pi.value(i).to_string())]] = x;
                        any = true;
                    }
                    if any {
                        t.f64(&wide_name, v);
                    }
                }
                _ => {
                    let mut v = vec![String::new(); n];
                    let mut any = false;
                    for i in 0..long.num_rows() {
                        if st.value(i) != stg || a.is_null(i) {
                            continue;
                        }
                        v[row_of[&(pr.value(i).to_string(), pi.value(i).to_string())]] =
                            arrow::util::display::array_value_to_string(a, i).unwrap_or_default();
                        any = true;
                    }
                    if any {
                        t.str(&wide_name, v);
                    }
                }
            }
        }
    }
    let wp = dir.join("research_table_wide.parquet");
    t.write(&wp)?;
    let wide = crate::recordings::combine_batches(std::slice::from_ref(&wp), None)?;
    let wc = dir.join("research_table_wide.csv");
    write_batch_csv(&wide, &wc)?;
    written.push(wp);
    written.push(wc);
    Ok(written)
}

/// One-line-per-file overview of EDFs: duration, sampling rate, channel roles after
/// `rename_channels`, annotations, recording date and (optionally) the detected line frequency.
pub fn inspect(inputs: &[PathBuf], line_freq: bool, as_json: bool) -> Result<()> {
    let files = find_edfs(inputs);
    if files.is_empty() {
        bail!("no EDF files found");
    }
    let was_quiet = crate::logging::is_quiet();
    let mut rows = vec![];
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let r = (|| -> Result<serde_json::Value> {
            let info = crate::formats::read_info(f)?;
            crate::logging::set_quiet(true);
            let mut raw = crate::raw::Raw {
                data: vec![vec![]; info.ch_names.len()],
                ch_names: info.ch_names.clone(),
                ch_types: vec![crate::raw::ChType::Eeg; info.ch_names.len()],
                sfreq: info.sfreq,
            };
            let lf = if line_freq {
                let full = crate::formats::read_raw(f)?;
                let v = crate::channels::detect_line_frequency(&full);
                raw = full;
                Some(v)
            } else {
                None
            };
            crate::channels::rename_channels(&mut raw)?;
            crate::logging::set_quiet(was_quiet);
            let by = |t: crate::raw::ChType| -> Vec<String> { (0..raw.ch_names.len()).filter(|&i| raw.ch_types[i] == t).map(|i| raw.ch_names[i].clone()).collect() };
            use crate::raw::ChType::*;
            Ok(json!({
                "file": f, "name": name, "patient_id": crate::discovery::extract_patient_id(&name.to_uppercase()),
                "duration_min": info.n_times as f64 / info.sfreq / 60.0, "sfreq": info.sfreq,
                "meas_date": info.meas_date.map(|d| d.to_string()),
                "n_channels": raw.ch_names.len(), "eeg": by(Eeg), "ecg": by(Ecg), "eog": by(Eog), "emg": by(Emg),
                "misc": by(Misc), "stim": by(Stim), "n_annotations": info.annotations.len(),
                "line_freq_hz": lf, "highpass": info.highpass, "lowpass": info.lowpass,
            }))
        })();
        crate::logging::set_quiet(was_quiet);
        rows.push(r.unwrap_or_else(|e| json!({"file": f, "name": name, "error": e.to_string()})));
    }
    if as_json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    println!("{:<28} {:<16} {:>8} {:>6} {:>4} {:>4}  {:<10} {:<20} {:>5} line  date", "file", "patient", "min", "Hz", "EEG", "ECG", "EOG", "EMG", "annot");
    for r in &rows {
        if let Some(e) = r.get("error") {
            println!("{:<28} ERROR: {}", r["name"].as_str().unwrap_or(""), e.as_str().unwrap_or(""));
            continue;
        }
        let list = |k: &str| r[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(",")).unwrap_or_default();
        let cnt = |k: &str| r[k].as_array().map_or(0, |a| a.len());
        println!(
            "{:<28} {:<16} {:>8.1} {:>6} {:>4} {:>4}  {:<10} {:<20} {:>5} {:>4}  {}",
            r["name"].as_str().unwrap_or(""),
            r["patient_id"].as_str().unwrap_or(""),
            r["duration_min"].as_f64().unwrap_or(f64::NAN),
            r["sfreq"].as_f64().unwrap_or(f64::NAN),
            cnt("eeg"),
            list("ecg"),
            list("eog"),
            list("emg"),
            r["n_annotations"],
            r["line_freq_hz"].as_f64().map(|v| format!("{v}")).unwrap_or_else(|| "-".into()),
            r["meas_date"].as_str().unwrap_or("-")
        );
        if cnt("ecg") == 0 {
            println!("{:<28} warning: no ECG channel -> the HEP pipeline will skip this file (no_ecg)", "");
        }
    }
    Ok(())
}

/// `<out>/manifest.json`: every output file with its kind, size and (for tables) row/column counts,
/// so scripts and AI agents can discover results without knowing the layout.
pub fn write_manifest(out: &Path) -> Result<PathBuf> {
    fn walk(d: &Path, v: &mut Vec<PathBuf>) {
        if let Ok(rd) = std::fs::read_dir(d) {
            let mut e: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            e.sort();
            for p in e {
                if p.is_dir() {
                    walk(&p, v);
                } else {
                    v.push(p);
                }
            }
        }
    }
    let mut files = vec![];
    walk(out, &mut files);
    let mut entries = vec![];
    for f in files {
        let rel = f.strip_prefix(out).unwrap_or(&f).to_string_lossy().replace('\\', "/");
        if rel == "manifest.json" || rel.ends_with(".tmp") {
            continue;
        }
        let top = rel.split('/').next().unwrap_or("");
        let ext = f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let kind = match (top, ext.as_str()) {
            (_, "svg") => "figure",
            (_, "html") => "dashboard",
            (_, "log") => "log",
            ("segments", _) | ("cleaned_segments", _) => "cleaned_eeg",
            ("hep", _) | ("hep_ica", _) => "hep",
            ("features", _) => "features",
            ("cohort", _) => "cohort_table",
            ("results", _) if rel.contains("research_table") => "research_table",
            ("results", _) => "run_summary",
            ("parquet_results", _) => "recording_features",
            _ => "other",
        };
        let mut e = json!({"path": rel, "kind": kind, "format": ext, "bytes": f.metadata().map(|m| m.len()).unwrap_or(0)});
        if ext == "parquet" {
            if let Ok(r) = parquet::file::reader::SerializedFileReader::new(std::fs::File::open(&f)?) {
                use parquet::file::reader::FileReader;
                let m = r.metadata().file_metadata();
                e["rows"] = json!(m.num_rows());
                e["columns"] = json!(m.schema_descr().num_columns());
                if let Some(kv) = m.key_value_metadata() {
                    if let Some(d) = kv.iter().find(|k| k.key == "neeg4speed.description").and_then(|k| k.value.clone()) {
                        e["description"] = json!(d);
                    }
                }
            }
        }
        entries.push(e);
    }
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for e in &entries {
        *counts.entry(e["kind"].as_str().unwrap().to_string()).or_default() += 1;
    }
    let m = json!({
        "tool": "neeg4speed", "version": env!("CARGO_PKG_VERSION"),
        "generated": chrono::Local::now().naive_local().format("%Y-%m-%dT%H:%M:%S").to_string(),
        "counts": counts,
        "start_here": {
            "research_tables": entries.iter().filter(|e| e["kind"] == "research_table" && e["format"] == "parquet").map(|e| e["path"].clone()).collect::<Vec<_>>(),
            "cohort": entries.iter().filter(|e| e["kind"] == "cohort_table" && e["format"] == "parquet").map(|e| e["path"].clone()).collect::<Vec<_>>(),
            "dashboard": entries.iter().filter(|e| e["kind"] == "dashboard").map(|e| e["path"].clone()).collect::<Vec<_>>(),
        },
        "files": entries,
    });
    let p = out.join("manifest.json");
    std::fs::write(&p, serde_json::to_string_pretty(&m)?)?;
    Ok(p)
}

/// Regenerate every SVG figure of an output directory. Returns the number written.
pub fn regenerate_figures(out: &Path) -> Result<usize> {
    let mut n = 0;
    let hep = out.join("hep");
    for proj in std::fs::read_dir(&hep).map(|r| r.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default() {
        for st in std::fs::read_dir(&proj).map(|r| r.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default() {
            for f in std::fs::read_dir(&st).map(|r| r.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default() {
                if f.extension().is_some_and(|e| e == "parquet") {
                    let (p, s) = (proj.file_name().unwrap().to_string_lossy(), st.file_name().unwrap().to_string_lossy());
                    n += crate::figures::patient_figures(out, &p, &s, &f.file_stem().unwrap().to_string_lossy()).len();
                }
            }
        }
    }
    for d in std::fs::read_dir(out.join("parquet_results")).map(|r| r.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default() {
        let dn = d.file_name().unwrap().to_string_lossy().to_string();
        let Some(proj) = dn.strip_suffix("_windows") else { continue };
        for f in std::fs::read_dir(&d).map(|r| r.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default() {
            let fname = f.file_name().unwrap().to_string_lossy().to_string();
            if let Some(name) = fname.strip_suffix("_psd.parquet") {
                if crate::figures::psd_figure(&f, &out.join("figures").join(proj).join("recordings").join(format!("{name}_psd.svg")), name).is_ok() {
                    n += 1;
                }
            }
        }
    }
    Ok(n)
}
