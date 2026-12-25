//! Per-patient research feature outputs of the stage pipeline and the cohort research table.
//!
//! Layout (all Parquet, self-describing via `neeg4speed.units` / `neeg4speed.description` metadata):
//!
//! ```text
//! features/hypnogram/<project>/<stage>/<pid>_hypnogram.parquet     per-epoch YASA hypnogram + probabilities
//! features/sleep_stats/<project>/<stage>/<pid>_sleep_stats.parquet yasa.sleep_statistics per electrode/variant
//! features/qc/<project>/<stage>/<pid>_qc_{channels,epochs,summary}.parquet  cleaning QC
//! features/bandpower/<project>/<stage>/<pid>_bandpower_epochs.parquet   per 30 s epoch x channel
//! features/bandpower/<project>/<stage>/<pid>_bandpower_summary.parquet  per channel (epoch mean)
//! features/hrv/<project>/<stage>/<pid>_hrv.parquet                  neurokit2 HRV indices
//! features/hrv/<project>/<stage>/<pid>_beats.parquet                R-peaks + RR intervals
//! results/<project>_<stage>/research_table.{parquet,csv}            one row per patient, all scalars
//! ```
//!
//! The scalar features of every patient are also kept in `results/<project>_<stage>/research_rows.json`
//! so that a resumed run (segments loaded from disk, staging/cleaning reports no longer available)
//! still produces a complete research table.

use crate::clean::CleanReport;
use crate::features::research_table::{Col, Table};
use crate::features::{bandpower, hrv, hypnogram, qc};
use crate::output::SummaryRow;
use crate::raw::Raw;
use crate::yasa::StagingOutcome;
use anyhow::Result;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Ordered scalar features of one patient (name -> value, NaN allowed).
pub type Scalars = Vec<(String, f64)>;

pub struct FeatureDirs {
    pub root: PathBuf,
    pub project: String,
    pub stage: String,
}

impl FeatureDirs {
    pub fn new(out: &Path, project: &str, stage: &str) -> Self {
        FeatureDirs { root: out.join("features"), project: project.into(), stage: stage.into() }
    }
    pub fn dir(&self, family: &str) -> Result<PathBuf> {
        let d = self.root.join(family).join(&self.project).join(&self.stage);
        std::fs::create_dir_all(&d)?;
        Ok(d)
    }
}

/// Hypnogram + sleep statistics (fresh runs only). Returns `sleep_*` scalars of the chosen
/// electrode's smoothed hypnogram.
pub fn write_staging_features(fd: &FeatureDirs, pid: &str, out: &StagingOutcome) -> Result<Scalars> {
    let d = fd.dir("hypnogram")?;
    hypnogram::write_hypnogram(&d.join(format!("{pid}_hypnogram.parquet")), &fd.project, &fd.stage, pid, out)?;
    let rows = hypnogram::sleep_stats_rows(out);
    let d = fd.dir("sleep_stats")?;
    hypnogram::stats_table(&fd.project, &fd.stage, pid, &rows).write(&d.join(format!("{pid}_sleep_stats.parquet")), &[])?;
    let mut s = Scalars::new();
    if let Some(r) = rows.iter().find(|r| r.chosen && r.hypnogram == "smoothed") {
        s.push(("sleep_n_epochs".into(), r.n_epochs as f64));
        for (k, v) in &r.stats {
            s.push((format!("sleep_{}", hypnogram::stat_col_name(k)), *v));
        }
    }
    Ok(s)
}

/// Cleaning QC tables (fresh runs only). Returns `qc_*` scalars.
pub fn write_qc_features(fd: &FeatureDirs, pid: &str, rep: &CleanReport, sfreq: f64, original_s: f64, cleaned_s: f64) -> Result<Scalars> {
    let q = qc::clean_qc(rep, sfreq, original_s, cleaned_s);
    qc::write_qc(&fd.dir("qc")?, &fd.project, &fd.stage, pid, &q)?;
    let s = &q.summary;
    Ok(vec![
        ("qc_line_freq".into(), s.line_freq),
        ("qc_n_eeg_channels".into(), s.n_eeg_channels as f64),
        ("qc_n_bad_channels_fixbad".into(), s.n_bad_channels_fixbad as f64),
        ("qc_n_bad_channels_prep".into(), s.n_bad_channels_prep as f64),
        ("qc_n_bad_channels".into(), s.n_bad_channels as f64),
        ("qc_prep_iterations".into(), s.prep_iterations as f64),
        ("qc_ar_consensus".into(), s.ar_consensus),
        ("qc_ar_n_interpolate".into(), s.ar_n_interpolate as f64),
        ("qc_n_ar_epochs".into(), s.n_ar_epochs as f64),
        ("qc_n_bad_epochs".into(), s.n_bad_epochs as f64),
        ("qc_pct_rejected".into(), s.pct_rejected),
        ("qc_rejected_s".into(), s.rejected_s),
        ("qc_snipped_s".into(), s.snipped_s),
    ])
}

/// Per-epoch band power / spectral features of the cleaned segment. Returns `eeg_*` scalars
/// (channel average of the per-channel epoch means).
pub fn write_bandpower_features(fd: &FeatureDirs, pid: &str, raw: &Raw, segment_start_s: f64) -> Result<Scalars> {
    let mut sb = bandpower::segment_bandpower(raw);
    sb.segment_start_s = segment_start_s;
    let d = fd.dir("bandpower")?;
    let summ = bandpower::summary_table(&fd.project, &fd.stage, pid, &sb);
    bandpower::epochs_table(&fd.project, &fd.stage, pid, &sb).write(&d.join(format!("{pid}_bandpower_epochs.parquet")), &[])?;
    summ.write(&d.join(format!("{pid}_bandpower_summary.parquet")), &[])?;
    let mut s: Scalars = vec![("eeg_n_epochs".into(), sb.n_epochs as f64), ("eeg_n_channels".into(), sb.channels.len() as f64)];
    for (name, _, col) in &summ.columns {
        let Some(feat) = name.strip_prefix("mean_") else { continue };
        if let Col::F64N(v) | Col::F64(v) = col {
            let ok: Vec<f64> = v.iter().copied().filter(|x| !x.is_nan()).collect();
            let m = if ok.is_empty() { f64::NAN } else { ok.iter().sum::<f64>() / ok.len() as f64 };
            s.push((format!("eeg_{feat}"), m));
        }
    }
    s.extend(eeg_derived_scalars(&sb.channels, &summ));
    Ok(s)
}

/// Paroxysmal slow wave events of the cleaned segment: `features/pswe/<project>/<stage>/<pid>_pswe_{events,global,windows}.parquet`.
/// Returns `pswe_*` scalars.
pub fn write_pswe_features(fd: &FeatureDirs, pid: &str, raw: &Raw, segment_start_s: f64, o: &crate::features::pswe::PsweOptions) -> Result<Scalars> {
    use crate::features::pswe;
    let r = pswe::detect(raw, o)?;
    let d = fd.dir("pswe")?;
    let meta = pswe::meta(o, &r);
    pswe::events_table(&fd.project, &fd.stage, pid, &r, segment_start_s).write(&d.join(format!("{pid}_pswe_events.parquet")), &meta)?;
    pswe::global_table(&fd.project, &fd.stage, pid, &r, segment_start_s).write(&d.join(format!("{pid}_pswe_global.parquet")), &meta)?;
    pswe::windows_table(&fd.project, &fd.stage, pid, &r, segment_start_s, o.threshold_hz).write(&d.join(format!("{pid}_pswe_windows.parquet")), &meta)?;
    Ok(pswe::scalars(&r))
}

fn nanmean(v: &[f64]) -> f64 {
    let ok: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if ok.is_empty() {
        f64::NAN
    } else {
        ok.iter().sum::<f64>() / ok.len() as f64
    }
}

/// Band ratios (channel mean of per-channel ratios of absolute power), frontal alpha asymmetry and
/// region means of relative band power from the band-power summary table.
/// * `eeg_theta_beta_ratio` = theta / (sigma + beta) (4-8 Hz over 12-30 Hz)
/// * `eeg_slowing_ratio` = (delta + theta) / (alpha + sigma + beta)
/// * `eeg_alpha_theta_ratio` = alpha / theta
/// * `eeg_faa_f4_f3`, `eeg_faa_f8_f7` = ln(alpha right) - ln(alpha left) (positive = more right alpha
///   = relatively more left-frontal activity)
/// * `eeg_<region>_rel_<band>` with the 10-20 regions of `hep_features::region`
pub fn eeg_derived_scalars(channels: &[String], summ: &Table) -> Scalars {
    let col = |n: &str| -> Vec<f64> {
        match summ.columns.iter().find(|c| c.0 == n).map(|c| &c.2) {
            Some(Col::F64(v)) | Some(Col::F64N(v)) => v.clone(),
            _ => vec![f64::NAN; channels.len()],
        }
    };
    let (d, t, a, sg, b) = (col("mean_abs_delta"), col("mean_abs_theta"), col("mean_abs_alpha"), col("mean_abs_sigma"), col("mean_abs_beta"));
    let ratio = |f: &dyn Fn(usize) -> f64| nanmean(&(0..channels.len()).map(f).collect::<Vec<_>>());
    let mut s: Scalars = vec![
        ("eeg_theta_beta_ratio".into(), ratio(&|i| t[i] / (sg[i] + b[i]))),
        ("eeg_slowing_ratio".into(), ratio(&|i| (d[i] + t[i]) / (a[i] + sg[i] + b[i]))),
        ("eeg_alpha_theta_ratio".into(), ratio(&|i| a[i] / t[i])),
    ];
    let find = |n: &str| channels.iter().position(|c| c.eq_ignore_ascii_case(n));
    for (r, l) in [("F4", "F3"), ("F8", "F7")] {
        let v = match (find(r), find(l)) {
            (Some(i), Some(j)) if a[i] > 0.0 && a[j] > 0.0 => a[i].ln() - a[j].ln(),
            _ => f64::NAN,
        };
        s.push((format!("eeg_faa_{}_{}", r.to_lowercase(), l.to_lowercase()), v));
    }
    use crate::features::hep_features::{region, REGIONS};
    for reg in REGIONS.iter().skip(1) {
        let idx: Vec<usize> = (0..channels.len()).filter(|&i| region(&channels[i]) == Some(*reg)).collect();
        if idx.is_empty() {
            continue;
        }
        for (_, _, band) in bandpower::BANDS.iter() {
            let v = col(&format!("mean_rel_{band}"));
            s.push((format!("eeg_{reg}_rel_{band}"), nanmean(&idx.iter().map(|&i| v[i]).collect::<Vec<_>>())));
        }
    }
    s
}

/// HEP amplitude features of one HEP variant (`variant` = hep | hep_raw | hep_ica; scalar prefix
/// `hep` / `hepraw` / `hepica`): `features/hep/<project>/<stage>/<pid>_<variant>_features.parquet`.
pub fn write_hep_features(
    fd: &FeatureDirs,
    pid: &str,
    variant: &str,
    h: &crate::stages::HepOut,
    opts: &crate::features::hep_features::HepFeatureOptions,
) -> Result<Scalars> {
    use crate::features::hep_features as hf;
    let f = hf::hep_features(&h.times, &h.ch_names, &h.hep, &h.flipped, &h.ecg_times, h.ecg_hep.first().map(|v| v.as_slice()), opts);
    let tmax = h.times.last().copied().unwrap_or(0.0);
    hf::channels_table(&fd.project, &fd.stage, pid, variant, opts, tmax, &f)
        .write(&fd.dir("hep")?.join(format!("{pid}_{variant}_features.parquet")), &[])?;
    Ok(hf::scalars(&variant.replace('_', ""), opts, tmax, &f))
}

/// ps-CFAR report: `features/cfar/<project>/<stage>/<pid>_cfar.parquet` (one row per EEG channel:
/// pattern weight, CFA r2 before/after; summary in the file metadata). Returns `cfar_*` scalars.
pub fn write_cfar_features(fd: &FeatureDirs, pid: &str, rep: &crate::hep::cfar::CfarReport) -> Result<Scalars> {
    let n = rep.channels.len();
    let g = |v: &Vec<f64>, i: usize| v.get(i).copied().unwrap_or(f64::NAN);
    let mut t = Table::new("Patient-specific CFAR: cardiac field artifact spatial pattern and CFA r2 (outside QRS) before/after");
    t.push("project", "", Col::Str(vec![fd.project.clone(); n]));
    t.push("stage", "", Col::Str(vec![fd.stage.clone(); n]));
    t.push("patient_id", "", Col::Str(vec![pid.to_string(); n]));
    t.push("channel", "", Col::Str(rep.channels.clone()));
    t.push("pattern", "unit-norm weight", Col::F64N((0..n).map(|i| g(&rep.pattern, i)).collect()));
    t.push("cfa_r2_raw", "r^2", Col::F64N((0..n).map(|i| g(&rep.r2_raw_ch, i)).collect()));
    t.push("cfa_r2_clean", "r^2", Col::F64N((0..n).map(|i| g(&rep.r2_clean_ch, i)).collect()));
    let sc: Scalars = vec![
        ("cfar_applied".into(), if rep.applied { 1.0 } else { 0.0 }),
        ("cfar_n_beats".into(), rep.n_beats as f64),
        ("cfar_pattern_share".into(), rep.pattern_share),
        ("cfar_r2_raw".into(), rep.r2_raw),
        ("cfar_r2_clean".into(), rep.r2_clean),
        ("cfar_power_raw_uV2".into(), rep.power_raw),
        ("cfar_power_clean_uV2".into(), rep.power_clean),
        ("cfar_power_left_frac".into(), rep.power_clean / rep.power_raw),
        ("cfar_cardiac_fraction_raw".into(), rep.cardiac_fraction_raw),
        ("cfar_cardiac_fraction_clean".into(), rep.cardiac_fraction_clean),
        ("cfar_variance_removed".into(), rep.variance_removed),
    ];
    let mut meta: Vec<(String, String)> = sc.iter().map(|(k, v)| (format!("neeg4speed.{k}"), format!("{v:?}"))).collect();
    meta.push(("neeg4speed.cfar_skipped".into(), rep.skipped.clone().unwrap_or_default()));
    t.write(&fd.dir("cfar")?.join(format!("{pid}_cfar.parquet")), &meta)?;
    Ok(sc)
}

/// HRV indices + beat table from the HEP R-peaks. Returns `HRV_*` scalars.
pub fn write_hrv_features(fd: &FeatureDirs, pid: &str, rpeaks: &[i64], sfreq: f64) -> Result<Scalars> {
    let d = fd.dir("hrv")?;
    let r = hrv::hrv_all(rpeaks, sfreq);
    hrv::write_beats(&d.join(format!("{pid}_beats.parquet")), &fd.project, &fd.stage, pid, &hrv::beat_table(rpeaks, sfreq))?;
    let rows = vec![(fd.project.clone(), fd.stage.clone(), pid.to_string(), r.clone())];
    hrv::write_hrv(&d.join(format!("{pid}_hrv.parquet")), &rows)?;
    let mut s: Scalars = vec![("hrv_n_rpeaks".into(), r.n_rpeaks as f64), ("hrv_duration_s".into(), r.duration_s)];
    s.extend(r.values);
    Ok(s)
}

/// Persisted per-patient scalars (`research_rows.json`): pid -> ordered (name, value|null).
pub type ResearchRows = BTreeMap<String, Vec<(String, Option<f64>)>>;

pub fn load_rows(path: &Path) -> ResearchRows {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Merge `new` into the stored row of `pid` (same name overwrites, new names are appended).
pub fn merge_into(rows: &mut ResearchRows, pid: &str, new: &Scalars) {
    let e = rows.entry(pid.to_string()).or_default();
    for (k, v) in new {
        let v = if v.is_finite() { Some(*v) } else { None };
        match e.iter_mut().find(|(n, _)| n == k) {
            Some(slot) => slot.1 = v,
            None => e.push((k.clone(), v)),
        }
    }
}

/// Write `research_table.parquet` / `.csv`: one row per patient of the run summary, the pipeline
/// bookkeeping columns, then every scalar feature (union over patients, first-seen order).
pub fn write_research_table(res_dir: &Path, summary: &[SummaryRow], rows: &ResearchRows) -> Result<()> {
    let _ = std::fs::write(res_dir.join("research_rows.json"), serde_json::to_string(rows)?);
    let mut names: Vec<String> = vec![];
    for r in summary {
        if let Some(v) = rows.get(&r.patient_id) {
            for (k, _) in v {
                if !names.contains(k) {
                    names.push(k.clone());
                }
            }
        }
    }
    let mut t = Table::new("Cohort research table: one row per patient (pipeline summary + scalar features of every family)");
    let s = |f: fn(&SummaryRow) -> String| Col::Str(summary.iter().map(f).collect());
    let f = |f: fn(&SummaryRow) -> f64| Col::F64N(summary.iter().map(f).collect());
    t.push("project", "", s(|r| r.project.clone()));
    t.push("stage", "", s(|r| r.stage.clone()));
    t.push("patient_id", "", s(|r| r.patient_id.clone()));
    t.push("status", "", s(|r| r.status.clone()));
    t.push("reason", "", s(|r| r.reason.clone()));
    t.push("staging_electrode", "", s(|r| r.staging_electrode.clone()));
    t.push("segment_start_s", "s", f(|r| r.segment_start_s));
    t.push("segment_duration_s", "s", f(|r| r.segment_duration_s));
    t.push("cleaned_duration_s", "s", f(|r| r.cleaned_duration_s));
    t.push("n_channels", "count", f(|r| r.n_channels as f64));
    t.push("n_rpeaks", "count", f(|r| r.n_rpeaks as f64));
    t.push("rpeaks_removed_pct", "%", f(|r| r.rpeaks_removed_pct));
    t.push("n_windows_kept", "count", f(|r| r.n_windows_kept as f64));
    t.push("flipped_channels", "comma-separated", s(|r| r.flipped_channels.clone()));
    for n in &names {
        let v: Vec<f64> = summary
            .iter()
            .map(|r| rows.get(&r.patient_id).and_then(|v| v.iter().find(|(k, _)| k == n)).and_then(|(_, x)| *x).unwrap_or(f64::NAN))
            .collect();
        let unit = if n.starts_with("HRV_") { hrv::hrv_unit(n) } else { "" };
        t.push(n, unit, Col::F64N(v));
    }
    t.write(&res_dir.join("research_table.parquet"), &[])?;
    write_csv(&res_dir.join("research_table.csv"), &t)
}

fn write_csv(path: &Path, t: &Table) -> Result<()> {
    let n = t.n_rows();
    let esc = |s: &str| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let mut out = t.columns.iter().map(|c| esc(&c.0)).collect::<Vec<_>>().join(",");
    out.push('\n');
    for i in 0..n {
        let cells: Vec<String> = t
            .columns
            .iter()
            .map(|(_, _, c)| match c {
                Col::F64(v) | Col::F64N(v) => {
                    if v[i].is_nan() {
                        String::new()
                    } else {
                        format!("{:?}", v[i])
                    }
                }
                Col::I64(v) => v[i].to_string(),
                Col::I64N(v) => v[i].map(|x| x.to_string()).unwrap_or_default(),
                Col::Str(v) => esc(&v[i]),
                Col::StrN(v) => v[i].as_deref().map(esc).unwrap_or_default(),
                Col::Bool(v) => v[i].to_string(),
            })
            .collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    std::fs::write(path, out)?;
    Ok(())
}

/// ICLabel class order of `mne_icalabel` (probability columns).
pub const ICLABEL_CLASSES: [&str; 7] = ["brain", "muscle artifact", "eye blink", "heart beat", "line noise", "channel noise", "other"];

/// ICA ECG-removal report of the `apply_ica=True` HEP variant: one row per component
/// (`features/ica/<project>/<stage>/<pid>_ica_components.parquet`). Returns `ica_*` scalars.
pub fn write_ica_features(fd: &FeatureDirs, pid: &str, rep: &crate::ica::IcaReport) -> Result<Scalars> {
    let n = rep.n_components.max(rep.ecg_scores.len()).max(rep.iclabel_labels.len());
    let mut t = Table::new("ICA components of the ECG-artifact removal (picard + find_bads_ecg + ICLabel) before HEP averaging");
    t.push("project", "", Col::Str(vec![fd.project.clone(); n]));
    t.push("stage", "", Col::Str(vec![fd.stage.clone(); n]));
    t.push("patient_id", "", Col::Str(vec![pid.to_string(); n]));
    t.push("component", "index", Col::I64((0..n as i64).collect()));
    t.push("ecg_score", "pearson r", Col::F64N((0..n).map(|i| rep.ecg_scores.get(i).copied().unwrap_or(f64::NAN)).collect()));
    t.push("is_ecg", "", Col::Bool((0..n).map(|i| rep.ecg_inds.contains(&i)).collect()));
    t.push("iclabel_label", "", Col::StrN((0..n).map(|i| rep.iclabel_labels.get(i).cloned()).collect()));
    t.push(
        "iclabel_max_proba",
        "probability",
        Col::F64N((0..n).map(|i| rep.iclabel_max_proba.get(i).map_or(f64::NAN, |v| *v as f64)).collect()),
    );
    for (k, c) in ICLABEL_CLASSES.iter().enumerate() {
        t.push(
            &format!("proba_{}", c.replace(' ', "_")),
            "probability",
            Col::F64N((0..n).map(|i| rep.iclabel_proba.get(i).map_or(f64::NAN, |p| p[k] as f64)).collect()),
        );
    }
    t.push("excluded", "", Col::Bool((0..n).map(|i| rep.excluded.contains(&i)).collect()));
    let meta = vec![
        ("neeg4speed.ica_method".to_string(), rep.method.clone()),
        ("neeg4speed.ica_applied".to_string(), rep.applied.to_string()),
        ("neeg4speed.ica_skipped".to_string(), rep.skipped.clone().unwrap_or_default()),
        ("neeg4speed.ica_error".to_string(), rep.error.clone().unwrap_or_default()),
        ("neeg4speed.ica_messages".to_string(), rep.messages.join("\n")),
    ];
    t.write(&fd.dir("ica")?.join(format!("{pid}_ica_components.parquet")), &meta)?;
    Ok(vec![
        ("ica_applied".into(), if rep.applied { 1.0 } else { 0.0 }),
        ("ica_n_components".into(), rep.n_components as f64),
        ("ica_n_iter".into(), rep.n_iter as f64),
        ("ica_converged".into(), if rep.converged { 1.0 } else { 0.0 }),
        ("ica_n_ecg_components".into(), rep.ecg_inds.len() as f64),
        ("ica_n_excluded".into(), rep.excluded.len() as f64),
        ("ica_max_ecg_score".into(), rep.ecg_scores.iter().map(|v| v.abs()).fold(f64::NAN, f64::max)),
    ])
}

/// `compute_brain_heart_coupling(data_all, patient_id, step_sec)` over the patient's cleaned
/// segments, written in the `HEP_parquet_generation` layout
/// (`features/brain_heart/<project>_<stage>/<pid>_<stage>_results_<band>.parquet`).
/// Returns `bhc_<band>_<column>` scalars (mean over windows) and `bhc_<band>_n_windows`.
pub fn write_brain_heart_features(fd: &FeatureDirs, pid: &str, raws: &[Raw], step_sec: f64) -> Result<Scalars> {
    use crate::features::brain_heart as bh;
    let tables = bh::compute_brain_heart_coupling(raws, pid, step_sec)?;
    bh::write_results(&fd.root.join("brain_heart"), &fd.project, &fd.stage, pid, &tables)?;
    let mut s = Scalars::new();
    for (band, _, _) in bh::BANDS.iter() {
        let empty = bh::BandTable::default();
        let t = tables.get(*band).unwrap_or(&empty);
        s.push((format!("bhc_{band}_n_windows"), t.n_rows() as f64));
        for (k, c) in bh::COLUMNS.iter().enumerate() {
            let v: Vec<f64> = t.rows.iter().map(|r| r[k]).filter(|x| x.is_finite()).collect();
            let m = if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 };
            s.push((format!("bhc_{band}_{c}"), m));
        }
    }
    Ok(s)
}
