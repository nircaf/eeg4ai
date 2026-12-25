//! Paroxysmal slow wave events (PSWE).
//!
//! A PSWE is a stretch of EEG in which the power spectrum shifts below a frequency threshold for
//! several seconds (Milikovsky et al., Sci. Transl. Med. 2019). Detection, per EEG channel:
//!
//! 1. Sliding windows of `window_s` seconds every `step_s` seconds (defaults 2 s / 1 s).
//! 2. Per window, the Welch PSD over `fmin..fmax` Hz (MNE `psd_array_welch`, n_fft = 1 s, Hamming), and
//!    its power frequency: the **median** power frequency by default (the frequency splitting the
//!    in-band power in half, linearly interpolated between bins), or the mean power frequency
//!    (`sum(f P) / sum(P)`, the definition used by the legacy `recordings` features) with `Mpf::Mean`.
//! 3. Windows below `threshold_hz` (default 6 Hz) are slow. Runs of consecutive slow windows form a
//!    candidate event spanning `[first start, last start + window_s]`; candidates shorter than
//!    `min_duration_s` (default 5 s) are discarded.
//! 4. Multichannel (global) events: the time intervals in which at least `min_channels` channels
//!    (default: max(2, 25 % of the channels)) are inside a channel event at the same time.
//!
//! All parameters are recorded in the output metadata, so the definition used is always explicit.

use super::eeg_features::MneWelch;
use super::research_table::{Col, Table};
use crate::raw::{ChType, Raw};
use anyhow::Result;
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mpf {
    Median,
    Mean,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PsweOptions {
    pub window_s: f64,
    pub step_s: f64,
    pub fmin: f64,
    pub fmax: f64,
    pub threshold_hz: f64,
    pub min_duration_s: f64,
    pub mpf: Mpf,
    /// Minimum simultaneous channels for a global event; 0 = max(2, ceil(25 % of channels)).
    pub min_channels: usize,
}

impl Default for PsweOptions {
    fn default() -> Self {
        PsweOptions { window_s: 2.0, step_s: 1.0, fmin: 1.0, fmax: 40.0, threshold_hz: 6.0, min_duration_s: 5.0, mpf: Mpf::Median, min_channels: 0 }
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    pub channel: String,
    pub onset_s: f64,
    pub offset_s: f64,
    pub mean_mpf: f64,
    pub min_mpf: f64,
    /// Peak number of channels in an event at the same time during this event (itself included).
    pub extent: usize,
}

#[derive(Clone, Debug)]
pub struct GlobalEvent {
    pub onset_s: f64,
    pub offset_s: f64,
    pub max_channels: usize,
    pub channels: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct PsweResult {
    pub channels: Vec<String>,
    pub duration_s: f64,
    pub win_starts_s: Vec<f64>,
    /// Power frequency per channel per window (Hz).
    pub mpf: Vec<Vec<f64>>,
    pub events: Vec<Event>,
    pub global: Vec<GlobalEvent>,
    pub min_channels: usize,
    pub threshold_hz: f64,
}

/// Median power frequency of `p` over `f` (uniform bins), linearly interpolated inside the bin
/// where the cumulative power crosses half of the total.
pub fn median_frequency(p: &[f64], f: &[f64]) -> f64 {
    let total: f64 = p.iter().sum();
    if !(total > 0.0) || p.is_empty() {
        return f64::NAN;
    }
    let half = total / 2.0;
    let df = if f.len() > 1 { f[1] - f[0] } else { 1.0 };
    let mut c = 0.0;
    for (k, &pk) in p.iter().enumerate() {
        if c + pk >= half {
            let frac = if pk > 0.0 { (half - c) / pk } else { 0.0 };
            // bin k covers [f_k - df/2, f_k + df/2]
            return f[k] - df / 2.0 + frac * df;
        }
        c += pk;
    }
    f[f.len() - 1]
}

pub fn detect(raw: &Raw, o: &PsweOptions) -> Result<PsweResult> {
    let sf = raw.sfreq;
    let idx: Vec<usize> = (0..raw.n_channels()).filter(|&i| raw.ch_types[i] == ChType::Eeg).collect();
    let channels: Vec<String> = idx.iter().map(|&i| raw.ch_names[i].clone()).collect();
    let n = raw.n_times();
    let wlen = (o.window_s * sf).round() as usize;
    let step = ((o.step_s * sf).round() as usize).max(1);
    let n_fft = (sf.round() as usize).min(wlen).max(8);
    let mut res = PsweResult { channels: channels.clone(), duration_s: n as f64 / sf, threshold_hz: o.threshold_hz, ..Default::default() };
    if idx.is_empty() || n < wlen || wlen == 0 {
        return Ok(res);
    }
    let welch = MneWelch::new(sf, o.fmin, o.fmax, n_fft, wlen)?;
    let starts: Vec<usize> = (0..=(n - wlen)).step_by(step).collect();
    res.win_starts_s = starts.iter().map(|&s| s as f64 / sf).collect();
    res.mpf = idx
        .par_iter()
        .map(|&i| {
            let x = &raw.data[i];
            starts
                .iter()
                .map(|&s| {
                    let p = welch.psd(&x[s..s + wlen]);
                    match o.mpf {
                        Mpf::Median => median_frequency(&p, &welch.freqs),
                        Mpf::Mean => {
                            let tot: f64 = p.iter().sum();
                            p.iter().zip(&welch.freqs).map(|(a, b)| a * b).sum::<f64>() / tot
                        }
                    }
                })
                .collect()
        })
        .collect();

    // channel events
    for (c, m) in res.mpf.iter().enumerate() {
        let mut k = 0;
        while k < m.len() {
            if m[k] < o.threshold_hz {
                let a = k;
                while k + 1 < m.len() && m[k + 1] < o.threshold_hz {
                    k += 1;
                }
                let onset = res.win_starts_s[a];
                let offset = res.win_starts_s[k] + o.window_s;
                if offset - onset >= o.min_duration_s - 1e-9 {
                    let seg = &m[a..=k];
                    res.events.push(Event {
                        channel: channels[c].clone(),
                        onset_s: onset,
                        offset_s: offset,
                        mean_mpf: seg.iter().sum::<f64>() / seg.len() as f64,
                        min_mpf: seg.iter().copied().fold(f64::INFINITY, f64::min),
                        extent: 1,
                    });
                }
            }
            k += 1;
        }
    }

    // concurrency profile: sweep over event boundaries
    let mut pts: Vec<(f64, i32, usize)> = vec![];
    for (e, ev) in res.events.iter().enumerate() {
        pts.push((ev.onset_s, 1, e));
        pts.push((ev.offset_s, -1, e));
    }
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))); // ends before starts at equal times
    let nch = channels.len();
    let min_ch = if o.min_channels > 0 { o.min_channels } else { 2.max((0.25 * nch as f64).ceil() as usize) };
    res.min_channels = min_ch;
    let mut active: Vec<usize> = vec![];
    let mut cur: Option<GlobalEvent> = None;
    for (t, kind, e) in pts {
        if kind == 1 {
            active.push(e);
        } else {
            active.retain(|&x| x != e);
        }
        let k = active.len();
        for &a in &active {
            res.events[a].extent = res.events[a].extent.max(k);
        }
        if k >= min_ch {
            let g = cur.get_or_insert(GlobalEvent { onset_s: t, offset_s: t, max_channels: 0, channels: vec![] });
            g.max_channels = g.max_channels.max(k);
            for &a in &active {
                if !g.channels.contains(&res.events[a].channel) {
                    g.channels.push(res.events[a].channel.clone());
                }
            }
        } else if let Some(mut g) = cur.take() {
            g.offset_s = t;
            res.global.push(g);
        }
    }
    Ok(res)
}

fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        f64::NAN
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let m = s.len() / 2;
    if s.len() % 2 == 1 {
        s[m]
    } else {
        0.5 * (s[m - 1] + s[m])
    }
}

/// Per-subject scalars (`pswe_*`): channel means of the per-channel rates, plus global-event measures.
pub fn scalars(r: &PsweResult) -> Vec<(String, f64)> {
    let minutes = r.duration_s / 60.0;
    let dur: Vec<f64> = r.events.iter().map(|e| e.offset_s - e.onset_s).collect();
    let mut rate_ch = vec![];
    let mut pct_ch = vec![];
    let mut out: Vec<(String, f64)> = vec![];
    for (c, ch) in r.channels.iter().enumerate() {
        let ev: Vec<&Event> = r.events.iter().filter(|e| &e.channel == ch).collect();
        let rate = if minutes > 0.0 { ev.len() as f64 / minutes } else { f64::NAN };
        let pct = if r.duration_s > 0.0 { 100.0 * ev.iter().map(|e| e.offset_s - e.onset_s).sum::<f64>() / r.duration_s } else { f64::NAN };
        rate_ch.push(rate);
        pct_ch.push(pct);
        let _ = c;
    }
    let all_mpf: Vec<f64> = r.mpf.iter().flatten().copied().filter(|v| v.is_finite()).collect();
    let gdur: Vec<f64> = r.global.iter().map(|g| g.offset_s - g.onset_s).collect();
    out.push(("pswe_n_events".into(), r.events.len() as f64));
    out.push(("pswe_rate_per_min".into(), mean(&rate_ch)));
    out.push(("pswe_time_pct".into(), mean(&pct_ch)));
    out.push(("pswe_mean_duration_s".into(), mean(&dur)));
    out.push(("pswe_median_duration_s".into(), median(&dur)));
    out.push(("pswe_max_duration_s".into(), dur.iter().copied().fold(f64::NAN, f64::max)));
    out.push(("pswe_event_mpf_hz".into(), mean(&r.events.iter().map(|e| e.mean_mpf).collect::<Vec<_>>())));
    out.push(("pswe_mean_extent_channels".into(), mean(&r.events.iter().map(|e| e.extent as f64).collect::<Vec<_>>())));
    out.push(("pswe_channels_with_events".into(), rate_ch.iter().filter(|&&x| x > 0.0).count() as f64));
    out.push(("pswe_global_n_events".into(), r.global.len() as f64));
    out.push(("pswe_global_rate_per_min".into(), if minutes > 0.0 { r.global.len() as f64 / minutes } else { f64::NAN }));
    out.push(("pswe_global_time_pct".into(), if r.duration_s > 0.0 { 100.0 * gdur.iter().sum::<f64>() / r.duration_s } else { f64::NAN }));
    out.push(("pswe_global_mean_duration_s".into(), mean(&gdur)));
    out.push(("pswe_mpf_median_hz".into(), median(&all_mpf)));
    out.push(("pswe_slow_window_pct".into(), if all_mpf.is_empty() { f64::NAN } else { 100.0 * all_mpf.iter().filter(|&&v| v < r.threshold_hz).count() as f64 / all_mpf.len() as f64 }));
    for (c, ch) in r.channels.iter().enumerate() {
        out.push((format!("pswe_rate_per_min_{ch}"), rate_ch[c]));
    }
    out
}

pub fn events_table(project: &str, stage: &str, pid: &str, r: &PsweResult, offset_s: f64) -> Table {
    let n = r.events.len();
    let mut t = Table::new("Paroxysmal slow wave events per EEG channel (onset/offset in seconds from recording start)");
    t.push("project", "", Col::Str(vec![project.into(); n]));
    t.push("stage", "", Col::Str(vec![stage.into(); n]));
    t.push("patient_id", "", Col::Str(vec![pid.into(); n]));
    t.push("channel", "", Col::Str(r.events.iter().map(|e| e.channel.clone()).collect()));
    t.push("onset_s", "s", Col::F64(r.events.iter().map(|e| e.onset_s + offset_s).collect()));
    t.push("offset_s", "s", Col::F64(r.events.iter().map(|e| e.offset_s + offset_s).collect()));
    t.push("duration_s", "s", Col::F64(r.events.iter().map(|e| e.offset_s - e.onset_s).collect()));
    t.push("mean_mpf_hz", "Hz", Col::F64(r.events.iter().map(|e| e.mean_mpf).collect()));
    t.push("min_mpf_hz", "Hz", Col::F64(r.events.iter().map(|e| e.min_mpf).collect()));
    t.push("extent_channels", "count", Col::I64(r.events.iter().map(|e| e.extent as i64).collect()));
    t
}

pub fn global_table(project: &str, stage: &str, pid: &str, r: &PsweResult, offset_s: f64) -> Table {
    let n = r.global.len();
    let mut t = Table::new("Multichannel (global) PSWE: intervals with at least min_channels channels in a PSWE at once");
    t.push("project", "", Col::Str(vec![project.into(); n]));
    t.push("stage", "", Col::Str(vec![stage.into(); n]));
    t.push("patient_id", "", Col::Str(vec![pid.into(); n]));
    t.push("onset_s", "s", Col::F64(r.global.iter().map(|g| g.onset_s + offset_s).collect()));
    t.push("offset_s", "s", Col::F64(r.global.iter().map(|g| g.offset_s + offset_s).collect()));
    t.push("duration_s", "s", Col::F64(r.global.iter().map(|g| g.offset_s - g.onset_s).collect()));
    t.push("max_channels", "count", Col::I64(r.global.iter().map(|g| g.max_channels as i64).collect()));
    t.push("channels", "comma-separated", Col::Str(r.global.iter().map(|g| g.channels.join(",")).collect()));
    t
}

/// Per-window power frequency (long format): channel, window start, power frequency, slow flag.
pub fn windows_table(project: &str, stage: &str, pid: &str, r: &PsweResult, offset_s: f64, threshold_hz: f64) -> Table {
    let nw = r.win_starts_s.len();
    let n = nw * r.channels.len();
    let mut t = Table::new("PSWE power frequency per channel and sliding window");
    t.push("project", "", Col::Str(vec![project.into(); n]));
    t.push("stage", "", Col::Str(vec![stage.into(); n]));
    t.push("patient_id", "", Col::Str(vec![pid.into(); n]));
    t.push("channel", "", Col::Str(r.channels.iter().flat_map(|c| std::iter::repeat(c.clone()).take(nw)).collect()));
    t.push("start_s", "s", Col::F64((0..n).map(|i| r.win_starts_s[i % nw] + offset_s).collect()));
    t.push("mpf_hz", "Hz", Col::F64(r.mpf.iter().flatten().copied().collect()));
    t.push("slow", "", Col::Bool(r.mpf.iter().flatten().map(|&v| v < threshold_hz).collect()));
    t
}

pub fn meta(o: &PsweOptions, r: &PsweResult) -> Vec<(String, String)> {
    vec![
        ("neeg4speed.pswe_window_s".into(), format!("{}", o.window_s)),
        ("neeg4speed.pswe_step_s".into(), format!("{}", o.step_s)),
        ("neeg4speed.pswe_band_hz".into(), format!("{}-{}", o.fmin, o.fmax)),
        ("neeg4speed.pswe_threshold_hz".into(), format!("{}", o.threshold_hz)),
        ("neeg4speed.pswe_min_duration_s".into(), format!("{}", o.min_duration_s)),
        ("neeg4speed.pswe_frequency".into(), format!("{:?}", o.mpf).to_lowercase()),
        ("neeg4speed.pswe_min_channels_global".into(), format!("{}", r.min_channels)),
        ("neeg4speed.pswe_duration_analysed_s".into(), format!("{}", r.duration_s)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_with(data: Vec<Vec<f64>>, sf: f64) -> Raw {
        let n = data.len();
        Raw { data, ch_names: (0..n).map(|i| format!("C{i}")).collect(), ch_types: vec![ChType::Eeg; n], sfreq: sf }
    }

    #[test]
    fn median_frequency_interpolates() {
        let f: Vec<f64> = (1..=10).map(|x| x as f64).collect();
        let p = vec![1.0; 10];
        // half of 10 = 5 reached exactly at the end of bin 5 (5 Hz bin covers 4.5..5.5)
        assert!((median_frequency(&p, &f) - 5.5).abs() < 1e-12);
    }

    #[test]
    fn detects_a_slow_burst() {
        let sf = 256.0;
        let n = (60.0 * sf) as usize;
        // 10 Hz everywhere, 3 Hz between 20 s and 32 s on both channels, 3 Hz 40-42 s on one (too short)
        let mk = |slow2: bool| -> Vec<f64> {
            (0..n)
                .map(|i| {
                    let t = i as f64 / sf;
                    let f = if (20.0..32.0).contains(&t) || (slow2 && (40.0..42.0).contains(&t)) { 3.0 } else { 10.0 };
                    (2.0 * std::f64::consts::PI * f * t).sin() * 1e-5
                })
                .collect()
        };
        let raw = raw_with(vec![mk(true), mk(false)], sf);
        let r = detect(&raw, &PsweOptions::default()).unwrap();
        let ev: Vec<&Event> = r.events.iter().filter(|e| e.channel == "C0").collect();
        assert_eq!(ev.len(), 1, "{:?}", r.events);
        assert!((ev[0].onset_s - 20.0).abs() <= 1.0 && (ev[0].offset_s - 32.0).abs() <= 1.0, "{:?}", ev[0]);
        assert_eq!(ev[0].extent, 2);
        assert_eq!(r.global.len(), 1);
        let s = scalars(&r);
        let get = |k: &str| s.iter().find(|(n, _)| n == k).unwrap().1;
        assert_eq!(get("pswe_n_events"), 2.0);
        assert!((get("pswe_rate_per_min") - 1.0).abs() < 1e-9);
    }
}
