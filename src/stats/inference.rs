//! Statistical tests, written to reproduce `scipy.stats` (1.15) value for value where scipy has
//! the test (Welch t, Mann-Whitney U, Wilcoxon signed-rank, paired t, Kruskal-Wallis, Levene,
//! Shapiro-Wilk, Spearman, chi-square, Fisher exact) and `statsmodels` otherwise (Welch ANOVA,
//! OLS / ANCOVA, Benjamini-Hochberg, Holm). `validation/validate_stats.py` checks every function
//! against those references.

use statrs::distribution::{ChiSquared, ContinuousCDF, FisherSnedecor, Normal, StudentsT};

pub fn mean(x: &[f64]) -> f64 {
    if x.is_empty() {
        return f64::NAN;
    }
    x.iter().sum::<f64>() / x.len() as f64
}

/// Sample variance (ddof = 1).
pub fn var(x: &[f64]) -> f64 {
    let n = x.len();
    if n < 2 {
        return f64::NAN;
    }
    let m = mean(x);
    x.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / (n - 1) as f64
}

pub fn sd(x: &[f64]) -> f64 {
    var(x).sqrt()
}

/// numpy `percentile(x, q)` with linear interpolation.
pub fn quantile(x: &[f64], q: f64) -> f64 {
    if x.is_empty() {
        return f64::NAN;
    }
    let mut s = x.to_vec();
    s.sort_by(f64::total_cmp);
    let pos = q * (s.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    s[lo] + (s[hi] - s[lo]) * (pos - lo as f64)
}

pub fn median(x: &[f64]) -> f64 {
    quantile(x, 0.5)
}

pub fn t_sf(t: f64, df: f64) -> f64 {
    if !t.is_finite() || !df.is_finite() || df <= 0.0 {
        return if t == f64::INFINITY { 0.0 } else { f64::NAN };
    }
    StudentsT::new(0.0, 1.0, df).map(|d| d.sf(t)).unwrap_or(f64::NAN)
}

pub fn t_ppf(p: f64, df: f64) -> f64 {
    StudentsT::new(0.0, 1.0, df).map(|d| d.inverse_cdf(p)).unwrap_or(f64::NAN)
}

pub fn f_sf(f: f64, d1: f64, d2: f64) -> f64 {
    if !f.is_finite() || d1 <= 0.0 || d2 <= 0.0 {
        return f64::NAN;
    }
    if f <= 0.0 {
        return 1.0;
    }
    FisherSnedecor::new(d1, d2).map(|d| d.sf(f)).unwrap_or(f64::NAN)
}

pub fn chi2_sf(x: f64, k: f64) -> f64 {
    if !x.is_finite() || k <= 0.0 {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 1.0;
    }
    ChiSquared::new(k).map(|d| d.sf(x)).unwrap_or(f64::NAN)
}

pub fn norm_sf(z: f64) -> f64 {
    Normal::new(0.0, 1.0).unwrap().sf(z)
}

pub fn norm_ppf(p: f64) -> f64 {
    Normal::new(0.0, 1.0).unwrap().inverse_cdf(p)
}

/// Average ranks (1-based) and the tie term sum(t^3 - t).
pub fn rankdata(x: &[f64]) -> (Vec<f64>, f64) {
    let n = x.len();
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let mut r = vec![0.0; n];
    let mut ties = 0.0;
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j + 1 < n && x[idx[j + 1]] == x[idx[i]] {
            j += 1;
        }
        let avg = (i + j) as f64 / 2.0 + 1.0;
        for k in i..=j {
            r[idx[k]] = avg;
        }
        let t = (j - i + 1) as f64;
        ties += t * t * t - t;
        i = j + 1;
    }
    (r, ties)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TestResult {
    pub stat: f64,
    pub df1: f64,
    pub df2: f64,
    pub p: f64,
}

impl TestResult {
    fn nan() -> Self {
        TestResult { stat: f64::NAN, df1: f64::NAN, df2: f64::NAN, p: f64::NAN }
    }
}

/// `scipy.stats.ttest_ind(a, b, equal_var=False)`.
pub fn welch_t(a: &[f64], b: &[f64]) -> TestResult {
    let (n1, n2) = (a.len() as f64, b.len() as f64);
    if n1 < 2.0 || n2 < 2.0 {
        return TestResult::nan();
    }
    let (v1, v2) = (var(a) / n1, var(b) / n2);
    let se = (v1 + v2).sqrt();
    let t = (mean(a) - mean(b)) / se;
    let df = (v1 + v2).powi(2) / (v1 * v1 / (n1 - 1.0) + v2 * v2 / (n2 - 1.0));
    TestResult { stat: t, df1: df, df2: f64::NAN, p: (2.0 * t_sf(t.abs(), df)).min(1.0) }
}

/// `scipy.stats.ttest_rel(a, b)` (differences a - b).
pub fn paired_t(a: &[f64], b: &[f64]) -> TestResult {
    let d: Vec<f64> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    let n = d.len() as f64;
    if n < 2.0 {
        return TestResult::nan();
    }
    let t = mean(&d) / (var(&d) / n).sqrt();
    let df = n - 1.0;
    TestResult { stat: t, df1: df, df2: f64::NAN, p: (2.0 * t_sf(t.abs(), df)).min(1.0) }
}

/// Count of ways to obtain each U for sample sizes (m, n) without ties (Mann-Whitney null).
fn mwu_counts(m: usize, n: usize) -> Vec<f64> {
    // coefficients of the Gaussian binomial [m+n choose m]_q via the recursion over items
    // f(m, n) = f(m-1, n) shifted by n + f(m, n-1)
    let maxu = m * n;
    let mut table = vec![vec![vec![0.0f64; 1]; n + 1]; m + 1];
    for i in 0..=m {
        for j in 0..=n {
            if i == 0 || j == 0 {
                table[i][j] = vec![1.0];
                continue;
            }
            let mut v = vec![0.0; i * j + 1];
            for (u, c) in table[i - 1][j].iter().enumerate() {
                v[u + j] += c;
            }
            for (u, c) in table[i][j - 1].iter().enumerate() {
                v[u] += c;
            }
            table[i][j] = v;
        }
    }
    let mut out = table[m][n].clone();
    out.resize(maxu + 1, 0.0);
    out
}

/// `scipy.stats.mannwhitneyu(a, b)` (two-sided, method 'auto', continuity correction).
/// `stat` is U of `a`.
pub fn mann_whitney(a: &[f64], b: &[f64]) -> TestResult {
    let (n1, n2) = (a.len(), b.len());
    if n1 == 0 || n2 == 0 {
        return TestResult::nan();
    }
    let all: Vec<f64> = a.iter().chain(b).copied().collect();
    let (r, tie_term) = rankdata(&all);
    let r1: f64 = r[..n1].iter().sum();
    let u1 = r1 - (n1 * (n1 + 1)) as f64 / 2.0;
    let u2 = (n1 * n2) as f64 - u1;
    let u = u1.max(u2);
    let ties = tie_term > 0.0;
    let p = if (n1 > 8 && n2 > 8) || ties {
        let n = (n1 + n2) as f64;
        let mu = (n1 * n2) as f64 / 2.0;
        let s = ((n1 * n2) as f64 / 12.0 * ((n + 1.0) - tie_term / (n * (n - 1.0)))).sqrt();
        let z = (u - mu - 0.5) / s;
        2.0 * norm_sf(z)
    } else {
        let (m, n) = (n1.min(n2), n1.max(n2));
        let c = mwu_counts(m, n);
        let tot: f64 = c.iter().sum();
        let k = u as usize;
        2.0 * c[k..].iter().sum::<f64>() / tot
    };
    TestResult { stat: u1, df1: f64::NAN, df2: f64::NAN, p: p.clamp(0.0, 1.0) }
}

/// `scipy.stats.wilcoxon(a, b)` (d = a - b, zero_method 'wilcox', no correction, method 'auto').
/// `stat` is min(R+, R-).
pub fn wilcoxon(a: &[f64], b: &[f64]) -> TestResult {
    let d_all: Vec<f64> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    let n_zero = d_all.iter().filter(|&&v| v == 0.0).count();
    let d: Vec<f64> = d_all.iter().copied().filter(|&v| v != 0.0).collect();
    let count = d.len();
    if count == 0 {
        return TestResult::nan();
    }
    let absd: Vec<f64> = d.iter().map(|v| v.abs()).collect();
    let (r, tie_term) = rankdata(&absd);
    let r_plus: f64 = d.iter().zip(&r).filter(|(v, _)| **v > 0.0).map(|(_, r)| r).sum();
    let r_minus: f64 = d.iter().zip(&r).filter(|(v, _)| **v < 0.0).map(|(_, r)| r).sum();
    let has_ties = tie_term > 0.0;
    let nf = count as f64;
    let asymptotic = |rp: f64| {
        let mn = nf * (nf + 1.0) / 4.0;
        let se = ((nf * (nf + 1.0) * (2.0 * nf + 1.0) - tie_term / 2.0) / 24.0).sqrt();
        let z = (rp - mn) / se;
        2.0 * norm_sf(z.abs())
    };
    let p = if d_all.len() > 50 {
        asymptotic(r_plus)
    } else if !(has_ties || n_zero > 0) {
        // exact null distribution of R+ for `count` distinct ranks
        let maxs = count * (count + 1) / 2;
        let mut c = vec![0.0f64; maxs + 1];
        c[0] = 1.0;
        for k in 1..=count {
            for s in (k..=maxs).rev() {
                c[s] += c[s - k];
            }
        }
        let tot: f64 = c.iter().sum();
        let sf = |x: f64| c[(x.floor().max(0.0) as usize).min(maxs)..].iter().sum::<f64>() / tot;
        let cdf = |x: f64| c[..=(x.ceil() as usize).min(maxs)].iter().sum::<f64>() / tot;
        (2.0 * sf(r_plus).min(cdf(r_plus))).clamp(0.0, 1.0)
    } else if d_all.len() <= 13 {
        // scipy: exact permutation test over all 2^n sign flips of d (zeros included, ranked as NaN)
        let n = d_all.len();
        let ranks_full: Vec<f64> = {
            let mut v = vec![0.0; n];
            let mut j = 0;
            for i in 0..n {
                if d_all[i] != 0.0 {
                    v[i] = r[j];
                    j += 1;
                }
            }
            v
        };
        let obs = r_plus;
        let mut null = Vec::with_capacity(1 << n);
        for mask in 0u32..(1u32 << n) {
            let mut s = 0.0;
            for i in 0..n {
                let sign_pos = (d_all[i] > 0.0) != ((mask >> i) & 1 == 1);
                if d_all[i] != 0.0 && sign_pos {
                    s += ranks_full[i];
                }
            }
            null.push(s);
        }
        let eps = 1e-14 * obs.abs().max(1.0);
        let tot = null.len() as f64;
        let pl = null.iter().filter(|&&v| v <= obs + eps).count() as f64 / tot;
        let pg = null.iter().filter(|&&v| v >= obs - eps).count() as f64 / tot;
        (2.0 * pl.min(pg)).min(1.0)
    } else {
        asymptotic(r_plus)
    };
    TestResult { stat: r_plus.min(r_minus), df1: f64::NAN, df2: f64::NAN, p }
}

/// `scipy.stats.kruskal(*groups)` (tie-corrected H, chi-square p).
pub fn kruskal(groups: &[Vec<f64>]) -> TestResult {
    let k = groups.len();
    let all: Vec<f64> = groups.iter().flatten().copied().collect();
    let n = all.len() as f64;
    if k < 2 || n < 2.0 {
        return TestResult::nan();
    }
    let (r, tie_term) = rankdata(&all);
    let mut off = 0;
    let mut h = 0.0;
    for g in groups {
        let s: f64 = r[off..off + g.len()].iter().sum();
        h += s * s / g.len() as f64;
        off += g.len();
    }
    h = 12.0 / (n * (n + 1.0)) * h - 3.0 * (n + 1.0);
    let c = 1.0 - tie_term / (n * n * n - n);
    h /= c;
    let df = (k - 1) as f64;
    TestResult { stat: h, df1: df, df2: f64::NAN, p: chi2_sf(h, df) }
}

/// Classic one-way ANOVA (`scipy.stats.f_oneway`), plus eta^2 and omega^2.
pub fn anova(groups: &[Vec<f64>]) -> (TestResult, f64, f64) {
    let k = groups.len() as f64;
    let all: Vec<f64> = groups.iter().flatten().copied().collect();
    let n = all.len() as f64;
    if k < 2.0 || n <= k {
        return (TestResult::nan(), f64::NAN, f64::NAN);
    }
    let gm = mean(&all);
    let ssb: f64 = groups.iter().map(|g| g.len() as f64 * (mean(g) - gm).powi(2)).sum();
    let ssw: f64 = groups.iter().map(|g| {
        let m = mean(g);
        g.iter().map(|v| (v - m).powi(2)).sum::<f64>()
    }).sum();
    let (d1, d2) = (k - 1.0, n - k);
    let msw = ssw / d2;
    let f = (ssb / d1) / msw;
    let sst = ssb + ssw;
    (TestResult { stat: f, df1: d1, df2: d2, p: f_sf(f, d1, d2) }, ssb / sst, (ssb - d1 * msw) / (sst + msw))
}

/// Welch's heteroscedastic one-way ANOVA (`statsmodels anova_oneway(use_var='unequal')`).
pub fn welch_anova(groups: &[Vec<f64>]) -> TestResult {
    let k = groups.len() as f64;
    if k < 2.0 || groups.iter().any(|g| g.len() < 2) {
        return TestResult::nan();
    }
    let w: Vec<f64> = groups.iter().map(|g| g.len() as f64 / var(g)).collect();
    let sw: f64 = w.iter().sum();
    let m: Vec<f64> = groups.iter().map(|g| mean(g)).collect();
    let xw: f64 = w.iter().zip(&m).map(|(a, b)| a * b).sum::<f64>() / sw;
    let a: f64 = w.iter().zip(&m).map(|(wi, mi)| wi * (mi - xw).powi(2)).sum::<f64>() / (k - 1.0);
    let tmp: f64 = groups.iter().zip(&w).map(|(g, wi)| (1.0 - wi / sw).powi(2) / (g.len() as f64 - 1.0)).sum();
    let b = 1.0 + 2.0 * (k - 2.0) / (k * k - 1.0) * tmp;
    let f = a / b;
    let d2 = (k * k - 1.0) / (3.0 * tmp);
    TestResult { stat: f, df1: k - 1.0, df2: d2, p: f_sf(f, k - 1.0, d2) }
}

/// `scipy.stats.levene(*groups, center='median')` (Brown-Forsythe).
pub fn levene(groups: &[Vec<f64>]) -> TestResult {
    let z: Vec<Vec<f64>> = groups.iter().map(|g| {
        let md = median(g);
        g.iter().map(|v| (v - md).abs()).collect()
    }).collect();
    anova(&z).0
}

fn poly(c: &[f64], x: f64) -> f64 {
    let mut r = 0.0;
    for &ci in c.iter().rev() {
        r = r * x + ci;
    }
    r
}

/// Shapiro-Wilk W and p (Royston 1995, AS R94; the algorithm of `scipy.stats.shapiro`).
pub fn shapiro(x: &[f64]) -> TestResult {
    let n = x.len();
    if n < 3 {
        return TestResult::nan();
    }
    let mut s = x.to_vec();
    s.sort_by(f64::total_cmp);
    let range = s[n - 1] - s[0];
    if range < 1e-19 * s[n - 1].abs().max(1.0) {
        return TestResult { stat: 1.0, df1: f64::NAN, df2: f64::NAN, p: 1.0 };
    }
    let an = n as f64;
    let nn2 = n / 2;
    let mut a = vec![0.0; nn2];
    if n == 3 {
        a[0] = 0.5f64.sqrt();
    } else {
        let c1 = [0.0, 0.221157, -0.147981, -2.071190, 4.434685, -2.706056];
        let c2 = [0.0, 0.042981, -0.293762, -1.752461, 5.682633, -3.582633];
        let an25 = an + 0.25;
        let m: Vec<f64> = (1..=nn2).map(|i| norm_ppf((i as f64 - 0.375) / an25)).collect();
        let summ2 = 2.0 * m.iter().map(|v| v * v).sum::<f64>();
        let ssumm2 = summ2.sqrt();
        let rsn = 1.0 / an.sqrt();
        let a1 = poly(&c1, rsn) - m[0] / ssumm2;
        let (i1, fac) = if n > 5 {
            let a2 = -m[1] / ssumm2 + poly(&c2, rsn);
            a[1] = a2;
            (3, ((summ2 - 2.0 * m[0] * m[0] - 2.0 * m[1] * m[1]) / (1.0 - 2.0 * a1 * a1 - 2.0 * a2 * a2)).sqrt())
        } else {
            (2, ((summ2 - 2.0 * m[0] * m[0]) / (1.0 - 2.0 * a1 * a1)).sqrt())
        };
        a[0] = a1;
        for i in i1..=nn2 {
            a[i - 1] = -m[i - 1] / fac;
        }
    }
    let mu = mean(&s);
    let ssq: f64 = s.iter().map(|v| (v - mu).powi(2)).sum();
    let num: f64 = (0..nn2).map(|i| a[i] * (s[n - 1 - i] - s[i])).sum();
    let w = (num * num / ssq).min(1.0);
    let w1 = 1.0 - w;
    if n == 3 {
        let p = (1.909_859_317_102_74 * (w.sqrt().asin() - 1.047_197_551_196_6)).max(0.0);
        return TestResult { stat: w, df1: f64::NAN, df2: f64::NAN, p };
    }
    let y = w1.ln();
    let xx = an.ln();
    let (yv, m, sdv) = if n <= 11 {
        let gamma = poly(&[-2.273, 0.459], an);
        if y >= gamma {
            return TestResult { stat: w, df1: f64::NAN, df2: f64::NAN, p: 1e-99 };
        }
        (-(gamma - y).ln(), poly(&[0.544, -0.39978, 0.025054, -6.714e-4], an), poly(&[1.3822, -0.77857, 0.062767, -0.0020322], an).exp())
    } else {
        (y, poly(&[-1.5861, -0.31082, -0.083751, 0.0038915], xx), poly(&[-0.4803, -0.082676, 0.0030302], xx).exp())
    };
    TestResult { stat: w, df1: f64::NAN, df2: f64::NAN, p: norm_sf((yv - m) / sdv) }
}

/// `scipy.stats.spearmanr(x, y)`: rho and the two-sided t-approximation p.
pub fn spearman(x: &[f64], y: &[f64]) -> TestResult {
    let n = x.len();
    if n < 3 {
        return TestResult::nan();
    }
    let (rx, _) = rankdata(x);
    let (ry, _) = rankdata(y);
    let r = pearson_r(&rx, &ry);
    let df = n as f64 - 2.0;
    let p = if r.abs() >= 1.0 { 0.0 } else {
        let t = r * (df / ((1.0 + r) * (1.0 - r))).sqrt();
        2.0 * t_sf(t.abs(), df)
    };
    TestResult { stat: r, df1: df, df2: f64::NAN, p }
}

pub fn pearson_r(x: &[f64], y: &[f64]) -> f64 {
    let (mx, my) = (mean(x), mean(y));
    let mut sxy = 0.0;
    let mut sxx = 0.0;
    let mut syy = 0.0;
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx) * (a - mx);
        syy += (b - my) * (b - my);
    }
    (sxy / (sxx * syy).sqrt()).clamp(-1.0, 1.0)
}

/// `scipy.stats.chi2_contingency(table)` (Yates correction when dof == 1).
pub fn chi2_contingency(t: &[Vec<f64>]) -> TestResult {
    let r = t.len();
    let c = if r > 0 { t[0].len() } else { 0 };
    let tot: f64 = t.iter().flatten().sum();
    if r < 2 || c < 2 || tot <= 0.0 {
        return TestResult::nan();
    }
    let rs: Vec<f64> = t.iter().map(|row| row.iter().sum()).collect();
    let cs: Vec<f64> = (0..c).map(|j| t.iter().map(|row| row[j]).sum()).collect();
    if rs.iter().chain(&cs).any(|&v| v == 0.0) {
        return TestResult::nan();
    }
    let dof = ((r - 1) * (c - 1)) as f64;
    let mut chi = 0.0;
    for i in 0..r {
        for j in 0..c {
            let e = rs[i] * cs[j] / tot;
            let mut o = t[i][j];
            if dof == 1.0 {
                let diff = e - o;
                o += diff.abs().min(0.5) * diff.signum();
            }
            chi += (o - e).powi(2) / e;
        }
    }
    TestResult { stat: chi, df1: dof, df2: f64::NAN, p: chi2_sf(chi, dof) }
}

fn ln_choose(n: f64, k: f64) -> f64 {
    statrs::function::gamma::ln_gamma(n + 1.0) - statrs::function::gamma::ln_gamma(k + 1.0) - statrs::function::gamma::ln_gamma(n - k + 1.0)
}

/// `scipy.stats.fisher_exact([[a, b], [c, d]])` two-sided p; `stat` = odds ratio.
pub fn fisher_exact(a: f64, b: f64, c: f64, d: f64) -> TestResult {
    let (r1, c1, n) = (a + b, a + c, a + b + c + d);
    let lo = (c1 - (n - r1)).max(0.0) as i64;
    let hi = r1.min(c1) as i64;
    let pmf = |x: f64| (ln_choose(r1, x) + ln_choose(n - r1, c1 - x) - ln_choose(n, c1)).exp();
    let p_obs = pmf(a);
    let mut p = 0.0;
    for x in lo..=hi {
        let px = pmf(x as f64);
        if px <= p_obs * (1.0 + 1e-7) {
            p += px;
        }
    }
    let or = if b * c == 0.0 { if a * d == 0.0 { f64::NAN } else { f64::INFINITY } } else { a * d / (b * c) };
    TestResult { stat: or, df1: f64::NAN, df2: f64::NAN, p: p.min(1.0) }
}

/// Hedges' g (a - b) with its large-sample 95 % CI.
pub fn hedges_g(a: &[f64], b: &[f64]) -> (f64, f64, f64) {
    let (n1, n2) = (a.len() as f64, b.len() as f64);
    if n1 < 2.0 || n2 < 2.0 {
        return (f64::NAN, f64::NAN, f64::NAN);
    }
    let sp = (((n1 - 1.0) * var(a) + (n2 - 1.0) * var(b)) / (n1 + n2 - 2.0)).sqrt();
    let d = (mean(a) - mean(b)) / sp;
    let j = 1.0 - 3.0 / (4.0 * (n1 + n2) - 9.0);
    let g = j * d;
    let se = ((n1 + n2) / (n1 * n2) + g * g / (2.0 * (n1 + n2))).sqrt();
    (g, g - 1.959_963_984_540_054 * se, g + 1.959_963_984_540_054 * se)
}

/// Benjamini-Hochberg q-values (`statsmodels multipletests(method='fdr_bh')`), NaN kept as NaN.
pub fn fdr_bh(p: &[f64]) -> Vec<f64> {
    let idx: Vec<usize> = (0..p.len()).filter(|&i| p[i].is_finite()).collect();
    let m = idx.len() as f64;
    let mut order = idx.clone();
    order.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let mut q = vec![f64::NAN; p.len()];
    let mut prev = 1.0f64;
    for (rank, &i) in order.iter().enumerate().rev() {
        let v = (p[i] * m / (rank + 1) as f64).min(prev).min(1.0);
        q[i] = v;
        prev = v;
    }
    q
}

/// Holm step-down adjusted p (`multipletests(method='holm')`).
pub fn holm(p: &[f64]) -> Vec<f64> {
    let idx: Vec<usize> = (0..p.len()).filter(|&i| p[i].is_finite()).collect();
    let m = idx.len();
    let mut order = idx.clone();
    order.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let mut q = vec![f64::NAN; p.len()];
    let mut run = 0.0f64;
    for (rank, &i) in order.iter().enumerate() {
        let v = ((m - rank) as f64 * p[i]).min(1.0);
        run = run.max(v);
        q[i] = run;
    }
    q
}

/// Ordinary least squares fit: coefficients, their standard errors, residual SS and residual df.
pub struct Ols {
    pub beta: Vec<f64>,
    pub se: Vec<f64>,
    pub rss: f64,
    pub df_resid: f64,
}

pub fn ols(x: &[Vec<f64>], y: &[f64]) -> Option<Ols> {
    let n = y.len();
    let p = x.first()?.len();
    if n <= p {
        return None;
    }
    let xm = nalgebra::DMatrix::from_fn(n, p, |i, j| x[i][j]);
    let yv = nalgebra::DVector::from_column_slice(y);
    let xtx = xm.transpose() * &xm;
    let inv = xtx.clone().try_inverse()?;
    // reject (near-)singular designs
    let cond = xtx.norm() * inv.norm();
    if !cond.is_finite() || cond > 1e14 {
        return None;
    }
    let beta = &inv * xm.transpose() * &yv;
    let res = &yv - &xm * &beta;
    let rss = res.dot(&res);
    let df = (n - p) as f64;
    let s2 = rss / df;
    let se = (0..p).map(|j| (inv[(j, j)] * s2).sqrt()).collect();
    Some(Ols { beta: beta.iter().copied().collect(), se, rss, df_resid: df })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fdr_matches_hand() {
        let q = fdr_bh(&[0.01, 0.04, 0.03, 0.2]);
        assert!((q[0] - 0.04).abs() < 1e-12 && (q[1] - 0.0533333333).abs() < 1e-9 && (q[2] - 0.0533333333).abs() < 1e-9 && (q[3] - 0.2).abs() < 1e-12);
    }

    #[test]
    fn mwu_exact_small() {
        // scipy.stats.mannwhitneyu([1,2,3],[4,5,6]) -> U=0, p=0.1
        let r = mann_whitney(&[1.0, 2.0, 3.0], &[4.0, 5.0, 6.0]);
        assert_eq!(r.stat, 0.0);
        assert!((r.p - 0.1).abs() < 1e-12);
    }

    #[test]
    fn shapiro_reference() {
        // scipy.stats.shapiro([2.1, 3.4, 1.9, 5.6, 4.4, 3.3, 2.8, 3.9, 4.1, 2.2]) = (0.9604..., 0.7903...)
        let r = shapiro(&[2.1, 3.4, 1.9, 5.6, 4.4, 3.3, 2.8, 3.9, 4.1, 2.2]);
        assert!((r.stat - 0.952_482_625_861_380_4).abs() < 1e-6 && (r.p - 0.697_917_025_109_075_5).abs() < 1e-5, "{:?}", r);
    }
}
