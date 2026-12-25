#!/usr/bin/env python3
"""Check `neeg4speed stats` against scipy.stats / statsmodels on synthetic cohorts.

Designs covered: two groups (with covariates and clinical correlations), three groups (post hoc),
a paired pre/post design, and small samples with ties (exact / permutation p-value branches).

    python3 validation/validate_stats.py --bin target/release/neeg4speed [--keep DIR]

Exit code 0 when every value agrees (relative tolerance 1e-6, absolute 1e-9).
"""
import argparse
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
import pandas as pd
from scipy import stats
from statsmodels.stats.multitest import multipletests
from statsmodels.stats.oneway import anova_oneway
import statsmodels.formula.api as smf

RTOL, ATOL = 1e-6, 1e-9
fails = []
checked = 0


def close(name, a, b, rtol=RTOL, atol=ATOL):
    global checked
    a, b = float(a), float(b)
    checked += 1
    if np.isnan(a) and np.isnan(b):
        return
    if not np.isclose(a, b, rtol=rtol, atol=atol):
        fails.append(f"{name}: neeg4speed={a!r} reference={b!r}")


def make_cohort(rng, groups, n_per, n_feat=12, ties=False, shift=0.8):
    rows, clin = [], []
    pid = 0
    for gi, (g, n) in enumerate(zip(groups, n_per)):
        for _ in range(n):
            pid += 1
            age = rng.normal(55, 12)
            sex = rng.choice(["F", "M"])
            r = {"project": "SYN", "stage": "W", "patient_id": f"P{pid:03d}", "status": "success"}
            for f in range(n_feat):
                base = rng.normal(0, 1) + (shift * gi if f % 3 == 0 else 0) + 0.02 * age
                if f % 4 == 1:
                    base = np.exp(base)  # skewed: rank-based branch
                if ties:
                    base = np.round(base, 0)
                fam = ["pswe", "hep", "hrv", "eeg"][f % 4]
                r[f"{fam}_feat{f}"] = base
            r["eeg_C3_alpha"] = rng.normal()  # per-channel: excluded by default
            rows.append(r)
            clin.append({"Patient ID": f"p{pid:03d}", "diagnosis": g, "age": round(age, 1), "sex": sex,
                         "score": rng.normal(20 + 3 * gi, 4)})
    return pd.DataFrame(rows), pd.DataFrame(clin)


def run(binary, feats, clin, workdir, extra):
    workdir.mkdir(parents=True, exist_ok=True)
    feats.to_csv(workdir / "features.csv", index=False)
    clin.to_csv(workdir / "clinical.csv", index=False)
    out = workdir / "out"
    cmd = [binary, "stats", "-f", str(workdir / "features.csv"), "-c", str(workdir / "clinical.csv"),
           "-g", "diagnosis", "-o", str(out)] + extra
    subprocess.run(cmd, check=True, capture_output=True)
    return out


def merged(feats, clin):
    c = clin.copy()
    c["patient_id"] = c["Patient ID"].str.upper()
    return feats.merge(c, on="patient_id")


def check_unpaired(tag, feats, clin, out, levels, covariates=(), correlate=()):
    fs = pd.read_csv(out / "feature_stats.csv").set_index("feature")
    m = merged(feats, clin)
    fcols = [c for c in feats.columns if c.split("_")[0] in ("pswe", "hep", "hrv", "eeg") and "_C3_" not in c]
    assert set(fs.index) == set(fcols), (tag, sorted(set(fs.index) ^ set(fcols)))
    p_primary = {}
    for f in fcols:
        g = [m.loc[m.diagnosis == l, f].dropna().to_numpy() for l in levels]
        row = fs.loc[f]
        sh = [stats.shapiro(x).pvalue for x in g]
        for l, v in zip(levels, sh):
            close(f"{tag}:{f}:shapiro_{l}", row[f"shapiro_p_{l}"], v, rtol=1e-4)
        close(f"{tag}:{f}:levene", row["levene_p"], stats.levene(*g, center="median").pvalue)
        if len(levels) == 2:
            case, ctrl = g[1], g[0]
            t = stats.ttest_ind(case, ctrl, equal_var=False)
            close(f"{tag}:{f}:welch_t", row["welch_t_stat"], t.statistic)
            close(f"{tag}:{f}:welch_p", row["welch_t_p"], t.pvalue)
            u = stats.mannwhitneyu(case, ctrl)
            close(f"{tag}:{f}:mwu_U", row["mann_whitney_u_stat"], u.statistic)
            close(f"{tag}:{f}:mwu_p", row["mann_whitney_u_p"], u.pvalue)
            n1, n2 = len(case), len(ctrl)
            sp = np.sqrt(((n1 - 1) * case.var(ddof=1) + (n2 - 1) * ctrl.var(ddof=1)) / (n1 + n2 - 2))
            gval = (1 - 3 / (4 * (n1 + n2) - 9)) * (case.mean() - ctrl.mean()) / sp
            close(f"{tag}:{f}:hedges_g", row["hedges_g"], gval)
            close(f"{tag}:{f}:rank_biserial", row["rank_biserial"], 2 * u.statistic / (n1 * n2) - 1)
            param = all(p > 0.05 for p in sh)
            p_primary[f] = t.pvalue if param else u.pvalue
        else:
            kw = stats.kruskal(*g)
            close(f"{tag}:{f}:kruskal_H", row["kruskal_wallis_h_stat"], kw.statistic)
            close(f"{tag}:{f}:kruskal_p", row["kruskal_wallis_h_p"], kw.pvalue)
            wa = anova_oneway(g, use_var="unequal")
            close(f"{tag}:{f}:welch_anova_F", row["welch_anova_stat"], wa.statistic)
            close(f"{tag}:{f}:welch_anova_p", row["welch_anova_p"], wa.pvalue)
            param = all(p > 0.05 for p in sh)
            p_primary[f] = wa.pvalue if param else kw.pvalue
        close(f"{tag}:{f}:primary_p", row["p"], p_primary[f])
        if covariates:
            d = m[[f, "diagnosis", *covariates]].dropna().rename(columns={f: "y"})
            d["diagnosis"] = pd.Categorical(d["diagnosis"], categories=levels)
            full = smf.ols("y ~ C(diagnosis) + " + " + ".join(covariates), d).fit()
            red = smf.ols("y ~ " + " + ".join(covariates), d).fit()
            fval, pval, _ = full.compare_f_test(red)
            close(f"{tag}:{f}:ancova_F", row["ancova_F"], fval)
            close(f"{tag}:{f}:ancova_p", row["ancova_p"], pval)
            if len(levels) == 2:
                name = f"C(diagnosis)[T.{levels[1]}]"
                close(f"{tag}:{f}:ancova_diff", row["ancova_adjusted_diff"], full.params[name])
                close(f"{tag}:{f}:ancova_ci_low", row["ancova_adjusted_diff_ci_low"], full.conf_int().loc[name, 0])
    names = list(p_primary)
    q = multipletests([p_primary[f] for f in names], method="fdr_bh")[1]
    h = multipletests([p_primary[f] for f in names], method="holm")[1]
    for f, qq, hh in zip(names, q, h):
        close(f"{tag}:{f}:q_fdr", fs.loc[f, "q_fdr"], qq)
        close(f"{tag}:{f}:p_holm", fs.loc[f, "p_holm"], hh)
    if correlate:
        cr = pd.read_csv(out / "correlations.csv")
        for var in correlate:
            sub = cr[cr.clinical_variable == var]
            ps = []
            for _, r in sub.iterrows():
                d = m[[r.feature, var]].dropna()
                s = stats.spearmanr(d[r.feature], d[var])
                close(f"{tag}:{r.feature}~{var}:rho", r.spearman_rho, s.statistic)
                close(f"{tag}:{r.feature}~{var}:p", r.p, s.pvalue)
                ps.append(s.pvalue)
            close(f"{tag}:{var}:q", sub.q_fdr.iloc[0], multipletests(ps, method="fdr_bh")[1][0])
    # Table 1: sex (categorical) and age
    t1 = pd.read_csv(out / "table1.csv")
    sex_p = t1.loc[t1.variable == "sex", "p"].iloc[0]
    tab = pd.crosstab(m.sex, m.diagnosis)[levels].to_numpy()
    test = t1.loc[t1.variable == "sex", "test"].iloc[0]
    ref = stats.fisher_exact(tab).pvalue if test == "Fisher exact" else stats.chi2_contingency(tab).pvalue
    close(f"{tag}:table1:sex", sex_p, ref)


def check_paired(tag, feats, clin, out):
    fs = pd.read_csv(out / "feature_stats.csv").set_index("feature")
    m = merged(feats, clin)
    for f in fs.index:
        pre = m[m.diagnosis == "pre"].set_index("subject")[f]
        post = m[m.diagnosis == "post"].set_index("subject")[f]
        s = sorted(set(pre.dropna().index) & set(post.dropna().index))
        a, b = post.loc[s].to_numpy(), pre.loc[s].to_numpy()
        t = stats.ttest_rel(a, b)
        close(f"{tag}:{f}:paired_t", fs.loc[f, "paired_t_stat"], t.statistic)
        close(f"{tag}:{f}:paired_p", fs.loc[f, "paired_t_p"], t.pvalue)
        w = stats.wilcoxon(a, b)
        close(f"{tag}:{f}:wilcoxon_W", fs.loc[f, "wilcoxon_signed_rank_stat"], w.statistic)
        close(f"{tag}:{f}:wilcoxon_p", fs.loc[f, "wilcoxon_signed_rank_p"], w.pvalue)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default="target/release/neeg4speed")
    ap.add_argument("--keep", type=Path)
    a = ap.parse_args()
    tmp = a.keep or Path(tempfile.mkdtemp())
    rng = np.random.default_rng(7)

    f2, c2 = make_cohort(rng, ["control", "patient"], [40, 35])
    out = run(a.bin, f2, c2, tmp / "two", ["--covariates", "age,sex", "--correlate", "score"])
    check_unpaired("two", f2, c2, out, ["control", "patient"], covariates=("age", "sex"), correlate=("score",))

    f3, c3 = make_cohort(rng, ["HC", "MCI", "AD"], [25, 22, 20])
    out = run(a.bin, f3, c3, tmp / "three", ["--groups", "HC,MCI,AD", "--covariates", "age"])
    check_unpaired("three", f3, c3, out, ["HC", "MCI", "AD"], covariates=("age",))
    ph = pd.read_csv(out / "posthoc.csv")
    m = merged(f3, c3)
    for _, r in ph.head(30).iterrows():
        x, y = m.loc[m.diagnosis == r.group_a, r.feature].dropna(), m.loc[m.diagnosis == r.group_b, r.feature].dropna()
        ref = stats.ttest_ind(x, y, equal_var=False).pvalue if r.test == "Welch t" else stats.mannwhitneyu(x, y).pvalue
        close(f"three:posthoc:{r.feature}:{r.group_a}-{r.group_b}", r.p, ref)

    fs, cs = make_cohort(rng, ["control", "patient"], [7, 6], n_feat=8, ties=True)
    out = run(a.bin, fs, cs, tmp / "small", [])
    check_unpaired("small_ties", fs, cs, out, ["control", "patient"])
    fs, cs = make_cohort(rng, ["control", "patient"], [6, 5], n_feat=8, ties=False)
    out = run(a.bin, fs, cs, tmp / "small_exact", [])
    check_unpaired("small_exact", fs, cs, out, ["control", "patient"])

    # paired pre / post (recordings are rows; subject links them)
    for n, ties in ((30, False), (12, True), (60, False)):
        fp, cp = make_cohort(rng, ["pre", "post"], [n, n], n_feat=8, ties=ties, shift=0.5)
        cp["subject"] = [f"S{i % n:03d}" for i in range(2 * n)]
        out = run(a.bin, fp, cp, tmp / f"paired{n}", ["--pair-by", "subject", "--groups", "pre,post"])
        check_paired(f"paired{n}{'_ties' if ties else ''}", fp, cp, out)

    print(json.dumps({"values_checked": checked, "mismatches": len(fails)}))
    for f in fails[:40]:
        print("  MISMATCH", f)
    if not a.keep:
        shutil.rmtree(tmp, ignore_errors=True)
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
