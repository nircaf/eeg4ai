//! `neeg4speed stats`: join the per-subject feature table with a clinical table and compare groups.
//!
//! Inputs: a feature table (an output directory, whose `cohort/research_table_long.csv` is built
//! when missing, or any CSV / Parquet with a subject id column) and a clinical table (CSV / TSV /
//! Parquet: subject id, group, optional covariates and clinical scores).
//!
//! Per sleep stage (when the feature table has several) and per feature it reports group
//! descriptives, normality (Shapiro-Wilk) and variance homogeneity (Brown-Forsythe), parametric
//! and rank-based tests with effect sizes and confidence intervals, an optional covariate-adjusted
//! linear model (ANCOVA), a paired design (`--pair-by`), post-hoc pairwise tests with Holm
//! correction, Spearman correlations with clinical scores, and Benjamini-Hochberg FDR across
//! features. It writes CSV / Parquet tables, `report.md` (Methods and Results text, Table 1) and a
//! self-contained `report.html` with figures. Every test is checked against scipy / statsmodels by
//! `validation/validate_stats.py`.

pub mod frame;
pub mod inference;
pub mod report;

use anyhow::{anyhow, bail, Result};
use frame::{fmt_num, write_csv, Column, Frame};
use inference as inf;
use rayon::prelude::*;
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestChoice {
    /// Parametric when every group passes Shapiro-Wilk (p > 0.05), rank-based otherwise.
    Auto,
    Parametric,
    Nonparametric,
}

#[derive(Clone, Debug)]
pub struct StatsOptions {
    pub features: PathBuf,
    pub clinical: PathBuf,
    pub id_column: Option<String>,
    pub feature_id_column: Option<String>,
    pub group: String,
    pub groups: Vec<String>,
    pub control: Option<String>,
    pub covariates: Vec<String>,
    pub correlate: Vec<String>,
    pub table1: Vec<String>,
    pub pair_by: Option<String>,
    pub stages: Vec<String>,
    pub include: Option<Regex>,
    pub exclude: Option<Regex>,
    pub per_channel: bool,
    pub alpha: f64,
    pub test: TestChoice,
    pub min_n: usize,
    pub top: usize,
    pub out: PathBuf,
}

/// Pipeline bookkeeping columns of the research table: never analysed as features.
const BOOKKEEPING: [&str; 20] = [
    "project", "stage", "patient_id", "status", "reason", "detail", "staging_electrode", "segment_start_s", "segment_end_s",
    "segment_duration_s", "cleaned_duration_s", "n_channels", "n_rpeaks", "rpeaks_removed_pct", "n_windows_kept", "flipped_channels",
    "source_file", "segment_file", "timestamp", "sfreq",
];

fn is_channel_token(t: &str) -> bool {
    static RE: once_cell::sync::Lazy<Regex> = once_cell::sync::Lazy::new(|| {
        Regex::new(r"(?i)^(fp[12z]|af[0-9z]+|f[0-9z]+|fc[0-9z]+|ft[0-9]+|c[0-9z]+|cp[0-9z]+|t[0-9]+|tp[0-9]+|p[0-9z]+|po[0-9z]+|o[12z]|a[12]|m[12]|i[z12])$").unwrap()
    });
    RE.is_match(t)
}

/// Feature family: the name prefix before the first underscore (lower case).
pub fn family(name: &str) -> String {
    name.split('_').next().unwrap_or(name).to_ascii_lowercase()
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Desc {
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
    pub median: f64,
    pub q1: f64,
    pub q3: f64,
}

pub fn describe(v: &[f64]) -> Desc {
    Desc { n: v.len(), mean: inf::mean(v), sd: inf::sd(v), median: inf::median(v), q1: inf::quantile(v, 0.25), q3: inf::quantile(v, 0.75) }
}

#[derive(Clone, Debug, Default)]
pub struct FeatureResult {
    pub feature: String,
    pub family: String,
    pub desc: Vec<Desc>,
    pub shapiro_p: Vec<f64>,
    pub levene_p: f64,
    pub parametric: bool,
    pub test: String,
    pub stat: f64,
    pub df1: f64,
    pub df2: f64,
    pub p: f64,
    pub q: f64,
    pub q_family: f64,
    pub p_holm: f64,
    pub effect_name: String,
    pub effect: f64,
    pub effect_lo: f64,
    pub effect_hi: f64,
    /// All tests, name -> (stat, df1, df2, p)
    pub tests: Vec<(String, inf::TestResult)>,
    pub g: (f64, f64, f64),
    pub rank_biserial: f64,
    pub eta2: f64,
    pub omega2: f64,
    pub epsilon2: f64,
    pub ancova: Option<Ancova>,
    pub n_pairs: usize,
    /// Values per group (for figures).
    pub values: Vec<Vec<f64>>,
}

#[derive(Clone, Debug, Default)]
pub struct Ancova {
    pub n: usize,
    pub f: f64,
    pub df1: f64,
    pub df2: f64,
    pub p: f64,
    pub q: f64,
    pub partial_eta2: f64,
    /// Two groups: adjusted difference (case - control) and its 95 % CI.
    pub diff: f64,
    pub diff_lo: f64,
    pub diff_hi: f64,
}

#[derive(Clone, Debug)]
pub struct PostHoc {
    pub feature: String,
    pub a: String,
    pub b: String,
    pub test: String,
    pub stat: f64,
    pub p: f64,
    pub p_holm: f64,
    pub g: f64,
    pub rank_biserial: f64,
}

#[derive(Clone, Debug)]
pub struct Correlation {
    pub feature: String,
    pub variable: String,
    pub n: usize,
    pub rho: f64,
    pub p: f64,
    pub q: f64,
}

#[derive(Clone, Debug)]
pub struct Table1Row {
    pub variable: String,
    pub level: String,
    pub cells: Vec<String>,
    pub test: String,
    pub p: f64,
}

/// Everything one analysis (one stage) produced; `report` turns it into text and figures.
pub struct Analysis {
    pub stage: String,
    pub levels: Vec<String>,
    pub control: String,
    pub paired: bool,
    pub n_subjects: Vec<usize>,
    pub results: Vec<FeatureResult>,
    pub skipped: Vec<(String, String)>,
    pub posthoc: Vec<PostHoc>,
    pub correlations: Vec<Correlation>,
    pub table1: Vec<Table1Row>,
    pub covariates: Vec<String>,
    pub unmatched_features: Vec<String>,
    pub unmatched_clinical: Vec<String>,
    pub opts: StatsOptions,
    pub out_dir: PathBuf,
}

fn norm_id(s: &str) -> String {
    let t = s.trim().to_ascii_lowercase();
    let t = t.strip_suffix(".edf").or_else(|| t.strip_suffix(".bdf")).unwrap_or(&t).to_string();
    t
}

fn load_features(path: &Path) -> Result<Frame> {
    if path.is_dir() {
        let long = path.join("cohort").join("research_table_long.csv");
        if path.join("results").is_dir() {
            crate::tools::cohort(path, &[], &[])?;
        }
        if long.exists() {
            return Frame::read(&long);
        }
        let single = path.join("research_table.csv");
        if single.exists() {
            return Frame::read(&single);
        }
        bail!("{}: no cohort/research_table_long.csv or research_table.csv (run `neeg4speed run` first)", path.display());
    }
    Frame::read(path)
}

fn find_id_col(f: &Frame, given: Option<&str>, what: &str) -> Result<usize> {
    if let Some(g) = given {
        return f.idx(g).ok_or_else(|| anyhow!("{what}: no column '{g}' (columns: {})", f.names.join(", ")));
    }
    for c in ["patient_id", "subject_id", "participant_id", "subject", "participant", "id", "patient", "record_id", "file", "filename"] {
        if let Some(i) = f.idx(c) {
            return Ok(i);
        }
    }
    bail!("{what}: could not find the subject id column; pass it with --id-column (columns: {})", f.names.join(", "))
}

pub fn run(opts: &StatsOptions) -> Result<Vec<PathBuf>> {
    let feats = load_features(&opts.features)?;
    let clin = Frame::read(&opts.clinical)?;
    let fid = find_id_col(&feats, opts.feature_id_column.as_deref(), "feature table")?;
    let cid = find_id_col(&clin, opts.id_column.as_deref(), "clinical table")?;
    let gcol = clin.idx(&opts.group).ok_or_else(|| anyhow!("clinical table: no group column '{}' (columns: {})", opts.group, clin.names.join(", ")))?;

    // stages present in the feature table
    let stage_col = feats.idx("stage");
    let mut stages: Vec<String> = vec![];
    if let Some(sc) = stage_col {
        for i in 0..feats.n_rows {
            if let Some(s) = feats.cols[sc].text(i) {
                if !stages.contains(&s) {
                    stages.push(s);
                }
            }
        }
    }
    if !opts.stages.is_empty() {
        stages.retain(|s| opts.stages.contains(s));
        if stages.is_empty() {
            bail!("none of the requested stages {:?} are in the feature table", opts.stages);
        }
    }
    if stages.is_empty() {
        stages.push(String::new());
    }
    std::fs::create_dir_all(&opts.out)?;
    let mut written = vec![];
    for st in &stages {
        let out_dir = if stages.len() > 1 { opts.out.join(st) } else { opts.out.clone() };
        std::fs::create_dir_all(&out_dir)?;
        let rows: Vec<usize> = (0..feats.n_rows)
            .filter(|&i| st.is_empty() || stage_col.and_then(|c| feats.cols[c].text(i)).as_deref() == Some(st.as_str()))
            .filter(|&i| feats.col("status").and_then(|c| c.text(i)).map(|s| s == "success").unwrap_or(true))
            .collect();
        let a = analyse(opts, &feats, &rows, fid, &clin, cid, gcol, st, &out_dir)?;
        written.extend(report::write_all(&a)?);
    }
    Ok(written)
}

#[allow(clippy::too_many_arguments)]
fn analyse(opts: &StatsOptions, feats: &Frame, rows: &[usize], fid: usize, clin: &Frame, cid: usize, gcol: usize, stage: &str, out_dir: &Path) -> Result<Analysis> {
    // ---- join
    let mut clin_by_id: HashMap<String, usize> = HashMap::new();
    for i in 0..clin.n_rows {
        if let Some(id) = clin.cols[cid].text(i) {
            clin_by_id.entry(norm_id(&id)).or_insert(i);
        }
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut pairs: Vec<(usize, usize)> = vec![]; // (feature row, clinical row)
    let mut unmatched_features = vec![];
    for &r in rows {
        let Some(id) = feats.cols[fid].text(r) else { continue };
        let k = norm_id(&id);
        if seen.contains_key(&k) {
            continue; // duplicate subject within a stage: first row wins
        }
        match clin_by_id.get(&k) {
            Some(&c) => {
                seen.insert(k, r);
                pairs.push((r, c));
            }
            None => unmatched_features.push(id),
        }
    }
    let matched: std::collections::HashSet<usize> = pairs.iter().map(|p| p.1).collect();
    let unmatched_clinical: Vec<String> = (0..clin.n_rows).filter(|i| !matched.contains(i)).filter_map(|i| clin.cols[cid].text(i)).collect();

    // ---- groups
    let gval = |c: usize| clin.cols[gcol].text(c);
    let mut levels: Vec<String> = if !opts.groups.is_empty() {
        opts.groups.clone()
    } else {
        let mut l: Vec<String> = pairs.iter().filter_map(|&(_, c)| gval(c)).collect();
        l.sort();
        l.dedup();
        l
    };
    if let Some(ctrl) = &opts.control {
        if let Some(p) = levels.iter().position(|l| l == ctrl) {
            let c = levels.remove(p);
            levels.insert(0, c);
        } else {
            bail!("--control '{ctrl}' is not a level of '{}' (levels: {})", opts.group, levels.join(", "));
        }
    } else if opts.groups.is_empty() {
        // put a recognisable control group first
        if let Some(p) = levels.iter().position(|l| {
            let x = l.to_ascii_lowercase();
            ["control", "controls", "hc", "healthy", "ctrl", "con", "pre", "baseline"].contains(&x.as_str())
        }) {
            let c = levels.remove(p);
            levels.insert(0, c);
        }
    }
    pairs.retain(|&(_, c)| gval(c).map(|g| levels.contains(&g)).unwrap_or(false));
    if levels.len() < 2 {
        bail!("[{stage}] need at least two groups in '{}', found {:?} among {} matched subjects", opts.group, levels, pairs.len());
    }
    let group_of: Vec<usize> = pairs.iter().map(|&(_, c)| levels.iter().position(|l| Some(l.clone()) == gval(c)).unwrap()).collect();
    let n_subjects: Vec<usize> = (0..levels.len()).map(|g| group_of.iter().filter(|&&x| x == g).count()).collect();

    // ---- paired design
    let paired = opts.pair_by.is_some();
    let pair_key: Option<Vec<Option<String>>> = match &opts.pair_by {
        Some(pb) => {
            let pc = clin.idx(pb).ok_or_else(|| anyhow!("clinical table: no --pair-by column '{pb}'"))?;
            if levels.len() != 2 {
                bail!("--pair-by needs exactly two levels of '{}' (e.g. pre and post); found {}", opts.group, levels.len());
            }
            Some(pairs.iter().map(|&(_, c)| clin.cols[pc].text(c)).collect())
        }
        None => None,
    };

    // ---- covariates: numeric as is, text as dummy columns (first level = reference)
    let mut cov_cols: Vec<(String, Vec<f64>)> = vec![];
    for cv in &opts.covariates {
        let ci = clin.idx(cv).ok_or_else(|| anyhow!("clinical table: no covariate column '{cv}'"))?;
        match &clin.cols[ci] {
            Column::Num(_) => cov_cols.push((cv.clone(), pairs.iter().map(|&(_, c)| clin.cols[ci].num(c)).collect())),
            Column::Str(_) => {
                let vals: Vec<Option<String>> = pairs.iter().map(|&(_, c)| clin.cols[ci].text(c)).collect();
                let mut lv: Vec<String> = vals.iter().flatten().cloned().collect();
                lv.sort();
                lv.dedup();
                for l in lv.iter().skip(1) {
                    cov_cols.push((format!("{cv}[{l}]"), vals.iter().map(|v| match v {
                        Some(x) if x == l => 1.0,
                        Some(_) => 0.0,
                        None => f64::NAN,
                    }).collect()));
                }
            }
        }
    }

    // ---- feature columns
    let clin_names: Vec<String> = clin.names.iter().map(|n| frame::norm_name(n)).collect();
    let feature_cols: Vec<usize> = (0..feats.names.len())
        .filter(|&j| j != fid && matches!(feats.cols[j], Column::Num(_)))
        .filter(|&j| !BOOKKEEPING.contains(&feats.names[j].as_str()) && !feats.names[j].starts_with("seconds_"))
        .filter(|&j| !clin_names.contains(&frame::norm_name(&feats.names[j])))
        .filter(|&j| opts.per_channel || !feats.names[j].split('_').any(is_channel_token))
        .filter(|&j| opts.include.as_ref().map(|r| r.is_match(&feats.names[j])).unwrap_or(true))
        .filter(|&j| !opts.exclude.as_ref().map(|r| r.is_match(&feats.names[j])).unwrap_or(false))
        .collect();

    let k = levels.len();
    let analysed: Vec<std::result::Result<FeatureResult, (String, String)>> = feature_cols
        .par_iter()
        .map(|&j| {
            let name = feats.names[j].clone();
            let y: Vec<f64> = pairs.iter().map(|&(r, _)| feats.cols[j].num(r)).collect();
            feature_result(opts, &name, &y, &group_of, k, pair_key.as_deref(), &cov_cols)
        })
        .collect();
    let mut results = vec![];
    let mut skipped = vec![];
    for r in analysed {
        match r {
            Ok(v) => results.push(v),
            Err(e) => skipped.push(e),
        }
    }

    // ---- multiple comparisons
    let p: Vec<f64> = results.iter().map(|r| r.p).collect();
    let q = inf::fdr_bh(&p);
    let h = inf::holm(&p);
    for (i, r) in results.iter_mut().enumerate() {
        r.q = q[i];
        r.p_holm = h[i];
    }
    let mut fams: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, r) in results.iter().enumerate() {
        fams.entry(r.family.clone()).or_default().push(i);
    }
    for idx in fams.values() {
        let qf = inf::fdr_bh(&idx.iter().map(|&i| results[i].p).collect::<Vec<_>>());
        for (t, &i) in idx.iter().enumerate() {
            results[i].q_family = qf[t];
        }
    }
    let ap: Vec<f64> = results.iter().map(|r| r.ancova.as_ref().map(|a| a.p).unwrap_or(f64::NAN)).collect();
    let aq = inf::fdr_bh(&ap);
    for (i, r) in results.iter_mut().enumerate() {
        if let Some(a) = r.ancova.as_mut() {
            a.q = aq[i];
        }
    }
    results.sort_by(|a, b| a.p.total_cmp(&b.p));

    // ---- post hoc (three or more groups)
    let mut posthoc = vec![];
    if k >= 3 {
        for r in &results {
            let mut ph = vec![];
            for a in 0..k {
                for b in (a + 1)..k {
                    let (x, y) = (&r.values[b], &r.values[a]);
                    let (test, tr) = if r.parametric { ("Welch t", inf::welch_t(x, y)) } else { ("Mann-Whitney U", inf::mann_whitney(x, y)) };
                    let mw = inf::mann_whitney(x, y);
                    ph.push(PostHoc {
                        feature: r.feature.clone(),
                        a: levels[b].clone(),
                        b: levels[a].clone(),
                        test: test.into(),
                        stat: tr.stat,
                        p: tr.p,
                        p_holm: f64::NAN,
                        g: inf::hedges_g(x, y).0,
                        rank_biserial: 2.0 * mw.stat / (x.len() * y.len()) as f64 - 1.0,
                    });
                }
            }
            let hp = inf::holm(&ph.iter().map(|x| x.p).collect::<Vec<_>>());
            for (x, v) in ph.iter_mut().zip(hp) {
                x.p_holm = v;
            }
            posthoc.extend(ph);
        }
    }

    // ---- correlations with clinical scores
    let mut correlations = vec![];
    for var in &opts.correlate {
        let ci = clin.idx(var).ok_or_else(|| anyhow!("clinical table: no --correlate column '{var}'"))?;
        let cv: Vec<f64> = pairs.iter().map(|&(_, c)| clin.cols[ci].num(c)).collect();
        let mut block: Vec<Correlation> = feature_cols
            .par_iter()
            .filter_map(|&j| {
                let (mut a, mut b) = (vec![], vec![]);
                for (t, &(r, _)) in pairs.iter().enumerate() {
                    let (x, y) = (feats.cols[j].num(r), cv[t]);
                    if x.is_finite() && y.is_finite() {
                        a.push(x);
                        b.push(y);
                    }
                }
                if a.len() < opts.min_n.max(3) || inf::var(&a) == 0.0 || inf::var(&b) == 0.0 {
                    return None;
                }
                let s = inf::spearman(&a, &b);
                Some(Correlation { feature: feats.names[j].clone(), variable: var.clone(), n: a.len(), rho: s.stat, p: s.p, q: f64::NAN })
            })
            .collect();
        let q = inf::fdr_bh(&block.iter().map(|c| c.p).collect::<Vec<_>>());
        for (c, v) in block.iter_mut().zip(q) {
            c.q = v;
        }
        block.sort_by(|a, b| a.p.total_cmp(&b.p));
        correlations.extend(block);
    }

    // ---- Table 1
    let pair_col = opts.pair_by.as_ref().and_then(|p| clin.idx(p));
    let t1_cols: Vec<usize> = if !opts.table1.is_empty() {
        opts.table1.iter().map(|c| clin.idx(c).ok_or_else(|| anyhow!("clinical table: no --table1 column '{c}'"))).collect::<Result<_>>()?
    } else {
        (0..clin.names.len()).filter(|&j| j != cid && j != gcol && Some(j) != pair_col).collect()
    };
    let table1 = table_one(clin, &t1_cols, &pairs, &group_of, k, n_subjects.clone());

    Ok(Analysis {
        stage: stage.to_string(),
        control: levels[0].clone(),
        levels,
        paired,
        n_subjects,
        results,
        skipped,
        posthoc,
        correlations,
        table1,
        covariates: cov_cols.iter().map(|c| c.0.clone()).collect(),
        unmatched_features,
        unmatched_clinical,
        opts: opts.clone(),
        out_dir: out_dir.to_path_buf(),
    })
}

fn feature_result(
    opts: &StatsOptions,
    name: &str,
    y: &[f64],
    group_of: &[usize],
    k: usize,
    pair_key: Option<&[Option<String>]>,
    cov: &[(String, Vec<f64>)],
) -> std::result::Result<FeatureResult, (String, String)> {
    let skip = |why: &str| Err((name.to_string(), why.to_string()));
    let mut values: Vec<Vec<f64>> = vec![vec![]; k];
    for (i, &v) in y.iter().enumerate() {
        if v.is_finite() {
            values[group_of[i]].push(v);
        }
    }
    if values.iter().any(|v| v.len() < opts.min_n) {
        return skip(&format!("fewer than {} values in a group", opts.min_n));
    }
    let all: Vec<f64> = values.iter().flatten().copied().collect();
    if inf::var(&all) == 0.0 || !inf::var(&all).is_finite() {
        return skip("constant");
    }
    let mut r = FeatureResult { feature: name.to_string(), family: family(name), ..Default::default() };
    r.desc = values.iter().map(|v| describe(v)).collect();
    r.shapiro_p = values.iter().map(|v| if v.len() >= 3 && v.len() <= 5000 { inf::shapiro(v).p } else { f64::NAN }).collect();
    r.levene_p = inf::levene(&values).p;
    r.parametric = match opts.test {
        TestChoice::Parametric => true,
        TestChoice::Nonparametric => false,
        TestChoice::Auto => r.shapiro_p.iter().all(|&p| p.is_nan() || p > 0.05),
    };

    if let Some(keys) = pair_key {
        // paired: match level 0 and level 1 rows by subject key
        let mut m0: HashMap<&str, f64> = HashMap::new();
        let mut m1: HashMap<&str, f64> = HashMap::new();
        for (i, kk) in keys.iter().enumerate() {
            if let (Some(kk), true) = (kk, y[i].is_finite()) {
                if group_of[i] == 0 {
                    m0.entry(kk.as_str()).or_insert(y[i]);
                } else {
                    m1.entry(kk.as_str()).or_insert(y[i]);
                }
            }
        }
        let mut subj: Vec<&str> = m0.keys().filter(|s| m1.contains_key(*s)).copied().collect();
        subj.sort();
        let a: Vec<f64> = subj.iter().map(|s| m1[s]).collect();
        let b: Vec<f64> = subj.iter().map(|s| m0[s]).collect();
        if a.len() < opts.min_n {
            return skip(&format!("fewer than {} complete pairs", opts.min_n));
        }
        let d: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x - y).collect();
        set_paired_normality(opts, &d, &mut r);
        r.n_pairs = a.len();
        let pt = inf::paired_t(&a, &b);
        let wx = inf::wilcoxon(&a, &b);
        let dz = inf::mean(&d) / inf::sd(&d);
        let nz: Vec<f64> = d.iter().copied().filter(|&v| v != 0.0).collect();
        let (rk, _) = inf::rankdata(&nz.iter().map(|v| v.abs()).collect::<Vec<_>>());
        let rp: f64 = nz.iter().zip(&rk).filter(|(v, _)| **v > 0.0).map(|(_, r)| r).sum();
        let rm: f64 = nz.iter().zip(&rk).filter(|(v, _)| **v < 0.0).map(|(_, r)| r).sum();
        r.rank_biserial = (rp - rm) / (rp + rm);
        r.tests.push(("paired t".into(), pt));
        r.tests.push(("Wilcoxon signed-rank".into(), wx));
        let n = d.len() as f64;
        let se = (1.0 / n + dz * dz / (2.0 * n)).sqrt();
        r.g = (dz, dz - 1.96 * se, dz + 1.96 * se);
        if r.parametric {
            let gg = r.g;
            set_primary(&mut r, "paired t", pt, "Cohen's dz", dz, gg.1, gg.2);
        } else {
            let rb = r.rank_biserial;
            set_primary(&mut r, "Wilcoxon signed-rank", wx, "matched-pairs rank-biserial r", rb, f64::NAN, f64::NAN);
        }
        r.values = vec![b, a];
        return Ok(r);
    }

    if k == 2 {
        let (case, ctrl) = (&values[1], &values[0]);
        let wt = inf::welch_t(case, ctrl);
        let mw = inf::mann_whitney(case, ctrl);
        r.g = inf::hedges_g(case, ctrl);
        r.rank_biserial = 2.0 * mw.stat / (case.len() * ctrl.len()) as f64 - 1.0;
        r.tests.push(("Welch t".into(), wt));
        r.tests.push(("Mann-Whitney U".into(), mw));
        if r.parametric {
            let gg = r.g;
            set_primary(&mut r, "Welch t", wt, "Hedges' g", gg.0, gg.1, gg.2);
        } else {
            let rb = r.rank_biserial;
            let (lo, hi) = rb_ci(rb, case.len(), ctrl.len());
            set_primary(&mut r, "Mann-Whitney U", mw, "rank-biserial r", rb, lo, hi);
        }
    } else {
        let wa = inf::welch_anova(&values);
        let kw = inf::kruskal(&values);
        let (_, eta2, omega2) = inf::anova(&values);
        let n = all.len() as f64;
        r.eta2 = eta2;
        r.omega2 = omega2;
        r.epsilon2 = kw.stat / (n - 1.0);
        r.tests.push(("Welch ANOVA".into(), wa));
        r.tests.push(("Kruskal-Wallis H".into(), kw));
        if r.parametric {
            set_primary(&mut r, "Welch ANOVA", wa, "omega squared", omega2, f64::NAN, f64::NAN);
        } else {
            let e = r.epsilon2;
            set_primary(&mut r, "Kruskal-Wallis H", kw, "epsilon squared", e, f64::NAN, f64::NAN);
        }
    }

    if !cov.is_empty() {
        r.ancova = ancova(y, group_of, k, cov);
    }
    r.values = values;
    Ok(r)
}

fn set_paired_normality(opts: &StatsOptions, d: &[f64], r: &mut FeatureResult) {
    // the paired tests assume normality of the differences, not of each group
    let sp = if d.len() >= 3 { inf::shapiro(d).p } else { f64::NAN };
    r.parametric = match opts.test {
        TestChoice::Parametric => true,
        TestChoice::Nonparametric => false,
        TestChoice::Auto => sp.is_nan() || sp > 0.05,
    };
    r.shapiro_p = vec![sp];
}

/// 95 % CI of the rank-biserial correlation via the Fisher z transform with the
/// Mann-Whitney standard error (Kerby 2014; Bonett & Wright 2000 style approximation).
fn rb_ci(r: f64, n1: usize, n2: usize) -> (f64, f64) {
    let (a, b) = (n1 as f64, n2 as f64);
    let se = ((a + b + 1.0) / (3.0 * a * b)).sqrt();
    let z = r.clamp(-0.999_999, 0.999_999).atanh();
    ((z - 1.96 * se).tanh(), (z + 1.96 * se).tanh())
}

fn set_primary(r: &mut FeatureResult, test: &str, t: inf::TestResult, en: &str, e: f64, lo: f64, hi: f64) {
    r.test = test.into();
    r.stat = t.stat;
    r.df1 = t.df1;
    r.df2 = t.df2;
    r.p = t.p;
    r.effect_name = en.into();
    r.effect = e;
    r.effect_lo = lo;
    r.effect_hi = hi;
}

/// y ~ group + covariates (OLS); F test of the group terms against the covariates-only model.
fn ancova(y: &[f64], group_of: &[usize], k: usize, cov: &[(String, Vec<f64>)]) -> Option<Ancova> {
    let rows: Vec<usize> = (0..y.len()).filter(|&i| y[i].is_finite() && cov.iter().all(|c| c.1[i].is_finite())).collect();
    let n = rows.len();
    let full: Vec<Vec<f64>> = rows
        .iter()
        .map(|&i| {
            let mut x = vec![1.0];
            for g in 1..k {
                x.push(if group_of[i] == g { 1.0 } else { 0.0 });
            }
            x.extend(cov.iter().map(|c| c.1[i]));
            x
        })
        .collect();
    let reduced: Vec<Vec<f64>> = full.iter().map(|x| {
        let mut v = vec![1.0];
        v.extend_from_slice(&x[k..]);
        v
    }).collect();
    let yy: Vec<f64> = rows.iter().map(|&i| y[i]).collect();
    let f = inf::ols(&full, &yy)?;
    let r = inf::ols(&reduced, &yy)?;
    let df1 = (k - 1) as f64;
    let fstat = ((r.rss - f.rss) / df1) / (f.rss / f.df_resid);
    let mut a = Ancova {
        n,
        f: fstat,
        df1,
        df2: f.df_resid,
        p: inf::f_sf(fstat, df1, f.df_resid),
        q: f64::NAN,
        partial_eta2: (r.rss - f.rss) / r.rss,
        diff: f64::NAN,
        diff_lo: f64::NAN,
        diff_hi: f64::NAN,
    };
    if k == 2 {
        let tc = inf::t_ppf(0.975, f.df_resid);
        a.diff = f.beta[1];
        a.diff_lo = f.beta[1] - tc * f.se[1];
        a.diff_hi = f.beta[1] + tc * f.se[1];
    }
    Some(a)
}

fn table_one(clin: &Frame, cols: &[usize], pairs: &[(usize, usize)], group_of: &[usize], k: usize, n_subjects: Vec<usize>) -> Vec<Table1Row> {
    let mut out = vec![Table1Row { variable: "N".into(), level: String::new(), cells: n_subjects.iter().map(|n| n.to_string()).collect(), test: String::new(), p: f64::NAN }];
    for &j in cols {
        let name = clin.names[j].clone();
        match &clin.cols[j] {
            Column::Num(_) => {
                let mut vals: Vec<Vec<f64>> = vec![vec![]; k];
                for (t, &(_, c)) in pairs.iter().enumerate() {
                    let v = clin.cols[j].num(c);
                    if v.is_finite() {
                        vals[group_of[t]].push(v);
                    }
                }
                if vals.iter().any(|v| v.len() < 2) {
                    continue;
                }
                let normal = vals.iter().all(|v| v.len() < 3 || inf::shapiro(v).p > 0.05);
                let (test, p) = match (k, normal) {
                    (2, true) => ("Welch t", inf::welch_t(&vals[1], &vals[0]).p),
                    (2, false) => ("Mann-Whitney U", inf::mann_whitney(&vals[1], &vals[0]).p),
                    (_, true) => ("Welch ANOVA", inf::welch_anova(&vals).p),
                    (_, false) => ("Kruskal-Wallis H", inf::kruskal(&vals).p),
                };
                let cells = vals
                    .iter()
                    .enumerate()
                    .map(|(g, v)| {
                        let miss = n_subjects[g] - v.len();
                        let base = if normal {
                            format!("{} ± {}", sig(inf::mean(v)), sig(inf::sd(v)))
                        } else {
                            format!("{} [{}, {}]", sig(inf::median(v)), sig(inf::quantile(v, 0.25)), sig(inf::quantile(v, 0.75)))
                        };
                        if miss > 0 { format!("{base} (missing {miss})") } else { base }
                    })
                    .collect();
                let level = if normal { "mean ± SD" } else { "median [IQR]" };
                out.push(Table1Row { variable: name, level: level.into(), cells, test: test.into(), p });
            }
            Column::Str(_) => {
                let mut lv: Vec<String> = pairs.iter().filter_map(|&(_, c)| clin.cols[j].text(c)).collect();
                lv.sort();
                lv.dedup();
                if lv.len() < 2 || lv.len() > 12 {
                    continue;
                }
                let mut tab = vec![vec![0.0; k]; lv.len()];
                for (t, &(_, c)) in pairs.iter().enumerate() {
                    if let Some(v) = clin.cols[j].text(c) {
                        let li = lv.iter().position(|x| *x == v).unwrap();
                        tab[li][group_of[t]] += 1.0;
                    }
                }
                let col_tot: Vec<f64> = (0..k).map(|g| tab.iter().map(|r| r[g]).sum()).collect();
                let tot: f64 = col_tot.iter().sum();
                let row_tot: Vec<f64> = tab.iter().map(|r| r.iter().sum()).collect();
                let small = tab.iter().enumerate().any(|(i, r)| r.iter().enumerate().any(|(g, _)| row_tot[i] * col_tot[g] / tot < 5.0));
                let (test, p) = if lv.len() == 2 && k == 2 && small {
                    ("Fisher exact", inf::fisher_exact(tab[0][0], tab[0][1], tab[1][0], tab[1][1]).p)
                } else {
                    ("chi-square", inf::chi2_contingency(&tab).p)
                };
                for (i, l) in lv.iter().enumerate() {
                    let cells = (0..k).map(|g| format!("{} ({:.1} %)", tab[i][g] as i64, 100.0 * tab[i][g] / col_tot[g].max(1.0))).collect();
                    out.push(Table1Row {
                        variable: if i == 0 { name.clone() } else { String::new() },
                        level: l.clone(),
                        cells,
                        test: if i == 0 { test.into() } else { String::new() },
                        p: if i == 0 { p } else { f64::NAN },
                    });
                }
            }
        }
    }
    out
}

/// Number with three significant digits, no exponent for ordinary magnitudes.
pub fn sig(x: f64) -> String {
    if !x.is_finite() {
        return "NA".into();
    }
    let a = x.abs();
    if a != 0.0 && !(1e-3..1e5).contains(&a) {
        return format!("{x:.2e}");
    }
    let d = if a == 0.0 { 0 } else { (2 - a.log10().floor() as i32).max(0) as usize };
    format!("{x:.d$}")
}

/// p-value in journal style.
pub fn fmt_p(p: f64) -> String {
    if !p.is_finite() {
        "NA".into()
    } else if p < 0.001 {
        "< 0.001".into()
    } else {
        format!("{p:.3}")
    }
}

/// Write the per-feature table as CSV + Parquet.
pub fn write_feature_table(a: &Analysis, dir: &Path) -> Result<Vec<PathBuf>> {
    use crate::features::research_table::{Col, Table};
    let mut t = Table::new("Group comparison per feature (neeg4speed stats)");
    let rs = &a.results;
    let s = |f: &dyn Fn(&FeatureResult) -> String| Col::Str(rs.iter().map(f).collect());
    let fl = |f: &dyn Fn(&FeatureResult) -> f64| Col::F64N(rs.iter().map(f).collect());
    t.push("feature", "", s(&|r| r.feature.clone()));
    t.push("family", "", s(&|r| r.family.clone()));
    t.push("test", "", s(&|r| r.test.clone()));
    t.push("statistic", "", fl(&|r| r.stat));
    t.push("df1", "", fl(&|r| r.df1));
    t.push("df2", "", fl(&|r| r.df2));
    t.push("p", "", fl(&|r| r.p));
    t.push("q_fdr", "", fl(&|r| r.q));
    t.push("q_fdr_family", "", fl(&|r| r.q_family));
    t.push("p_holm", "", fl(&|r| r.p_holm));
    t.push("significant", "", Col::Bool(rs.iter().map(|r| r.q < a.opts.alpha).collect()));
    t.push("effect_size", "", s(&|r| r.effect_name.clone()));
    t.push("effect", "", fl(&|r| r.effect));
    t.push("effect_ci_low", "", fl(&|r| r.effect_lo));
    t.push("effect_ci_high", "", fl(&|r| r.effect_hi));
    for (g, l) in a.levels.iter().enumerate() {
        t.push(&format!("n_{l}"), "count", Col::I64(rs.iter().map(|r| r.values.get(g).map(|v| v.len()).unwrap_or(0) as i64).collect()));
        let gd = |f: fn(&Desc) -> f64| Col::F64N(rs.iter().map(|r| r.values.get(g).map(|v| f(&describe(v))).unwrap_or(f64::NAN)).collect());
        t.push(&format!("mean_{l}"), "", gd(|d| d.mean));
        t.push(&format!("sd_{l}"), "", gd(|d| d.sd));
        t.push(&format!("median_{l}"), "", gd(|d| d.median));
        t.push(&format!("q1_{l}"), "", gd(|d| d.q1));
        t.push(&format!("q3_{l}"), "", gd(|d| d.q3));
    }
    let names: Vec<String> = rs.first().map(|r| r.tests.iter().map(|t| t.0.clone()).collect()).unwrap_or_default();
    for (ti, tn) in names.iter().enumerate() {
        let key = tn.to_ascii_lowercase().replace([' ', '-', '\''], "_");
        t.push(&format!("{key}_stat"), "", fl(&|r| r.tests.get(ti).map(|x| x.1.stat).unwrap_or(f64::NAN)));
        t.push(&format!("{key}_df"), "", fl(&|r| r.tests.get(ti).map(|x| x.1.df1).unwrap_or(f64::NAN)));
        t.push(&format!("{key}_p"), "", fl(&|r| r.tests.get(ti).map(|x| x.1.p).unwrap_or(f64::NAN)));
    }
    if a.levels.len() == 2 {
        t.push(if a.paired { "cohens_dz" } else { "hedges_g" }, "", fl(&|r| r.g.0));
        t.push(if a.paired { "cohens_dz_ci_low" } else { "hedges_g_ci_low" }, "", fl(&|r| r.g.1));
        t.push(if a.paired { "cohens_dz_ci_high" } else { "hedges_g_ci_high" }, "", fl(&|r| r.g.2));
        t.push("rank_biserial", "", fl(&|r| r.rank_biserial));
    } else {
        t.push("eta_squared", "", fl(&|r| r.eta2));
        t.push("omega_squared", "", fl(&|r| r.omega2));
        t.push("epsilon_squared", "", fl(&|r| r.epsilon2));
    }
    if a.paired {
        t.push("n_pairs", "count", Col::I64(rs.iter().map(|r| r.n_pairs as i64).collect()));
        t.push("shapiro_p_differences", "", fl(&|r| r.shapiro_p.first().copied().unwrap_or(f64::NAN)));
    } else {
        for (g, l) in a.levels.iter().enumerate() {
            t.push(&format!("shapiro_p_{l}"), "", fl(&|r| r.shapiro_p.get(g).copied().unwrap_or(f64::NAN)));
        }
        t.push("levene_p", "", fl(&|r| r.levene_p));
    }
    if !a.covariates.is_empty() {
        let an = |f: fn(&Ancova) -> f64| Col::F64N(rs.iter().map(|r| r.ancova.as_ref().map(f).unwrap_or(f64::NAN)).collect());
        t.push("ancova_n", "count", an(|x| x.n as f64));
        t.push("ancova_F", "", an(|x| x.f));
        t.push("ancova_df1", "", an(|x| x.df1));
        t.push("ancova_df2", "", an(|x| x.df2));
        t.push("ancova_p", "", an(|x| x.p));
        t.push("ancova_q_fdr", "", an(|x| x.q));
        t.push("ancova_partial_eta2", "", an(|x| x.partial_eta2));
        if a.levels.len() == 2 {
            t.push("ancova_adjusted_diff", "", an(|x| x.diff));
            t.push("ancova_adjusted_diff_ci_low", "", an(|x| x.diff_lo));
            t.push("ancova_adjusted_diff_ci_high", "", an(|x| x.diff_hi));
        }
    }
    let meta = vec![
        ("neeg4speed.group".to_string(), a.opts.group.clone()),
        ("neeg4speed.levels".to_string(), a.levels.join(",")),
        ("neeg4speed.covariates".to_string(), a.covariates.join(",")),
        ("neeg4speed.alpha".to_string(), a.opts.alpha.to_string()),
    ];
    let pq = dir.join("feature_stats.parquet");
    t.write(&pq, &meta)?;
    // CSV mirror
    let header: Vec<String> = t.columns.iter().map(|c| c.0.clone()).collect();
    let rows: Vec<Vec<String>> = (0..t.n_rows())
        .map(|i| {
            t.columns
                .iter()
                .map(|(_, _, c)| match c {
                    Col::F64(v) | Col::F64N(v) => fmt_num(v[i]),
                    Col::I64(v) => v[i].to_string(),
                    Col::I64N(v) => v[i].map(|x| x.to_string()).unwrap_or_default(),
                    Col::Str(v) => v[i].clone(),
                    Col::StrN(v) => v[i].clone().unwrap_or_default(),
                    Col::Bool(v) => v[i].to_string(),
                })
                .collect()
        })
        .collect();
    let csv = dir.join("feature_stats.csv");
    write_csv(&csv, &header, &rows)?;
    Ok(vec![pq, csv])
}
