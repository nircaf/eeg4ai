//! Outputs of `neeg4speed stats`: CSV / Parquet tables, `report.md` (Methods + Results text and
//! Table 1, ready to adapt for a manuscript), SVG figures and a self-contained `report.html`.

use super::frame::{fmt_num, write_csv};
use super::{fmt_p, sig, Analysis, FeatureResult};
use anyhow::Result;
use std::fmt::Write as _;
use std::path::PathBuf;

/// Categorical series colours (validated reference palette, light surface), fixed order.
pub const SERIES: [&str; 8] = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"];
const INK: &str = "#1f1f1f";
const INK2: &str = "#6b6b6b";
const GRID: &str = "#e6e6e6";
const MUTED: &str = "#b8b8b8";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn write_all(a: &Analysis) -> Result<Vec<PathBuf>> {
    let d = &a.out_dir;
    let mut w = super::write_feature_table(a, d)?;

    // Table 1
    let mut h1: Vec<String> = vec!["variable".into(), "level".into()];
    h1.extend(a.levels.iter().map(|l| format!("{l} (n = {})", a.n_subjects[a.levels.iter().position(|x| x == l).unwrap()])));
    h1.push("test".into());
    h1.push("p".into());
    let rows: Vec<Vec<String>> = a
        .table1
        .iter()
        .map(|r| {
            let mut v = vec![r.variable.clone(), r.level.clone()];
            v.extend(r.cells.clone());
            v.push(r.test.clone());
            v.push(fmt_num(r.p));
            v
        })
        .collect();
    let p = d.join("table1.csv");
    write_csv(&p, &h1, &rows)?;
    w.push(p);

    if !a.posthoc.is_empty() {
        let p = d.join("posthoc.csv");
        let h: Vec<String> = ["feature", "group_a", "group_b", "test", "statistic", "p", "p_holm", "hedges_g_a_minus_b", "rank_biserial_a_vs_b"].iter().map(|s| s.to_string()).collect();
        let rows: Vec<Vec<String>> = a
            .posthoc
            .iter()
            .map(|x| vec![x.feature.clone(), x.a.clone(), x.b.clone(), x.test.clone(), fmt_num(x.stat), fmt_num(x.p), fmt_num(x.p_holm), fmt_num(x.g), fmt_num(x.rank_biserial)])
            .collect();
        write_csv(&p, &h, &rows)?;
        w.push(p);
    }
    if !a.correlations.is_empty() {
        let p = d.join("correlations.csv");
        let h: Vec<String> = ["feature", "clinical_variable", "n", "spearman_rho", "p", "q_fdr"].iter().map(|s| s.to_string()).collect();
        let rows: Vec<Vec<String>> = a.correlations.iter().map(|c| vec![c.feature.clone(), c.variable.clone(), c.n.to_string(), fmt_num(c.rho), fmt_num(c.p), fmt_num(c.q)]).collect();
        write_csv(&p, &h, &rows)?;
        w.push(p);
    }
    {
        let p = d.join("matching.csv");
        let h: Vec<String> = vec!["id".into(), "issue".into()];
        let mut rows: Vec<Vec<String>> = a.unmatched_features.iter().map(|i| vec![i.clone(), "in feature table, not in clinical table".into()]).collect();
        rows.extend(a.unmatched_clinical.iter().map(|i| vec![i.clone(), "in clinical table, no successful recording in this stage".into()]));
        rows.extend(a.skipped.iter().map(|(f, why)| vec![f.clone(), format!("feature skipped: {why}")]));
        write_csv(&p, &h, &rows)?;
        w.push(p);
    }

    // figures
    let fd = d.join("figures");
    std::fs::create_dir_all(&fd)?;
    let mut figs: Vec<(String, String, String)> = vec![]; // (file, title, svg)
    figs.push(("volcano.svg".into(), "Effect size against significance for every feature".into(), volcano(a)));
    if a.levels.len() == 2 {
        figs.push(("forest.svg".into(), "Effect sizes with 95 % confidence intervals (top features)".into(), forest(a)));
    }
    figs.push(("top_features.svg".into(), "Distributions of the strongest group differences".into(), boxplots(a)));
    if !a.correlations.is_empty() {
        figs.push(("correlations.svg".into(), "Strongest correlations with clinical variables".into(), corr_bars(a)));
    }
    for (f, _, svg) in &figs {
        let p = fd.join(f);
        std::fs::write(&p, svg)?;
        w.push(p);
    }

    let md = markdown(a);
    let p = d.join("report.md");
    std::fs::write(&p, &md)?;
    w.push(p);
    let p = d.join("report.html");
    std::fs::write(&p, html(a, &figs))?;
    w.push(p);

    let summary = serde_json::json!({
        "tool": "neeg4speed stats",
        "version": env!("CARGO_PKG_VERSION"),
        "stage": a.stage,
        "group_column": a.opts.group,
        "levels": a.levels,
        "n_per_group": a.n_subjects,
        "paired": a.paired,
        "covariates": a.covariates,
        "alpha": a.opts.alpha,
        "n_features_tested": a.results.len(),
        "n_features_skipped": a.skipped.len(),
        "n_significant_fdr": a.results.iter().filter(|r| r.q < a.opts.alpha).count(),
        "top": a.results.iter().take(20).map(|r| serde_json::json!({
            "feature": r.feature, "test": r.test, "statistic": r.stat, "p": r.p, "q_fdr": r.q,
            "effect_size": r.effect_name, "effect": r.effect, "ci": [r.effect_lo, r.effect_hi],
            "means": r.desc.iter().map(|d| d.mean).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "files": w.iter().map(|p| p.strip_prefix(d).unwrap_or(p).display().to_string()).collect::<Vec<_>>(),
    });
    let p = d.join("stats.json");
    std::fs::write(&p, serde_json::to_string_pretty(&summary)?)?;
    w.push(p);
    Ok(w)
}

fn group_desc(r: &FeatureResult, g: usize, parametric: bool) -> String {
    let d = &r.desc.get(g).cloned().unwrap_or_else(|| super::describe(&r.values[g]));
    if parametric {
        format!("{} ± {}", sig(d.mean), sig(d.sd))
    } else {
        format!("{} [{}, {}]", sig(d.median), sig(d.q1), sig(d.q3))
    }
}

fn stat_text(r: &FeatureResult) -> String {
    match r.test.as_str() {
        "Welch t" | "paired t" => format!("t({}) = {}", sig(r.df1), sig(r.stat)),
        "Mann-Whitney U" => format!("U = {}", sig(r.stat)),
        "Wilcoxon signed-rank" => format!("W = {}", sig(r.stat)),
        "Welch ANOVA" => format!("F({}, {}) = {}", sig(r.df1), sig(r.df2), sig(r.stat)),
        "Kruskal-Wallis H" => format!("H({}) = {}", sig(r.df1), sig(r.stat)),
        _ => sig(r.stat),
    }
}

fn effect_text(r: &FeatureResult) -> String {
    if r.effect_lo.is_finite() {
        format!("{} = {} [95 % CI {}, {}]", r.effect_name, sig(r.effect), sig(r.effect_lo), sig(r.effect_hi))
    } else {
        format!("{} = {}", r.effect_name, sig(r.effect))
    }
}

fn design_text(a: &Analysis) -> String {
    let lv = a.levels.iter().zip(&a.n_subjects).map(|(l, n)| format!("{l} (n = {n})")).collect::<Vec<_>>().join(", ");
    if a.paired {
        format!("a paired design ({} vs {}, matched by '{}'; {lv})", a.levels[1], a.levels[0], a.opts.pair_by.clone().unwrap_or_default())
    } else {
        format!("{} groups defined by '{}': {lv}", a.levels.len(), a.opts.group)
    }
}

pub fn methods_text(a: &Analysis) -> String {
    let mut s = String::new();
    let k = a.levels.len();
    let _ = write!(
        s,
        "Statistical analysis was performed with nEEG4speed {} (`neeg4speed stats`). Subject-level EEG features were joined with the clinical table by subject identifier, giving {}. ",
        env!("CARGO_PKG_VERSION"),
        design_text(a)
    );
    let choice = match a.opts.test {
        super::TestChoice::Auto => "The test for each feature was chosen from the distribution of the data: the parametric test when every group (for paired data, the within-subject differences) was consistent with normality (Shapiro-Wilk p > 0.05), and the rank-based test otherwise. ",
        super::TestChoice::Parametric => "Parametric tests were used for every feature. ",
        super::TestChoice::Nonparametric => "Rank-based tests were used for every feature. ",
    };
    if a.paired {
        let _ = write!(s, "{choice}Within-subject changes were tested with the paired t-test or the Wilcoxon signed-rank test, with Cohen's dz (95 % CI) or the matched-pairs rank-biserial correlation as effect size. ");
    } else if k == 2 {
        let _ = write!(s, "{choice}Two-group comparisons used Welch's unequal-variance t-test or the Mann-Whitney U test, with Hedges' g (bias-corrected standardized mean difference, 95 % CI) or the rank-biserial correlation (95 % CI, Fisher z) as effect size; differences are expressed as {} minus {}. Homogeneity of variance was assessed with the Brown-Forsythe test. ", a.levels[1], a.levels[0]);
    } else {
        let _ = write!(s, "{choice}Comparisons across the {k} groups used Welch's heteroscedastic one-way ANOVA or the Kruskal-Wallis H test, with omega squared or epsilon squared as effect size. Features were followed up with pairwise Welch t-tests or Mann-Whitney U tests, Holm-corrected within each feature. ");
    }
    if !a.covariates.is_empty() {
        let _ = write!(s, "To adjust for {}, each feature was also modelled by ordinary least squares as feature ~ group + {} (categorical covariates dummy-coded); the group effect was tested with an F test against the covariates-only model and summarised by partial eta squared{}. ", a.opts.covariates.join(", "), a.opts.covariates.join(" + "), if k == 2 { " and the adjusted group difference (95 % CI)" } else { "" });
    }
    if !a.correlations.is_empty() {
        let vars: Vec<String> = {
            let mut v: Vec<String> = a.correlations.iter().map(|c| c.variable.clone()).collect();
            v.dedup();
            v
        };
        let _ = write!(s, "Associations between features and {} were estimated with Spearman's rank correlation across all subjects. ", vars.join(", "));
    }
    let _ = write!(
        s,
        "{} features were tested; p-values were corrected for multiple comparisons with the Benjamini-Hochberg false discovery rate across all features (q < {}), and additionally within each feature family (q_family) and with Holm's method (family-wise error) for reference. Clinical characteristics were compared with Welch's t-test or ANOVA (mean ± SD) when normally distributed, the Mann-Whitney U or Kruskal-Wallis test (median [IQR]) otherwise, and the chi-square or Fisher's exact test for categorical variables. Every test reproduces the corresponding scipy.stats / statsmodels implementation.",
        a.results.len(),
        a.opts.alpha
    );
    if a.results.iter().any(|r| r.family == "pswe") {
        s.push_str(" Paroxysmal slow wave events (PSWE) were detected per channel as runs of 2-s windows (1-s step) whose median power frequency (1-40 Hz Welch spectrum) was below 6 Hz, lasting at least 5 s; global events required at least 25 % of channels (minimum 2) in an event simultaneously (Milikovsky et al., 2019; nEEG4speed defaults, adjustable with the --pswe-* options).");
    }
    s
}

pub fn results_text(a: &Analysis) -> String {
    let mut s = String::new();
    let sig_n = a.results.iter().filter(|r| r.q < a.opts.alpha).count();
    let nom = a.results.iter().filter(|r| r.p < 0.05).count();
    let _ = write!(s, "Of {} features, {sig_n} differed between groups after FDR correction (q < {}); {nom} were nominally significant (p < 0.05). ", a.results.len(), a.opts.alpha);
    let top: Vec<&FeatureResult> = a.results.iter().filter(|r| r.q < a.opts.alpha).take(5).collect();
    let show: Vec<&FeatureResult> = if top.is_empty() { a.results.iter().take(3).collect() } else { top };
    if !show.is_empty() {
        s.push_str(if sig_n > 0 { "The strongest effects were: " } else { "The smallest p-values (not significant after correction) were: " });
        let parts: Vec<String> = show
            .iter()
            .map(|r| {
                let groups = (0..a.levels.len()).map(|g| format!("{} {}", a.levels[g], group_desc(r, g, r.parametric))).collect::<Vec<_>>().join(" vs ");
                format!("{} ({groups}; {}, p {}, q {}; {})", r.feature, stat_text(r), fmt_pp(r.p), fmt_pp(r.q), effect_text(r))
            })
            .collect();
        s.push_str(&parts.join("; "));
        s.push_str(". ");
    }
    if !a.covariates.is_empty() {
        let n = a.results.iter().filter(|r| r.ancova.as_ref().map(|x| x.q < a.opts.alpha).unwrap_or(false)).count();
        let _ = write!(s, "After adjustment for {}, {n} features retained a significant group effect (q < {}). ", a.opts.covariates.join(", "), a.opts.alpha);
    }
    if !a.correlations.is_empty() {
        let n = a.correlations.iter().filter(|c| c.q < a.opts.alpha).count();
        let _ = write!(s, "{n} of {} feature-clinical correlations were significant after FDR correction", a.correlations.len());
        if let Some(c) = a.correlations.iter().min_by(|x, y| x.p.total_cmp(&y.p)) {
            let _ = write!(s, "; the strongest was {} with {} (rho = {}, n = {}, p {}, q {})", c.feature, c.variable, sig(c.rho), c.n, fmt_pp(c.p), fmt_pp(c.q));
        }
        s.push_str(". ");
    }
    s
}

fn fmt_pp(p: f64) -> String {
    let f = fmt_p(p);
    if f.starts_with('<') { f } else { format!("= {f}") }
}

fn markdown(a: &Analysis) -> String {
    let mut s = String::new();
    let title = if a.stage.is_empty() { String::new() } else { format!(" ({})", a.stage) };
    let _ = writeln!(s, "# Group comparison{title}\n");
    let _ = writeln!(s, "Generated by `neeg4speed stats`. Text below is a draft for a manuscript: check it against your design before use.\n");
    let _ = writeln!(s, "## Methods (statistical analysis)\n\n{}\n", methods_text(a));
    let _ = writeln!(s, "## Results\n\n{}\n", results_text(a));
    let _ = writeln!(s, "## Table 1. Clinical characteristics\n");
    let mut head = "| Variable | | ".to_string();
    for (l, n) in a.levels.iter().zip(&a.n_subjects) {
        let _ = write!(head, "{l} (n = {n}) | ");
    }
    head.push_str("Test | p |");
    let _ = writeln!(s, "{head}");
    let _ = writeln!(s, "|{}", "---|".repeat(a.levels.len() + 4));
    for r in &a.table1 {
        let _ = writeln!(s, "| {} | {} | {} | {} | {} |", r.variable, r.level, r.cells.join(" | "), r.test, if r.p.is_finite() { fmt_p(r.p) } else { String::new() });
    }
    let _ = writeln!(s, "\n## Table 2. Features ranked by p (top {})\n", a.opts.top.max(10).min(a.results.len()));
    let mut head = "| Feature | ".to_string();
    for l in &a.levels {
        let _ = write!(head, "{l} | ");
    }
    head.push_str("Test | Statistic | p | q (FDR) | Effect size |");
    let _ = writeln!(s, "{head}");
    let _ = writeln!(s, "|{}", "---|".repeat(a.levels.len() + 6));
    for r in a.results.iter().take(a.opts.top.max(10)) {
        let g: Vec<String> = (0..a.levels.len()).map(|g| group_desc(r, g, r.parametric)).collect();
        let _ = writeln!(s, "| {} | {} | {} | {} | {} | {} | {} |", r.feature, g.join(" | "), r.test, stat_text(r), fmt_p(r.p), fmt_p(r.q), effect_text(r));
    }
    let _ = writeln!(s, "\nValues are mean ± SD for features tested parametrically and median [IQR] otherwise. Full results: `feature_stats.csv`.");
    s
}

// ------------------------------------------------------------------------------------- figures

fn svg_open(w: f64, h: f64) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\" font-family=\"Inter, Helvetica, Arial, sans-serif\" font-size=\"12\"><rect width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>")
}

fn nice_ticks(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    if !(hi > lo) {
        return vec![lo];
    }
    let raw = (hi - lo) / n as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag);
    let mut t = (lo / step).ceil() * step;
    let mut v = vec![];
    while t <= hi + step * 1e-9 {
        v.push(if t.abs() < step * 1e-9 { 0.0 } else { t });
        t += step;
    }
    v
}

fn tick(v: f64) -> String {
    let t = sig(v);
    if t.contains('.') && !t.contains('e') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t }
}

fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

fn volcano(a: &Analysis) -> String {
    let (w, h) = (720.0, 440.0);
    let (l, r, t, b) = (64.0, 24.0, 24.0, 52.0);
    let pts: Vec<(f64, f64, bool, &str)> = a
        .results
        .iter()
        .filter(|x| x.effect.is_finite() && x.p.is_finite())
        .map(|x| (x.effect, -(x.p.max(1e-300)).log10(), x.q < a.opts.alpha, x.feature.as_str()))
        .collect();
    let mut s = svg_open(w, h);
    if pts.is_empty() {
        s.push_str("</svg>");
        return s;
    }
    let xmax = pts.iter().map(|p| p.0.abs()).fold(0.0, f64::max).max(0.1) * 1.08;
    let ymax = pts.iter().map(|p| p.1).fold(0.0, f64::max).max(2.0) * 1.08;
    let sx = |x: f64| l + (x + xmax) / (2.0 * xmax) * (w - l - r);
    let sy = |y: f64| h - b - y / ymax * (h - t - b);
    for v in nice_ticks(-xmax, xmax, 6) {
        let _ = write!(s, "<line x1=\"{0:.1}\" x2=\"{0:.1}\" y1=\"{t}\" y2=\"{1:.1}\" stroke=\"{GRID}\"/><text x=\"{0:.1}\" y=\"{2:.1}\" fill=\"{INK2}\" text-anchor=\"middle\">{3}</text>", sx(v), h - b, h - b + 16.0, tick(v));
    }
    for v in nice_ticks(0.0, ymax, 5) {
        let _ = write!(s, "<line x1=\"{l}\" x2=\"{0:.1}\" y1=\"{1:.1}\" y2=\"{1:.1}\" stroke=\"{GRID}\"/><text x=\"{2:.1}\" y=\"{3:.1}\" fill=\"{INK2}\" text-anchor=\"end\">{4}</text>", w - r, sy(v), l - 6.0, sy(v) + 4.0, tick(v));
    }
    // FDR threshold line: largest p with q < alpha
    if let Some(pt) = a.results.iter().filter(|x| x.q < a.opts.alpha).map(|x| x.p).fold(None, |m: Option<f64>, p| Some(m.map_or(p, |m| m.max(p)))) {
        let y = sy(-(pt.max(1e-300)).log10());
        let _ = write!(s, "<line x1=\"{l}\" x2=\"{0:.1}\" y1=\"{y:.1}\" y2=\"{y:.1}\" stroke=\"{INK2}\" stroke-dasharray=\"4 4\"/><text x=\"{1:.1}\" y=\"{2:.1}\" fill=\"{INK2}\" text-anchor=\"start\">FDR q = {3}</text>", w - r, l + 6.0, y - 5.0, a.opts.alpha);
    }
    for p in pts.iter().filter(|p| !p.2) {
        let _ = write!(s, "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"4\" fill=\"{MUTED}\" stroke=\"#fff\" stroke-width=\"1\"><title>{}</title></circle>", sx(p.0), sy(p.1), esc(p.3));
    }
    for p in pts.iter().filter(|p| p.2) {
        let _ = write!(s, "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"4.5\" fill=\"{}\" stroke=\"#fff\" stroke-width=\"1.5\"><title>{}</title></circle>", sx(p.0), sy(p.1), SERIES[0], esc(p.3));
    }
    // label the top 6: label toward the plot centre, nudged down to avoid overlaps
    let mut top: Vec<&(f64, f64, bool, &str)> = pts.iter().collect();
    top.sort_by(|x, y| y.1.total_cmp(&x.1));
    let mut placed: Vec<(f64, f64, f64)> = vec![]; // (x0, x1, y)
    for p in top.iter().take(6) {
        let px = sx(p.0);
        let label = short(p.3, 26);
        let lw = 6.2 * label.chars().count() as f64;
        let right = px + 7.0 + lw < w - r;
        let (x0, x1) = if right { (px + 7.0, px + 7.0 + lw) } else { (px - 7.0 - lw, px - 7.0) };
        let mut y = sy(p.1) + 4.0;
        while placed.iter().any(|&(a0, a1, ay)| x0 < a1 && a0 < x1 && (ay - y).abs() < 13.0) {
            y += 13.0;
        }
        placed.push((x0, x1, y));
        let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{INK}\" text-anchor=\"start\" font-size=\"11\">{}</text>", x0, y, esc(&label));
    }
    let en = a.results.first().map(|r| r.effect_name.clone()).unwrap_or_default();
    let dir = if a.levels.len() == 2 { format!(" ({} − {})", a.levels[1], a.levels[0]) } else { String::new() };
    let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{INK}\" text-anchor=\"middle\">{}{}</text>", (l + w - r) / 2.0, h - 12.0, esc(&en), esc(&dir));
    let _ = write!(s, "<text transform=\"translate(16,{:.1}) rotate(-90)\" fill=\"{INK}\" text-anchor=\"middle\">−log10 p</text>", (t + h - b) / 2.0);
    let _ = write!(s, "<circle cx=\"{0}\" cy=\"{1}\" r=\"4.5\" fill=\"{2}\"/><text x=\"{3}\" y=\"{4}\" fill=\"{INK}\">q &lt; {5}</text><circle cx=\"{6}\" cy=\"{1}\" r=\"4\" fill=\"{MUTED}\"/><text x=\"{7}\" y=\"{4}\" fill=\"{INK}\">not significant</text>", l + 12.0, t + 8.0, SERIES[0], l + 22.0, t + 12.0, a.opts.alpha, l + 102.0, l + 112.0);
    s.push_str("</svg>");
    s
}

fn forest(a: &Analysis) -> String {
    let rows: Vec<&FeatureResult> = a.results.iter().filter(|r| r.g.0.is_finite()).take(a.opts.top.max(10).min(25)).collect();
    let rh = 22.0;
    let (w, l, r, t, b) = (720.0, 250.0, 130.0, 30.0, 44.0);
    let h = t + b + rh * rows.len() as f64;
    let mut s = svg_open(w, h);
    if rows.is_empty() {
        s.push_str("</svg>");
        return s;
    }
    let lo = rows.iter().map(|r| r.g.1).fold(0.0, f64::min).min(-0.5);
    let hi = rows.iter().map(|r| r.g.2).fold(0.0, f64::max).max(0.5);
    let sx = |x: f64| l + (x - lo) / (hi - lo) * (w - l - r);
    for v in nice_ticks(lo, hi, 6) {
        let _ = write!(s, "<line x1=\"{0:.1}\" x2=\"{0:.1}\" y1=\"{t}\" y2=\"{1:.1}\" stroke=\"{2}\"/><text x=\"{0:.1}\" y=\"{3:.1}\" fill=\"{INK2}\" text-anchor=\"middle\">{4}</text>", sx(v), h - b, if v == 0.0 { INK2 } else { GRID }, h - b + 16.0, tick(v));
    }
    let _ = write!(s, "<text x=\"{l}\" y=\"18\" fill=\"{INK2}\">Feature</text><text x=\"{:.1}\" y=\"18\" fill=\"{INK2}\" text-anchor=\"end\">q (FDR)</text>", w - 8.0);
    for (i, row) in rows.iter().enumerate() {
        let y = t + rh * (i as f64 + 0.5);
        let col = if row.q < a.opts.alpha { SERIES[0] } else { MUTED };
        let _ = write!(
            s,
            "<text x=\"{0:.1}\" y=\"{1:.1}\" fill=\"{INK}\" text-anchor=\"end\">{2}</text><line x1=\"{3:.1}\" x2=\"{4:.1}\" y1=\"{5:.1}\" y2=\"{5:.1}\" stroke=\"{col}\" stroke-width=\"2\" stroke-linecap=\"round\"/><circle cx=\"{6:.1}\" cy=\"{5:.1}\" r=\"5\" fill=\"{col}\" stroke=\"#fff\" stroke-width=\"1.5\"><title>{7}: g = {8} [{9}, {10}]</title></circle><text x=\"{11:.1}\" y=\"{1:.1}\" fill=\"{INK}\" text-anchor=\"end\">{12}</text>",
            l - 10.0,
            y + 4.0,
            esc(&short(&row.feature, 36)),
            sx(row.g.1),
            sx(row.g.2),
            y,
            sx(row.g.0),
            esc(&row.feature),
            sig(row.g.0),
            sig(row.g.1),
            sig(row.g.2),
            w - 8.0,
            fmt_p(row.q)
        );
    }
    let name = if a.paired { "Cohen's dz" } else { "Hedges' g" };
    let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{INK}\" text-anchor=\"middle\">{} ({} − {}), 95 % CI</text>", (l + w - r) / 2.0, h - 10.0, name, esc(&a.levels[1]), esc(&a.levels[0]));
    s.push_str("</svg>");
    s
}

fn boxplots(a: &Analysis) -> String {
    let feats: Vec<&FeatureResult> = a.results.iter().take(a.opts.top.clamp(1, 24)).collect();
    let k = a.levels.len();
    let cols = 4usize;
    let (cw, ch) = (220.0, 220.0);
    let nrow = feats.len().div_ceil(cols).max(1);
    let (w, h) = (cw * cols as f64, ch * nrow as f64 + 34.0);
    let mut s = svg_open(w, h);
    // legend
    let mut lx = 12.0;
    for (g, lv) in a.levels.iter().enumerate() {
        let _ = write!(s, "<rect x=\"{lx}\" y=\"10\" width=\"12\" height=\"12\" rx=\"3\" fill=\"{}\"/><text x=\"{}\" y=\"20\" fill=\"{INK}\">{}</text>", SERIES[g % 8], lx + 17.0, esc(lv));
        lx += 30.0 + 7.0 * lv.chars().count() as f64;
    }
    for (i, f) in feats.iter().enumerate() {
        let ox = cw * (i % cols) as f64;
        let oy = 34.0 + ch * (i / cols) as f64;
        let (pl, pr, pt, pb) = (44.0, 10.0, 34.0, 26.0);
        let all: Vec<f64> = f.values.iter().flatten().copied().collect();
        let (mut lo, mut hi) = (all.iter().copied().fold(f64::INFINITY, f64::min), all.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        if hi <= lo {
            hi = lo + 1.0;
        }
        let pad = 0.06 * (hi - lo);
        lo -= pad;
        hi += pad;
        let sy = |v: f64| oy + ch - pb - (v - lo) / (hi - lo) * (ch - pt - pb);
        let bw = (cw - pl - pr) / k as f64;
        let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{INK}\" font-size=\"11.5\" font-weight=\"600\">{}</text><text x=\"{:.1}\" y=\"{:.1}\" fill=\"{INK2}\" font-size=\"10.5\">p {} · q {}</text>", ox + 8.0, oy + 12.0, esc(&short(&f.feature, 30)), ox + 8.0, oy + 26.0, fmt_pp(f.p), fmt_pp(f.q));
        for v in nice_ticks(lo, hi, 4) {
            let _ = write!(s, "<line x1=\"{:.1}\" x2=\"{:.1}\" y1=\"{2:.1}\" y2=\"{2:.1}\" stroke=\"{GRID}\"/><text x=\"{3:.1}\" y=\"{4:.1}\" fill=\"{INK2}\" font-size=\"10\" text-anchor=\"end\">{5}</text>", ox + pl, ox + cw - pr, sy(v), ox + pl - 4.0, sy(v) + 3.5, tick(v));
        }
        for g in 0..k {
            let v = &f.values[g];
            if v.is_empty() {
                continue;
            }
            let cx = ox + pl + bw * (g as f64 + 0.5);
            let col = SERIES[g % 8];
            let (q1, md, q3) = (super::inf::quantile(v, 0.25), super::inf::median(v), super::inf::quantile(v, 0.75));
            let iqr = q3 - q1;
            let wlo = v.iter().copied().filter(|x| *x >= q1 - 1.5 * iqr).fold(f64::INFINITY, f64::min);
            let whi = v.iter().copied().filter(|x| *x <= q3 + 1.5 * iqr).fold(f64::NEG_INFINITY, f64::max);
            let half = (bw * 0.28).min(26.0);
            let _ = write!(s, "<line x1=\"{cx:.1}\" x2=\"{cx:.1}\" y1=\"{:.1}\" y2=\"{:.1}\" stroke=\"{INK2}\" stroke-width=\"1.2\"/>", sy(wlo), sy(whi));
            let _ = write!(s, "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"3\" fill=\"{col}\" fill-opacity=\"0.22\" stroke=\"{col}\" stroke-width=\"1.5\"/>", cx - half, sy(q3), 2.0 * half, (sy(q1) - sy(q3)).max(1.0));
            let _ = write!(s, "<line x1=\"{:.1}\" x2=\"{:.1}\" y1=\"{2:.1}\" y2=\"{2:.1}\" stroke=\"{col}\" stroke-width=\"2.5\"/>", cx - half, cx + half, sy(md));
            // jittered points (deterministic)
            for (j, &x) in v.iter().enumerate() {
                let jit = (((j as f64 * 0.618_034) % 1.0) - 0.5) * half * 1.3;
                let _ = write!(s, "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"2.6\" fill=\"{col}\" fill-opacity=\"0.8\" stroke=\"#fff\" stroke-width=\"0.8\"/>", cx + jit, sy(x));
            }
            let _ = write!(s, "<text x=\"{cx:.1}\" y=\"{:.1}\" fill=\"{INK2}\" font-size=\"10\" text-anchor=\"middle\">{}</text>", oy + ch - 9.0, esc(&short(&a.levels[g], 12)));
        }
    }
    s.push_str("</svg>");
    s
}

fn corr_bars(a: &Analysis) -> String {
    let rows: Vec<&super::Correlation> = {
        let mut v: Vec<&super::Correlation> = a.correlations.iter().collect();
        v.sort_by(|x, y| x.p.total_cmp(&y.p));
        v.into_iter().take(20).collect()
    };
    let rh = 22.0;
    let (w, l, r, t, b) = (720.0, 300.0, 70.0, 16.0, 40.0);
    let h = t + b + rh * rows.len() as f64;
    let mut s = svg_open(w, h);
    let sx = |x: f64| l + (x + 1.0) / 2.0 * (w - l - r);
    for v in [-1.0, -0.5, 0.0, 0.5, 1.0] {
        let _ = write!(s, "<line x1=\"{0:.1}\" x2=\"{0:.1}\" y1=\"{t}\" y2=\"{1:.1}\" stroke=\"{2}\"/><text x=\"{0:.1}\" y=\"{3:.1}\" fill=\"{INK2}\" text-anchor=\"middle\">{4}</text>", sx(v), h - b, if v == 0.0 { INK2 } else { GRID }, h - b + 16.0, v);
    }
    for (i, c) in rows.iter().enumerate() {
        let y = t + rh * i as f64 + 3.0;
        let col = if c.q < a.opts.alpha { SERIES[0] } else { MUTED };
        let (x0, x1) = (sx(0.0f64.min(c.rho)), sx(0.0f64.max(c.rho)));
        let _ = write!(
            s,
            "<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{INK}\" text-anchor=\"end\">{}</text><rect x=\"{x0:.1}\" y=\"{y:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"3\" fill=\"{col}\"><title>rho = {}, n = {}, q {}</title></rect><text x=\"{:.1}\" y=\"{:.1}\" fill=\"{INK}\">{}</text>",
            l - 8.0,
            y + 12.0,
            esc(&short(&format!("{} ~ {}", c.feature, c.variable), 44)),
            (x1 - x0).max(1.0),
            rh - 6.0,
            sig(c.rho),
            c.n,
            fmt_pp(c.q),
            w - r + 6.0,
            y + 12.0,
            sig(c.rho)
        );
    }
    let _ = write!(s, "<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{INK}\" text-anchor=\"middle\">Spearman rho (blue: q &lt; {})</text>", (l + w - r) / 2.0, h - 8.0, a.opts.alpha);
    s.push_str("</svg>");
    s
}

fn html(a: &Analysis, figs: &[(String, String, String)]) -> String {
    let mut s = String::new();
    let title = if a.stage.is_empty() { "Group comparison".to_string() } else { format!("Group comparison: {}", a.stage) };
    let _ = write!(
        s,
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{}</title><style>
body{{font-family:Inter,Helvetica,Arial,sans-serif;color:{INK};max-width:1000px;margin:32px auto;padding:0 20px;line-height:1.55;background:#fff}}
h1{{font-size:26px;margin-bottom:4px}} h2{{font-size:19px;margin-top:36px;border-bottom:1px solid {GRID};padding-bottom:4px}}
.sub{{color:{INK2}}} .kpis{{display:flex;gap:14px;flex-wrap:wrap;margin:20px 0}} .kpi{{border:1px solid {GRID};border-radius:10px;padding:12px 16px;min-width:140px}}
.kpi b{{display:block;font-size:24px}} .kpi span{{color:{INK2};font-size:13px}}
table{{border-collapse:collapse;font-size:13px;width:100%;margin:10px 0;display:block;overflow-x:auto}} th,td{{padding:5px 8px;white-space:nowrap;border-bottom:1px solid {GRID};text-align:left;vertical-align:top}}
th{{color:{INK2};font-weight:600}} td.n{{text-align:right;white-space:nowrap;font-variant-numeric:tabular-nums}} tr.sig td:first-child{{font-weight:600}}
figure{{margin:18px 0}} figure svg{{max-width:100%;height:auto}} figcaption{{color:{INK2};font-size:13px}}
.text{{background:#f7f7f7;border-radius:10px;padding:14px 18px}} code{{background:#f1f1f1;padding:1px 4px;border-radius:4px}}
</style></head><body>",
        esc(&title)
    );
    let _ = write!(s, "<h1>{}</h1><div class=\"sub\">{} · alpha (FDR) = {} · nEEG4speed {}</div>", esc(&title), esc(&design_text(a)), a.opts.alpha, env!("CARGO_PKG_VERSION"));
    let sig_n = a.results.iter().filter(|r| r.q < a.opts.alpha).count();
    let _ = write!(s, "<div class=\"kpis\">");
    for (l, n) in a.levels.iter().zip(&a.n_subjects) {
        let _ = write!(s, "<div class=\"kpi\"><b>{n}</b><span>{}</span></div>", esc(l));
    }
    let _ = write!(s, "<div class=\"kpi\"><b>{}</b><span>features tested</span></div><div class=\"kpi\"><b>{sig_n}</b><span>significant (q &lt; {})</span></div></div>", a.results.len(), a.opts.alpha);
    let _ = write!(s, "<h2>Results</h2><div class=\"text\">{}</div>", esc(&results_text(a)));
    for (f, cap, svg) in figs {
        let _ = write!(s, "<figure>{svg}<figcaption>{} (<code>figures/{f}</code>)</figcaption></figure>", esc(cap));
    }
    // Table 1
    let _ = write!(s, "<h2>Table 1. Clinical characteristics</h2><table><tr><th>Variable</th><th></th>");
    for (l, n) in a.levels.iter().zip(&a.n_subjects) {
        let _ = write!(s, "<th>{} (n = {n})</th>", esc(l));
    }
    let _ = write!(s, "<th>Test</th><th>p</th></tr>");
    for r in &a.table1 {
        let _ = write!(s, "<tr><td>{}</td><td>{}</td>", esc(&r.variable), esc(&r.level));
        for c in &r.cells {
            let _ = write!(s, "<td>{}</td>", esc(c));
        }
        let _ = write!(s, "<td>{}</td><td class=\"n\">{}</td></tr>", esc(&r.test), if r.p.is_finite() { fmt_p(r.p) } else { String::new() });
    }
    s.push_str("</table>");
    // Table 2
    let _ = write!(s, "<h2>Table 2. Features ranked by p</h2><table><tr><th>Feature</th>");
    for l in &a.levels {
        let _ = write!(s, "<th>{}</th>", esc(l));
    }
    let _ = write!(s, "<th>Test</th><th>Statistic</th><th>p</th><th>q</th><th>Effect size</th>");
    if !a.covariates.is_empty() {
        let _ = write!(s, "<th>Adjusted q</th>");
    }
    s.push_str("</tr>");
    for r in a.results.iter().take(a.opts.top.max(30)) {
        let _ = write!(s, "<tr class=\"{}\"><td>{}</td>", if r.q < a.opts.alpha { "sig" } else { "" }, esc(&r.feature));
        for g in 0..a.levels.len() {
            let _ = write!(s, "<td class=\"n\">{}</td>", esc(&group_desc(r, g, r.parametric)));
        }
        let _ = write!(s, "<td>{}</td><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td>{}</td>", esc(&r.test), esc(&stat_text(r)), fmt_p(r.p), fmt_p(r.q), esc(&effect_text(r)));
        if !a.covariates.is_empty() {
            let _ = write!(s, "<td class=\"n\">{}</td>", r.ancova.as_ref().map(|x| fmt_p(x.q)).unwrap_or_default());
        }
        s.push_str("</tr>");
    }
    s.push_str("</table><p class=\"sub\">Mean ± SD for features tested parametrically, median [IQR] otherwise. Every feature: <code>feature_stats.csv</code>.</p>");
    let _ = write!(s, "<h2>Methods (statistical analysis)</h2><div class=\"text\">{}</div>", esc(&methods_text(a)));
    if !a.unmatched_features.is_empty() || !a.unmatched_clinical.is_empty() {
        let _ = write!(s, "<p class=\"sub\">{} recordings had no clinical row and {} clinical rows had no successful recording (see <code>matching.csv</code>).</p>", a.unmatched_features.len(), a.unmatched_clinical.len());
    }
    s.push_str("</body></html>");
    s
}
