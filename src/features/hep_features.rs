//! Scalar features of the heartbeat-evoked potential (HEP) averages.
//!
//! For every EEG channel of a patient's HEP average (`hep/<project>/<stage>/<pid>.parquet`,
//! -300..+400 ms around the R-peak, volts, no baseline correction in the Python worker):
//!
//! * `mean_<win>_uV` / `mean_abs_<win>_uV`: mean / mean absolute amplitude in each analysis window
//!   (default 200-400, 250-400 and 100-250 ms; `--hep-windows`), after optional baseline
//!   subtraction (`--hep-baseline`, e.g. -200:-50 ms; default none, like the Python averages);
//! * `peak_uV`, `peak_ms`, `trough_uV`, `trough_ms`, `peak_to_peak_uV`: maximum / minimum within
//!   the first (main) window and their latencies;
//! * `pre_rms_uV`: RMS of the pre-R interval (tmin .. -50 ms); `snr`: RMS(main window) / pre_rms;
//! * `ecg_corr`: Pearson correlation of the channel HEP with the ECG-HEP over 0..tmax, an index of
//!   residual cardiac-field artifact (|r| close to 1 = the HEP mostly follows the ECG waveform).
//!
//! Region averages (frontal, central, parietal, occipital, temporal, all) of these go to the
//! research table as `<prefix>_<region>_<feature>` (`hep_` for the plain HEP, `hepica_` for the
//! ICA variant), plus the main-window mean per channel (`<prefix>_<channel>_mean_<win>_uV`).

use super::research_table::{rep, Col, Table};
use anyhow::{bail, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct HepWindow {
    pub name: String,
    pub t0: f64,
    pub t1: f64,
}

#[derive(Clone, Debug)]
pub struct HepFeatureOptions {
    pub windows: Vec<HepWindow>,
    /// baseline interval (s) subtracted from each channel before measuring, None = raw averages
    pub baseline: Option<(f64, f64)>,
    /// width (s) of the post-R mean-amplitude bins (`bin_<a>_<b>_uV`, from 0 to the epoch end;
    /// the Cafri CFA paper uses 50 ms bins), 0 = off
    pub bin_width: f64,
}

impl Default for HepFeatureOptions {
    fn default() -> Self {
        HepFeatureOptions { windows: parse_windows("200-400,250-400,100-250").unwrap(), baseline: None, bin_width: 0.05 }
    }
}

/// Parse "200-400,250-400" (milliseconds after the R-peak; negative starts allowed as "-100-0"
/// is ambiguous, so use ':' for those: "-100:0").
pub fn parse_windows(s: &str) -> Result<Vec<HepWindow>> {
    let mut v = vec![];
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = parse_range(part)?;
        let nm = |x: f64| if x < 0.0 { format!("m{}", -x as i64) } else { format!("{}", x as i64) };
        v.push(HepWindow { name: format!("{}_{}", nm(a), nm(b)), t0: a / 1000.0, t1: b / 1000.0 });
    }
    if v.is_empty() {
        bail!("no HEP window given");
    }
    Ok(v)
}

/// "a-b" or "a:b" in ms -> (a, b), a < b.
pub fn parse_range(s: &str) -> Result<(f64, f64)> {
    let (a, b) = if let Some((a, b)) = s.split_once(':') {
        (a, b)
    } else {
        // first '-' that is not a leading sign
        let i = s[1..].find('-').map(|i| i + 1).ok_or_else(|| anyhow::anyhow!("bad range {s:?} (use a-b or a:b, ms)"))?;
        (&s[..i], &s[i + 1..])
    };
    let (a, b): (f64, f64) = (a.trim().parse()?, b.trim().parse()?);
    if b <= a {
        bail!("bad range {s:?}: end must be after start");
    }
    Ok((a, b))
}

/// Scalp region of a 10-20 / 10-10 channel name.
pub fn region(ch: &str) -> Option<&'static str> {
    let p: String = ch.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_uppercase();
    let p = p.trim_end_matches('Z');
    Some(match p {
        "FP" | "AF" | "F" => "frontal",
        "FC" | "C" | "CP" => "central",
        "P" | "PO" => "parietal",
        "O" | "I" => "occipital",
        "T" | "FT" | "TP" => "temporal",
        _ => return None,
    })
}

pub const REGIONS: [&str; 6] = ["all", "frontal", "central", "parietal", "occipital", "temporal"];

#[derive(Clone, Debug, Default)]
pub struct HepChannelFeatures {
    pub channel: String,
    pub flipped: bool,
    /// per window: (mean, mean_abs), µV
    pub windows: Vec<(f64, f64)>,
    /// post-R bin means (µV), see [`bin_edges`]
    pub bins: Vec<f64>,
    pub peak_uv: f64,
    pub peak_ms: f64,
    pub trough_uv: f64,
    pub trough_ms: f64,
    pub pre_rms_uv: f64,
    pub snr: f64,
    pub ecg_corr: f64,
}

fn mean(v: &[f64]) -> f64 {
    let ok: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if ok.is_empty() {
        f64::NAN
    } else {
        ok.iter().sum::<f64>() / ok.len() as f64
    }
}

fn pearson(a: &[f64], b: &[f64]) -> f64 {
    let pairs: Vec<(f64, f64)> = a.iter().zip(b).filter(|(x, y)| x.is_finite() && y.is_finite()).map(|(x, y)| (*x, *y)).collect();
    if pairs.len() < 3 {
        return f64::NAN;
    }
    let n = pairs.len() as f64;
    let (ma, mb) = (pairs.iter().map(|p| p.0).sum::<f64>() / n, pairs.iter().map(|p| p.1).sum::<f64>() / n);
    let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
    for (x, y) in pairs {
        sab += (x - ma) * (y - mb);
        saa += (x - ma) * (x - ma);
        sbb += (y - mb) * (y - mb);
    }
    if saa == 0.0 || sbb == 0.0 {
        f64::NAN
    } else {
        sab / (saa * sbb).sqrt()
    }
}

/// Bin edges (s) from 0 to `tmax` in steps of `opts.bin_width` (a last partial bin is dropped).
pub fn bin_edges(tmax: f64, opts: &HepFeatureOptions) -> Vec<(f64, f64)> {
    if opts.bin_width <= 0.0 {
        return vec![];
    }
    // the last time point is one sample short of the nominal epoch end (e.g. 0.398 s for 0.4 s), so
    // allow a 10 ms tolerance for the final edge; bins only average the samples they contain.
    let n = ((tmax + 0.01) / opts.bin_width).floor() as usize;
    (0..n).map(|k| (k as f64 * opts.bin_width, (k + 1) as f64 * opts.bin_width)).collect()
}

fn bin_name(a: f64, b: f64) -> String {
    format!("bin_{}_{}_uV", (a * 1000.0).round() as i64, (b * 1000.0).round() as i64)
}

/// Features of every channel. `hep[c]` and `ecg_hep` are in volts on `times` / `ecg_times` (s).
pub fn hep_features(
    times: &[f64],
    ch_names: &[String],
    hep: &[Vec<f64>],
    flipped: &[String],
    ecg_times: &[f64],
    ecg_hep: Option<&[f64]>,
    opts: &HepFeatureOptions,
) -> Vec<HepChannelFeatures> {
    let idx = |t0: f64, t1: f64| -> Vec<usize> { (0..times.len()).filter(|&i| times[i] >= t0 - 1e-9 && times[i] <= t1 + 1e-9).collect() };
    let pre = idx(f64::NEG_INFINITY, -0.05);
    let bl = opts.baseline.map(|(a, b)| idx(a, b));
    // ECG-HEP resampled onto `times` by nearest sample (both are on the same 256 Hz grid in practice)
    let ecg_on: Option<Vec<f64>> = ecg_hep.map(|e| {
        times
            .iter()
            .map(|&t| {
                let j = ecg_times.partition_point(|&x| x < t);
                let cand = [j.saturating_sub(1), j.min(ecg_times.len().saturating_sub(1))];
                let k = cand.into_iter().min_by(|&a, &b| (ecg_times[a] - t).abs().total_cmp(&(ecg_times[b] - t).abs())).unwrap_or(0);
                if ecg_times.is_empty() || (ecg_times[k] - t).abs() > 0.5 / 256.0 + 1e-9 {
                    f64::NAN
                } else {
                    e[k]
                }
            })
            .collect()
    });
    let post = idx(0.0, f64::INFINITY);
    let edges = bin_edges(times.last().copied().unwrap_or(0.0), opts);
    // half-open bins [a, b) like hep_features_all.py
    let bin_idx: Vec<Vec<usize>> =
        edges.iter().map(|&(a, b)| (0..times.len()).filter(|&i| times[i] >= a - 1e-9 && times[i] < b - 1e-9).collect()).collect();
    ch_names
        .iter()
        .zip(hep)
        .map(|(c, v)| {
            let off = bl.as_ref().map(|b| mean(&b.iter().map(|&i| v[i]).collect::<Vec<_>>())).unwrap_or(0.0);
            let off = if off.is_finite() { off } else { 0.0 };
            let x: Vec<f64> = v.iter().map(|a| (a - off) * 1e6).collect();
            let mut f = HepChannelFeatures { channel: c.clone(), flipped: flipped.contains(c), ..Default::default() };
            for (k, w) in opts.windows.iter().enumerate() {
                let ii = idx(w.t0, w.t1);
                let seg: Vec<f64> = ii.iter().map(|&i| x[i]).collect();
                f.windows.push((mean(&seg), mean(&seg.iter().map(|a| a.abs()).collect::<Vec<_>>())));
                if k == 0 {
                    let (mut pk, mut pt, mut tr, mut tt) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
                    for &i in &ii {
                        if x[i].is_finite() && (pk.is_nan() || x[i] > pk) {
                            pk = x[i];
                            pt = times[i] * 1000.0;
                        }
                        if x[i].is_finite() && (tr.is_nan() || x[i] < tr) {
                            tr = x[i];
                            tt = times[i] * 1000.0;
                        }
                    }
                    (f.peak_uv, f.peak_ms, f.trough_uv, f.trough_ms) = (pk, pt, tr, tt);
                    let rms_main = mean(&seg.iter().map(|a| a * a).collect::<Vec<_>>()).sqrt();
                    f.pre_rms_uv = mean(&pre.iter().map(|&i| x[i] * x[i]).collect::<Vec<_>>()).sqrt();
                    f.snr = if f.pre_rms_uv > 0.0 { rms_main / f.pre_rms_uv } else { f64::NAN };
                }
            }
            f.bins = bin_idx.iter().map(|ii| mean(&ii.iter().map(|&i| x[i]).collect::<Vec<_>>())).collect();
            f.ecg_corr = match &ecg_on {
                Some(e) => pearson(&post.iter().map(|&i| x[i]).collect::<Vec<_>>(), &post.iter().map(|&i| e[i]).collect::<Vec<_>>()),
                None => f64::NAN,
            };
            f
        })
        .collect()
}

/// One row per channel.
pub fn channels_table(project: &str, stage: &str, pid: &str, variant: &str, opts: &HepFeatureOptions, tmax: f64, f: &[HepChannelFeatures]) -> Table {
    let n = f.len();
    let mut t = Table::new("HEP amplitude features per channel (windows in ms after the R-peak)");
    t.push("project", "", Col::Str(rep(project, n)));
    t.push("stage", "", Col::Str(rep(stage, n)));
    t.push("patient_id", "", Col::Str(rep(pid, n)));
    t.push("variant", "hep | hep_ica", Col::Str(rep(variant, n)));
    t.push("channel", "", Col::Str(f.iter().map(|x| x.channel.clone()).collect()));
    t.push("region", "", Col::StrN(f.iter().map(|x| region(&x.channel).map(str::to_string)).collect()));
    t.push("flipped", "", Col::Bool(f.iter().map(|x| x.flipped).collect()));
    for (k, w) in opts.windows.iter().enumerate() {
        t.push(&format!("mean_{}_uV", w.name), "uV", Col::F64N(f.iter().map(|x| x.windows[k].0).collect()));
        t.push(&format!("mean_abs_{}_uV", w.name), "uV", Col::F64N(f.iter().map(|x| x.windows[k].1).collect()));
    }
    t.push("peak_uV", "uV", Col::F64N(f.iter().map(|x| x.peak_uv).collect()));
    t.push("peak_ms", "ms", Col::F64N(f.iter().map(|x| x.peak_ms).collect()));
    t.push("trough_uV", "uV", Col::F64N(f.iter().map(|x| x.trough_uv).collect()));
    t.push("trough_ms", "ms", Col::F64N(f.iter().map(|x| x.trough_ms).collect()));
    t.push("peak_to_peak_uV", "uV", Col::F64N(f.iter().map(|x| x.peak_uv - x.trough_uv).collect()));
    t.push("pre_rms_uV", "uV", Col::F64N(f.iter().map(|x| x.pre_rms_uv).collect()));
    t.push("snr", "ratio", Col::F64N(f.iter().map(|x| x.snr).collect()));
    t.push("ecg_corr", "pearson r", Col::F64N(f.iter().map(|x| x.ecg_corr).collect()));
    for (k, &(a, b)) in bin_edges(tmax, opts).iter().enumerate() {
        t.push(&bin_name(a, b), "uV", Col::F64N(f.iter().map(|x| x.bins.get(k).copied().unwrap_or(f64::NAN)).collect()));
    }
    t
}

/// Research-table scalars: region means of every feature + main-window mean per channel.
pub fn scalars(prefix: &str, opts: &HepFeatureOptions, tmax: f64, f: &[HepChannelFeatures]) -> Vec<(String, f64)> {
    let mut s = vec![];
    type G = Box<dyn Fn(&HepChannelFeatures) -> f64>;
    let mut feats: Vec<(String, G)> = vec![];
    for (k, w) in opts.windows.iter().enumerate() {
        feats.push((format!("mean_{}_uV", w.name), Box::new(move |x: &HepChannelFeatures| x.windows[k].0)));
        feats.push((format!("mean_abs_{}_uV", w.name), Box::new(move |x: &HepChannelFeatures| x.windows[k].1)));
    }
    feats.push(("peak_uV".into(), Box::new(|x| x.peak_uv)));
    feats.push(("peak_ms".into(), Box::new(|x| x.peak_ms)));
    feats.push(("trough_uV".into(), Box::new(|x| x.trough_uv)));
    feats.push(("trough_ms".into(), Box::new(|x| x.trough_ms)));
    feats.push(("snr".into(), Box::new(|x| x.snr)));
    feats.push(("ecg_corr".into(), Box::new(|x| x.ecg_corr)));
    feats.push(("abs_ecg_corr".into(), Box::new(|x| x.ecg_corr.abs())));
    for (k, &(a, b)) in bin_edges(tmax, opts).iter().enumerate() {
        feats.push((bin_name(a, b), Box::new(move |x: &HepChannelFeatures| x.bins.get(k).copied().unwrap_or(f64::NAN))));
    }
    for r in REGIONS {
        let sel: Vec<&HepChannelFeatures> = f.iter().filter(|x| region(&x.channel).is_some_and(|g| r == "all" || g == r)).collect();
        if sel.is_empty() {
            continue;
        }
        for (n, g) in &feats {
            s.push((format!("{prefix}_{r}_{n}"), mean(&sel.iter().map(|x| g(x)).collect::<Vec<_>>())));
        }
    }
    s.push((format!("{prefix}_n_flipped"), f.iter().filter(|x| x.flipped).count() as f64));
    if let Some(w) = opts.windows.first() {
        for x in f {
            s.push((format!("{prefix}_{}_mean_{}_uV", x.channel, w.name), x.windows[0].0));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_and_regions() {
        let w = parse_windows("200-400, -100:0").unwrap();
        assert_eq!(w[0], HepWindow { name: "200_400".into(), t0: 0.2, t1: 0.4 });
        assert_eq!(w[1].name, "m100_0");
        assert!(parse_windows("400-200").is_err());
        assert_eq!(region("Fp1"), Some("frontal"));
        assert_eq!(region("Cz"), Some("central"));
        assert_eq!(region("PO7"), Some("parietal"));
        assert_eq!(region("T8"), Some("temporal"));
        assert_eq!(region("ECG"), None);
    }

    #[test]
    fn features_of_a_bump() {
        let times: Vec<f64> = (-77..=102).map(|i| i as f64 / 256.0).collect();
        let x: Vec<f64> = times.iter().map(|&t| if (0.25..=0.3).contains(&t) { 2e-6 } else { 0.0 }).collect();
        let ecg: Vec<f64> = times.iter().map(|&t| (t * 20.0).sin()).collect();
        let opts = HepFeatureOptions::default();
        let f = hep_features(&times, &["Cz".into()], &[x], &[], &times, Some(&ecg), &opts);
        assert!((f[0].peak_uv - 2.0).abs() < 1e-12);
        assert!(f[0].peak_ms >= 250.0 && f[0].peak_ms <= 300.0);
        assert_eq!(f[0].trough_uv, 0.0);
        assert!(f[0].windows[0].0 > 0.0);
        assert!(f[0].snr.is_nan()); // pre-R is flat zero
        assert_eq!(f[0].bins.len(), 8); // 0..400 ms (epoch ends at 398 ms, within the edge tolerance)
        assert!(f[0].bins[5] > 0.0 && f[0].bins[0] == 0.0);
    }
}
