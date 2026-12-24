//! Patient-specific cardiac field artifact removal (ps-CFAR), as in
//! the reference patient-specific CFAR implementation (`cfa_pattern`, `project_out`, `cfa_r2`,
//! `cfa_power`, `cardiac_fraction`) and `validate_ps_cfar.py`.
//!
//! 1. Epoch the EEG around the patient's own R-peaks (-0.3..+0.4 s, epochs running off either edge
//!    dropped: `epoch_around_r_peaks`) and average -> evoked matrix (channels x time).
//! 2. Centre every channel over time and take the first left singular vector `u` (unit norm over
//!    channels): the dominant scalp direction of the heartbeat-locked signal = the CFA pattern.
//! 3. Project it out of every EEG sample (signal-space projection): `x <- x - u (u' x)`.
//!
//! Only EEG-typed channels are touched; the ECG is used only through its R-peaks (and to score the
//! result). The projection is sign-invariant, so `u`'s sign is normalised (largest |entry| > 0)
//! only for reporting. Scores (µV, outside the QRS: |t| > 50 ms):
//! * `r2`: mean over channels of corr(evoked EEG, evoked ECG)^2;
//! * `power`: mean over channels of r2 x var(evoked EEG) (µV^2, "CFA power");
//! * `cardiac_fraction`: share of continuous EEG variance carried by the evoked template
//!   overlap-added at every beat;
//!   each before (`*_raw`) and after (`*_clean`) cleaning, plus the variance removed and the share of
//!   evoked energy in the first singular component (`pattern_share`, how one-dimensional the CFA is).

use crate::raw::{ChType, Raw};
use nalgebra::DMatrix;

pub const TMIN: f64 = -0.3;
pub const TMAX: f64 = 0.4;
pub const QRS_EXCLUDE_SEC: f64 = 0.05;
/// Fewer usable beats than this -> CFAR is skipped (the HEP is left uncleaned).
pub const MIN_BEATS: usize = 20;

#[derive(Clone, Debug, Default)]
pub struct CfarReport {
    pub applied: bool,
    pub skipped: Option<String>,
    pub channels: Vec<String>,
    /// CFA spatial pattern (unit norm, sign: largest |entry| positive), channel order = `channels`
    pub pattern: Vec<f64>,
    pub pattern_share: f64,
    pub n_beats: usize,
    pub r2_raw: f64,
    pub r2_clean: f64,
    pub power_raw: f64,
    pub power_clean: f64,
    pub cardiac_fraction_raw: f64,
    pub cardiac_fraction_clean: f64,
    /// 1 - sum var(clean) / sum var(raw) over the EEG channels (continuous signal)
    pub variance_removed: f64,
    /// per channel r2 before / after
    pub r2_raw_ch: Vec<f64>,
    pub r2_clean_ch: Vec<f64>,
}

fn window(sfreq: f64) -> (usize, usize) {
    ((-TMIN * sfreq).round() as usize, (TMAX * sfreq).round() as usize)
}

fn valid_peaks(peaks: &[i64], pre: usize, post: usize, n: usize) -> Vec<usize> {
    peaks.iter().filter(|&&p| p >= pre as i64 && (p as usize) + post <= n).map(|&p| p as usize).collect()
}

/// Evoked average (rows x (pre+post)) of `rows` around `peaks`.
pub fn evoked(rows: &[&[f64]], peaks: &[usize], pre: usize, post: usize) -> Vec<Vec<f64>> {
    let len = pre + post;
    rows.iter()
        .map(|x| {
            let mut acc = vec![0.0; len];
            for &p in peaks {
                for (a, v) in acc.iter_mut().zip(&x[p - pre..p + post]) {
                    *a += v;
                }
            }
            let k = peaks.len().max(1) as f64;
            acc.iter().map(|a| a / k).collect()
        })
        .collect()
}

/// First left singular vector of the row-centred evoked matrix and its energy share.
pub fn cfa_pattern(ev: &[Vec<f64>]) -> (Vec<f64>, f64) {
    let c = ev.len();
    let centred: Vec<Vec<f64>> = ev
        .iter()
        .map(|r| {
            let m = r.iter().sum::<f64>() / r.len().max(1) as f64;
            r.iter().map(|v| v - m).collect()
        })
        .collect();
    let mut g = DMatrix::<f64>::zeros(c, c);
    for i in 0..c {
        for j in i..c {
            let s: f64 = centred[i].iter().zip(&centred[j]).map(|(a, b)| a * b).sum();
            g[(i, j)] = s;
            g[(j, i)] = s;
        }
    }
    let eig = g.symmetric_eigen();
    let (mut k, mut best) = (0, f64::NEG_INFINITY);
    for (i, &l) in eig.eigenvalues.iter().enumerate() {
        if l > best {
            best = l;
            k = i;
        }
    }
    let total: f64 = eig.eigenvalues.iter().map(|l| l.max(0.0)).sum();
    let mut u: Vec<f64> = eig.eigenvectors.column(k).iter().copied().collect();
    let nrm = u.iter().map(|v| v * v).sum::<f64>().sqrt();
    if nrm > 0.0 {
        u.iter_mut().for_each(|v| *v /= nrm);
    }
    let imax = (0..c).max_by(|&a, &b| u[a].abs().total_cmp(&u[b].abs())).unwrap_or(0);
    if c > 0 && u[imax] < 0.0 {
        u.iter_mut().for_each(|v| *v = -*v);
    }
    (u, if total > 0.0 { best.max(0.0) / total } else { f64::NAN })
}

/// `x <- x - u (u' x)` for every sample of the rows in `data`.
pub fn project_out(data: &mut [Vec<f64>], u: &[f64]) {
    let n = data.first().map_or(0, |r| r.len());
    for t in 0..n {
        let s: f64 = data.iter().zip(u).map(|(r, w)| r[t] * w).sum();
        for (r, w) in data.iter_mut().zip(u) {
            r[t] -= w * s;
        }
    }
}

fn var(x: &[f64]) -> f64 {
    let n = x.len().max(1) as f64;
    let m = x.iter().sum::<f64>() / n;
    x.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / n
}

fn corr2(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma) * (x - ma);
        bb += (y - mb) * (y - mb);
    }
    if aa == 0.0 || bb == 0.0 {
        f64::NAN
    } else {
        ab * ab / (aa * bb)
    }
}

fn nanmean(v: &[f64]) -> f64 {
    let ok: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if ok.is_empty() {
        f64::NAN
    } else {
        ok.iter().sum::<f64>() / ok.len() as f64
    }
}

/// (per-channel r2, CFA power, cardiac fraction) of `eeg` (µV rows) given the evoked ECG.
fn scores(eeg: &[Vec<f64>], ecg_ev: &[f64], peaks: &[usize], pre: usize, post: usize, sfreq: f64) -> (Vec<f64>, f64, f64) {
    let rows: Vec<&[f64]> = eeg.iter().map(|r| r.as_slice()).collect();
    let ev = evoked(&rows, peaks, pre, post);
    let keep: Vec<usize> = (0..pre + post).filter(|&i| ((i as f64 - pre as f64) / sfreq).abs() > QRS_EXCLUDE_SEC).collect();
    let e_k: Vec<f64> = keep.iter().map(|&i| ecg_ev[i]).collect();
    let mut r2 = vec![];
    let mut pw = vec![];
    for r in &ev {
        let x: Vec<f64> = keep.iter().map(|&i| r[i]).collect();
        let c = corr2(&x, &e_k);
        r2.push(c);
        pw.push(c * var(&x));
    }
    // cardiac fraction: overlap-add the template at every beat
    let n = eeg.first().map_or(0, |r| r.len());
    let mut fr = vec![];
    for (r, t) in eeg.iter().zip(&ev) {
        let mut card = vec![0.0; n];
        for &p in peaks {
            for (j, v) in t.iter().enumerate() {
                card[p - pre + j] += v;
            }
        }
        let vr = var(r);
        fr.push(if vr > 0.0 { var(&card) / vr } else { f64::NAN });
    }
    (r2, nanmean(&pw), nanmean(&fr))
}

/// ps-CFAR on the EEG channels of `raw` (volts) using `rpeaks` (samples at `raw.sfreq`) and the
/// ECG channel `ecg_idx` for scoring. Modifies `raw` in place when applied.
pub fn apply_ps_cfar(raw: &mut Raw, rpeaks: &[i64], ecg_idx: Option<usize>) -> CfarReport {
    let sfreq = raw.sfreq;
    let eeg_idx: Vec<usize> = (0..raw.ch_names.len()).filter(|&i| raw.ch_types[i] == ChType::Eeg).collect();
    let mut rep = CfarReport { channels: eeg_idx.iter().map(|&i| raw.ch_names[i].clone()).collect(), ..Default::default() };
    if eeg_idx.len() < 2 {
        rep.skipped = Some("fewer than 2 EEG channels".into());
        return rep;
    }
    let n = raw.data[eeg_idx[0]].len();
    let (pre, post) = window(sfreq);
    let peaks = valid_peaks(rpeaks, pre, post, n);
    rep.n_beats = peaks.len();
    if peaks.len() < MIN_BEATS {
        rep.skipped = Some(format!("only {} usable R-peaks (< {MIN_BEATS})", peaks.len()));
        return rep;
    }
    let mut eeg: Vec<Vec<f64>> = eeg_idx.iter().map(|&i| raw.data[i].iter().map(|v| v * 1e6).collect()).collect();
    let rows: Vec<&[f64]> = eeg.iter().map(|r| r.as_slice()).collect();
    let ev = evoked(&rows, &peaks, pre, post);
    if ev.iter().flatten().any(|v| !v.is_finite()) {
        rep.skipped = Some("non-finite EEG around the R-peaks".into());
        return rep;
    }
    let (u, share) = cfa_pattern(&ev);
    let ecg_ev = ecg_idx.map(|e| {
        let x: Vec<f64> = raw.data[e].iter().map(|v| v * 1e6).collect();
        evoked(&[x.as_slice()], &peaks, pre, post).remove(0)
    });
    let var_raw: f64 = eeg.iter().map(|r| var(r)).sum();
    if let Some(e) = &ecg_ev {
        let (r2, p, f) = scores(&eeg, e, &peaks, pre, post, sfreq);
        (rep.r2_raw, rep.power_raw, rep.cardiac_fraction_raw) = (nanmean(&r2), p, f);
        rep.r2_raw_ch = r2;
    }
    project_out(&mut eeg, &u);
    if let Some(e) = &ecg_ev {
        let (r2, p, f) = scores(&eeg, e, &peaks, pre, post, sfreq);
        (rep.r2_clean, rep.power_clean, rep.cardiac_fraction_clean) = (nanmean(&r2), p, f);
        rep.r2_clean_ch = r2;
    } else {
        (rep.r2_raw, rep.r2_clean, rep.power_raw, rep.power_clean) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
        (rep.cardiac_fraction_raw, rep.cardiac_fraction_clean) = (f64::NAN, f64::NAN);
    }
    let var_clean: f64 = eeg.iter().map(|r| var(r)).sum();
    rep.variance_removed = if var_raw > 0.0 { 1.0 - var_clean / var_raw } else { f64::NAN };
    for (k, &i) in eeg_idx.iter().enumerate() {
        raw.data[i] = eeg[k].iter().map(|v| v / 1e6).collect();
    }
    rep.pattern = u;
    rep.pattern_share = share;
    rep.applied = true;
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_an_injected_cardiac_pattern() {
        // 4 channels of noise + a fixed spatial pattern x heartbeat template at every beat
        let sf = 256.0;
        let n = 256 * 120;
        let mut s: u64 = 7;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s as f64 / u64::MAX as f64) - 0.5
        };
        let w = [1.0, -0.5, 0.25, 0.8];
        let peaks: Vec<i64> = (1..140).map(|k| k * 220).filter(|&p| (p as usize) < n - 200).collect();
        let mut ecg = vec![0.0; n];
        for &p in &peaks {
            for j in 0..20 {
                ecg[p as usize + j] += (j as f64 / 3.0).sin() * 1e-3;
            }
        }
        let mut data: Vec<Vec<f64>> = (0..4).map(|_| (0..n).map(|_| rnd() * 2e-6).collect()).collect();
        for (c, row) in data.iter_mut().enumerate() {
            for (t, v) in row.iter_mut().enumerate() {
                *v += w[c] * ecg[t] * 5e-3;
            }
        }
        let mut names: Vec<String> = ["F3", "F4", "C3", "C4"].iter().map(|s| s.to_string()).collect();
        names.push("ECG".into());
        let mut types = vec![ChType::Eeg; 4];
        types.push(ChType::Ecg);
        data.push(ecg);
        let mut raw = Raw { data, sfreq: sf, ch_names: names, ch_types: types };
        let rep = apply_ps_cfar(&mut raw, &peaks, Some(4));
        assert!(rep.applied, "{:?}", rep.skipped);
        let nw = (w.iter().map(|v| v * v).sum::<f64>()).sqrt();
        let cos: f64 = rep.pattern.iter().zip(&w).map(|(a, b)| a * b / nw).sum::<f64>().abs();
        assert!(cos > 0.99, "cos {cos}");
        assert!(rep.power_clean < rep.power_raw * 0.05, "{} -> {}", rep.power_raw, rep.power_clean);
        assert!(rep.r2_raw > rep.r2_clean);
    }
}
