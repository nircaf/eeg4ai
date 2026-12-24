//! Static SVG figures written next to the tables (no plotting dependency). Every figure follows the
//! viewer's light / dark theme via `prefers-color-scheme`, and opens in any browser, Inkscape or a
//! notebook (`IPython.display.SVG`).
//!
//! * `figures/<project>/<stage>/<pid>_hep.svg`        HEP butterfly (scalp channels) + channel mean,
//!   CFAR-cleaned vs uncleaned mean when both exist
//! * `figures/<project>/<stage>/<pid>_hypnogram.svg`  staging hypnogram, selected segment shaded
//! * `figures/<project>/<stage>/<pid>_bandpower.svg`  relative band power, channel x band heat map
//! * `figures/<project>/recordings/<name>_psd.svg`    mean power spectrum per channel (recordings mode)

use crate::recordings::combine_batches;
use anyhow::{bail, Result};
use arrow::array::{Array, BooleanArray, Float64Array, Int64Array};
use arrow::record_batch::RecordBatch;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const STYLE: &str = r#"<style>
svg{--bg:#ffffff;--text:#191919;--text2:#666666;--grid:#e6e6e6;--s1:#257de0;--s2:#f47230;--faint:#b5cbe6;--shade:#f2f2f2;font-family:-apple-system,"Segoe UI",Helvetica,Arial,sans-serif}
@media (prefers-color-scheme:dark){svg{--bg:#0d1117;--text:#efefef;--text2:#9c9c9c;--grid:#262b33;--s1:#338ced;--s2:#e76624;--faint:#2a4566;--shade:#161b22}}
.bg{fill:var(--bg)}.t{fill:var(--text);font-size:13px}.title{fill:var(--text);font-size:15px;font-weight:700}
.l{fill:var(--text2);font-size:11px}.g{stroke:var(--grid);stroke-width:1}.ax{stroke:var(--text2);stroke-width:1}
.s1{fill:none;stroke:var(--s1);stroke-width:2.2;stroke-linejoin:round}.s2{fill:none;stroke:var(--s2);stroke-width:2.2;stroke-linejoin:round}
.f{fill:none;stroke:var(--faint);stroke-width:1}.shade{fill:var(--shade)}.r0{stroke:var(--text2);stroke-dasharray:3 3}
</style>"#;

struct Svg {
    w: f64,
    h: f64,
    s: String,
}

impl Svg {
    fn new(w: f64, h: f64, title: &str) -> Svg {
        let mut s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">{STYLE}<rect class="bg" width="{w}" height="{h}"/>"#);
        let _ = write!(s, r#"<text class="title" x="16" y="24">{}</text>"#, esc(title));
        Svg { w, h, s }
    }
    fn text(&mut self, x: f64, y: f64, cls: &str, anchor: &str, t: &str) {
        let _ = write!(self.s, r#"<text class="{cls}" x="{x:.1}" y="{y:.1}" text-anchor="{anchor}">{}</text>"#, esc(t));
    }
    fn save(mut self, p: &Path) -> Result<()> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let _ = (self.w, self.h);
        self.s.push_str("</svg>\n");
        std::fs::write(p, self.s)?;
        Ok(())
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// ~5-8 round tick values covering [lo, hi].
fn ticks(lo: f64, hi: f64) -> Vec<f64> {
    if !(hi > lo) {
        return vec![lo];
    }
    let raw = (hi - lo) / 7.0;
    let p = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * p).find(|s| *s >= raw).unwrap_or(10.0 * p);
    let (k0, k1) = ((lo / step - 1e-9).ceil() as i64, (hi / step + 1e-9).floor() as i64);
    (k0..=k1).map(|k| k as f64 * step).collect()
}

fn fmt_tick(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

/// A line chart frame: maps data to pixels and draws grid, ticks and labels.
struct Frame {
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    l: f64,
    r: f64,
    t: f64,
    b: f64,
}

impl Frame {
    fn px(&self, x: f64) -> f64 {
        self.l + (x - self.x0) / (self.x1 - self.x0) * (self.r - self.l)
    }
    fn py(&self, y: f64) -> f64 {
        self.b - (y - self.y0) / (self.y1 - self.y0) * (self.b - self.t)
    }
    fn axes(&self, svg: &mut Svg, xlabel: &str, ylabel: &str, yticks: Option<Vec<(f64, String)>>) {
        let yt = yticks.unwrap_or_else(|| ticks(self.y0, self.y1).into_iter().map(|v| (v, fmt_tick(v))).collect());
        for (v, lab) in yt {
            let y = self.py(v);
            let _ = write!(svg.s, r#"<line class="g" x1="{:.1}" x2="{:.1}" y1="{y:.1}" y2="{y:.1}"/>"#, self.l, self.r);
            svg.text(self.l - 6.0, y + 4.0, "l", "end", &lab);
        }
        for v in ticks(self.x0, self.x1) {
            let x = self.px(v);
            let _ = write!(svg.s, r#"<line class="ax" x1="{x:.1}" x2="{x:.1}" y1="{:.1}" y2="{:.1}"/>"#, self.b, self.b + 4.0);
            svg.text(x, self.b + 17.0, "l", "middle", &fmt_tick(v));
        }
        let _ = write!(svg.s, r#"<line class="ax" x1="{:.1}" x2="{:.1}" y1="{:.1}" y2="{:.1}"/>"#, self.l, self.r, self.b, self.b);
        svg.text((self.l + self.r) / 2.0, self.b + 34.0, "l", "middle", xlabel);
        let cy = (self.t + self.b) / 2.0;
        let _ = write!(svg.s, r#"<text class="l" transform="translate({:.1},{cy:.1}) rotate(-90)" text-anchor="middle">{}</text>"#, self.l - 44.0, esc(ylabel));
    }
    fn path(&self, xs: &[f64], ys: &[f64]) -> String {
        let mut d = String::new();
        let mut pen = false;
        for (x, y) in xs.iter().zip(ys) {
            if !y.is_finite() {
                pen = false;
                continue;
            }
            let _ = write!(d, "{}{:.1},{:.1}", if pen { "L" } else { "M" }, self.px(*x), self.py(*y));
            pen = true;
        }
        d
    }
    fn line(&self, svg: &mut Svg, xs: &[f64], ys: &[f64], cls: &str) {
        let _ = write!(svg.s, r#"<path class="{cls}" d="{}"/>"#, self.path(xs, ys));
    }
    fn vspan(&self, svg: &mut Svg, a: f64, b: f64) {
        let (xa, xb) = (self.px(a.max(self.x0)), self.px(b.min(self.x1)));
        let _ = write!(svg.s, r#"<rect class="shade" x="{xa:.1}" y="{:.1}" width="{:.1}" height="{:.1}"/>"#, self.t, (xb - xa).max(0.0), self.b - self.t);
    }
}

fn legend(svg: &mut Svg, x: f64, y: f64, items: &[(&str, &str)]) {
    let mut cx = x;
    for (cls, lab) in items {
        let _ = write!(svg.s, r#"<line class="{cls}" x1="{cx:.1}" x2="{:.1}" y1="{y:.1}" y2="{y:.1}"/>"#, cx + 18.0);
        svg.text(cx + 23.0, y + 4.0, "l", "start", lab);
        cx += 32.0 + 6.5 * lab.len() as f64;
    }
}

// ------------------------------------------------------------------------------------------------
// table access

fn read(p: &Path) -> Result<RecordBatch> {
    combine_batches(&[p.to_path_buf()], None)
}
fn col_str(b: &RecordBatch, n: &str) -> Result<Vec<String>> {
    let a = b.column_by_name(n).ok_or_else(|| anyhow::anyhow!("no column {n}"))?;
    Ok((0..a.len()).map(|i| arrow::util::display::array_value_to_string(a, i).unwrap_or_default()).collect())
}
fn col_f64(b: &RecordBatch, n: &str) -> Result<Vec<f64>> {
    let a = b.column_by_name(n).ok_or_else(|| anyhow::anyhow!("no column {n}"))?;
    if let Some(f) = a.as_any().downcast_ref::<Float64Array>() {
        return Ok((0..f.len()).map(|i| if f.is_null(i) { f64::NAN } else { f.value(i) }).collect());
    }
    if let Some(f) = a.as_any().downcast_ref::<Int64Array>() {
        return Ok((0..f.len()).map(|i| f.value(i) as f64).collect());
    }
    bail!("column {n} is not numeric")
}
fn col_bool(b: &RecordBatch, n: &str) -> Result<Vec<bool>> {
    let a = b.column_by_name(n).ok_or_else(|| anyhow::anyhow!("no column {n}"))?;
    let f = a.as_any().downcast_ref::<BooleanArray>().ok_or_else(|| anyhow::anyhow!("{n} not bool"))?;
    Ok((0..f.len()).map(|i| f.value(i)).collect())
}

/// Per-kind traces of a HEP parquet: channel -> (times_s, values µV).
fn hep_kind(b: &RecordBatch, kind: &str) -> Result<Vec<(String, Vec<f64>, Vec<f64>)>> {
    let (k, ch, t, v) = (col_str(b, "kind")?, col_str(b, "channel")?, col_f64(b, "time_s")?, col_f64(b, "amplitude_v")?);
    let mut out: Vec<(String, Vec<f64>, Vec<f64>)> = vec![];
    for i in 0..k.len() {
        if k[i] != kind {
            continue;
        }
        match out.iter_mut().find(|x| x.0 == ch[i]) {
            Some(e) => {
                e.1.push(t[i]);
                e.2.push(v[i] * 1e6);
            }
            None => out.push((ch[i].clone(), vec![t[i]], vec![v[i] * 1e6])),
        }
    }
    Ok(out)
}

fn mean_rows(rows: &[&Vec<f64>]) -> Vec<f64> {
    let n = rows.iter().map(|r| r.len()).min().unwrap_or(0);
    (0..n)
        .map(|i| {
            let v: Vec<f64> = rows.iter().map(|r| r[i]).filter(|x| x.is_finite()).collect();
            if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------

pub fn hep_figure(hep_parquet: &Path, out: &Path, pid: &str) -> Result<()> {
    let b = read(hep_parquet)?;
    let clean = hep_kind(&b, "hep")?;
    let raw = hep_kind(&b, "hep_raw")?;
    let scalp = |v: &Vec<(String, Vec<f64>, Vec<f64>)>| -> Vec<(String, Vec<f64>, Vec<f64>)> {
        v.iter().filter(|x| crate::features::hep_features::region(&x.0).is_some()).cloned().collect()
    };
    let (clean, raw) = (scalp(&clean), scalp(&raw));
    if clean.is_empty() {
        bail!("no scalp HEP channels");
    }
    let t: Vec<f64> = clean[0].1.iter().map(|x| x * 1000.0).collect();
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for (_, _, v) in clean.iter().chain(raw.iter()) {
        for x in v.iter().filter(|x| x.is_finite()) {
            lo = lo.min(*x);
            hi = hi.max(*x);
        }
    }
    let pad = (hi - lo) * 0.08;
    let title = if raw.is_empty() { format!("Heartbeat-evoked potential · {pid}") } else { format!("Heartbeat-evoked potential · {pid} · CFAR-cleaned") };
    let mut svg = Svg::new(760.0, 400.0, &title);
    let f = Frame { x0: t[0], x1: *t.last().unwrap(), y0: lo - pad, y1: hi + pad, l: 64.0, r: 740.0, t: 56.0, b: 340.0 };
    f.vspan(&mut svg, -50.0, 50.0);
    f.axes(&mut svg, "Time from R-peak (ms)", "Amplitude (µV)", None);
    for (_, _, v) in &clean {
        f.line(&mut svg, &t, v, "f");
    }
    let _ = write!(svg.s, r#"<line class="r0" x1="{x:.1}" x2="{x:.1}" y1="{:.1}" y2="{:.1}"/>"#, f.t, f.b, x = f.px(0.0));
    if !raw.is_empty() {
        f.line(&mut svg, &t, &mean_rows(&raw.iter().map(|x| &x.2).collect::<Vec<_>>()), "s2");
    }
    f.line(&mut svg, &t, &mean_rows(&clean.iter().map(|x| &x.2).collect::<Vec<_>>()), "s1");
    let n = clean.len().to_string();
    let mut items = vec![("f", "channels"), ("s1", if raw.is_empty() { "channel mean" } else { "mean, CFAR-cleaned" })];
    if !raw.is_empty() {
        items.push(("s2", "mean, uncleaned"));
    }
    legend(&mut svg, 64.0, 44.0, &items);
    svg.text(740.0, 392.0, "l", "end", &format!("{n} scalp channels · shaded: QRS ±50 ms"));
    svg.save(out)
}

pub fn hypnogram_figure(hyp_parquet: &Path, out: &Path, pid: &str) -> Result<()> {
    let b = read(hyp_parquet)?;
    let chosen = col_bool(&b, "chosen")?;
    let st = col_str(&b, "stage_smoothed")?;
    let on = col_f64(&b, "onset_s")?;
    let sel = col_bool(&b, "in_selected_segment")?;
    let el = col_str(&b, "electrode")?;
    let idx: Vec<usize> = (0..chosen.len()).filter(|&i| chosen[i]).collect();
    if idx.is_empty() {
        bail!("no chosen electrode rows");
    }
    let order = ["N3", "N2", "N1", "R", "W"];
    let tm: Vec<f64> = idx.iter().map(|&i| on[i] / 60.0).collect();
    let lv: Vec<f64> = idx.iter().map(|&i| order.iter().position(|s| *s == st[i]).map_or(f64::NAN, |p| p as f64)).collect();
    let mut svg = Svg::new(760.0, 300.0, &format!("Hypnogram · {pid} · staged on {}", el[idx[0]]));
    let x1 = tm.last().unwrap() + 0.5;
    let f = Frame { x0: 0.0, x1, y0: -0.5, y1: 4.5, l: 64.0, r: 740.0, t: 50.0, b: 240.0 };
    let s: Vec<f64> = idx.iter().zip(&tm).filter(|(i, _)| sel[**i]).map(|(_, t)| *t).collect();
    if let (Some(a), Some(z)) = (s.first(), s.last()) {
        f.vspan(&mut svg, *a, z + 0.5);
        svg.text(f.px((a + z) / 2.0), f.t - 4.0, "l", "middle", "selected segment");
    }
    f.axes(&mut svg, "Time (min)", "Stage", Some(order.iter().enumerate().map(|(i, s)| (i as f64, s.to_string())).collect()));
    // step path
    let mut xs = vec![];
    let mut ys = vec![];
    for k in 0..tm.len() {
        xs.push(tm[k]);
        ys.push(lv[k]);
        xs.push(if k + 1 < tm.len() { tm[k + 1] } else { x1 });
        ys.push(lv[k]);
    }
    f.line(&mut svg, &xs, &ys, "s1");
    svg.save(out)
}

pub fn bandpower_figure(summary_parquet: &Path, out: &Path, pid: &str) -> Result<()> {
    let b = read(summary_parquet)?;
    let ch = col_str(&b, "channel")?;
    let bands = ["delta", "theta", "alpha", "sigma", "beta", "gamma"];
    let vals: Vec<Vec<f64>> = bands.iter().map(|k| col_f64(&b, &format!("mean_rel_{k}"))).collect::<Result<_>>()?;
    let cw = 74.0;
    let rh = 20.0;
    let (l, t) = (70.0, 66.0);
    let w = l + cw * bands.len() as f64 + 30.0;
    let h = t + rh * ch.len() as f64 + 46.0;
    let mut svg = Svg::new(w.max(560.0), h, &format!("Relative band power · {pid}"));
    svg.text(16.0, 44.0, "l", "start", "share of 0.5–40 Hz power, mean over epochs");
    let vmax = vals.iter().flatten().cloned().filter(|x| x.is_finite()).fold(0.0, f64::max).max(1e-12);
    // sequential blue, light -> dark (light-mode steps; dark mode keeps the same ramp)
    let ramp = ["#eaf3fe", "#cce3fd", "#a7cdf8", "#84b9f3", "#5ca2f0", "#338ced", "#257de0", "#1b64be", "#154f96"];
    for (j, bn) in bands.iter().enumerate() {
        svg.text(l + cw * (j as f64 + 0.5), t - 6.0, "l", "middle", bn);
    }
    for (i, c) in ch.iter().enumerate() {
        let y = t + rh * i as f64;
        svg.text(l - 8.0, y + rh * 0.68, "l", "end", c);
        for (j, v) in vals.iter().enumerate() {
            let x = v[i];
            let k = if x.is_finite() { ((x / vmax) * (ramp.len() - 1) as f64).round() as usize } else { 0 };
            let fill = ramp[k.min(ramp.len() - 1)];
            let _ = write!(svg.s, r#"<rect x="{:.1}" y="{y:.1}" width="{:.1}" height="{:.1}" fill="{fill}" rx="2"><title>{c} {bn}: {x:.3}</title></rect>"#, l + cw * j as f64 + 1.0, cw - 2.0, rh - 2.0, bn = bands[j]);
            let ink = if k >= 5 { "#ffffff" } else { "#191919" };
            let _ = write!(svg.s, r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" style="font-size:10.5px;fill:{ink}">{}</text>"#, l + cw * (j as f64 + 0.5), y + rh * 0.66, if x.is_finite() { format!("{:.0}%", x * 100.0) } else { "–".into() });
        }
    }
    svg.save(out)
}

pub fn psd_figure(psd_parquet: &Path, out: &Path, name: &str) -> Result<()> {
    let b = read(psd_parquet)?;
    let ch = col_str(&b, "channel")?;
    let fr = col_f64(&b, "freq_hz")?;
    let p = col_f64(&b, "psd")?;
    // mean over windows per channel and frequency
    let mut acc: Vec<(String, Vec<(f64, f64, usize)>)> = vec![];
    for i in 0..ch.len() {
        if !(fr[i] >= 0.5 && fr[i] <= 45.0) || !(p[i] > 0.0) {
            continue;
        }
        let e = match acc.iter_mut().position(|x| x.0 == ch[i]) {
            Some(k) => &mut acc[k].1,
            None => {
                acc.push((ch[i].clone(), vec![]));
                &mut acc.last_mut().unwrap().1
            }
        };
        match e.iter_mut().find(|x| x.0 == fr[i]) {
            Some(x) => {
                x.1 += p[i];
                x.2 += 1;
            }
            None => e.push((fr[i], p[i], 1)),
        }
    }
    if acc.is_empty() {
        bail!("empty PSD");
    }
    let series: Vec<(Vec<f64>, Vec<f64>)> = acc
        .iter()
        .map(|(_, v)| {
            let mut v = v.clone();
            v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            (v.iter().map(|x| x.0).collect(), v.iter().map(|x| (x.1 / x.2 as f64).log10()).collect())
        })
        .collect();
    let lo = series.iter().flat_map(|s| s.1.iter()).cloned().fold(f64::INFINITY, f64::min);
    let hi = series.iter().flat_map(|s| s.1.iter()).cloned().fold(f64::NEG_INFINITY, f64::max);
    let mut svg = Svg::new(760.0, 380.0, &format!("Power spectrum · {name}"));
    let fmax = series.iter().flat_map(|s| s.0.iter()).cloned().fold(0.0, f64::max);
    let f = Frame { x0: 0.0, x1: fmax.max(1.0), y0: lo.floor(), y1: hi.ceil(), l: 64.0, r: 740.0, t: 56.0, b: 320.0 };
    let yt: Vec<(f64, String)> = ticks(f.y0, f.y1).into_iter().filter(|v| v.fract() == 0.0).map(|v| (v, format!("1e{}", v as i64))).collect();
    f.axes(&mut svg, "Frequency (Hz)", "PSD (V²/Hz, log scale)", Some(yt));
    for (x, y) in &series {
        f.line(&mut svg, x, y, "f");
    }
    let n = series.iter().map(|s| s.0.len()).min().unwrap();
    let mean: Vec<f64> = (0..n).map(|i| series.iter().map(|s| s.1[i]).sum::<f64>() / series.len() as f64).collect();
    f.line(&mut svg, &series[0].0[..n], &mean, "s1");
    legend(&mut svg, 64.0, 44.0, &[("f", "channels"), ("s1", "channel mean")]);
    svg.save(out)
}

/// All figures of one patient of a stage run; returns the files written (missing inputs skipped).
pub fn patient_figures(out_dir: &Path, project: &str, stage: &str, pid: &str) -> Vec<PathBuf> {
    let fd = out_dir.join("figures").join(project).join(stage);
    let mut done = vec![];
    let jobs: [(PathBuf, PathBuf, fn(&Path, &Path, &str) -> Result<()>); 3] = [
        (out_dir.join(format!("hep/{project}/{stage}/{pid}.parquet")), fd.join(format!("{pid}_hep.svg")), hep_figure),
        (out_dir.join(format!("features/hypnogram/{project}/{stage}/{pid}_hypnogram.parquet")), fd.join(format!("{pid}_hypnogram.svg")), hypnogram_figure),
        (out_dir.join(format!("features/bandpower/{project}/{stage}/{pid}_bandpower_summary.parquet")), fd.join(format!("{pid}_bandpower.svg")), bandpower_figure),
    ];
    for (src, dst, f) in jobs {
        if src.exists() && f(&src, &dst, pid).is_ok() {
            done.push(dst);
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_are_round() {
        assert_eq!(ticks(-300.0, 400.0), vec![-300.0, -200.0, -100.0, 0.0, 100.0, 200.0, 300.0, 400.0]);
        assert_eq!(ticks(0.0, 1.0).iter().map(|v| fmt_tick(*v)).collect::<Vec<_>>(), ["0", "0.2", "0.4", "0.6", "0.8", "1"]);
        assert_eq!(fmt_tick(0.30000000000000004), "0.3");
    }
}
