"""Render the benchmark figures (light + dark) from bench/benchmark.py's results.json.

usage: python bench/plot_benchmark.py WORK/results.json
Writes docs/img/{speed,accuracy}-{light,dark}.png and bench/results.md, and copies the
results (minus the raw value samples) to bench/results.json.
"""
import json, sys
from pathlib import Path

import numpy as np
import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "docs"))
from make_figures import THEMES, style, DPI, IMG  # noqa: E402

LABEL = {"light_sleep": "light sleep", "W": "wake", "N3": "N3", "R": "REM", "whole recording": "recording features"}


def name(w):
    return f"{w['project']} · {LABEL.get(w['stage'], w['stage'])}"


def sub(w):
    return f"{w['recordings']} rec · {w['hours']:.1f} h"


def fig_speed(res, mode):
    t = THEMES[mode]; style(t)
    W = res["workloads"]
    metrics = [("wall_s", "Wall time (s)", "faster"), ("cpu_s", "CPU time (s, all cores)", "less CPU"),
               ("peak_mib", "Peak memory (MiB)", "less RAM")]
    fig, axes = plt.subplots(1, 3, figsize=(13.5, 0.62 * len(W) + 1.9), dpi=DPI, sharey=True)
    y = np.arange(len(W))[::-1]
    h = 0.36
    for ax, (k, title, word) in zip(axes, metrics):
        P = np.array([w["python"][k] for w in W]); R = np.array([w["eeg4ai"][k] for w in W])
        ax.barh(y + h / 2 + 0.02, P, h, color=t["s2"], label="Python reference")
        ax.barh(y - h / 2 - 0.02, R, h, color=t["s1"], label="eeg4ai")
        xmax = max(P.max(), R.max())
        for yi, p, r in zip(y, P, R):
            ax.text(p + xmax * 0.015, yi + h / 2 + 0.02, f"{p:,.0f}" if p >= 100 else f"{p:.1f}", va="center", fontsize=9, color=t["text2"])
            ax.text(r + xmax * 0.015, yi - h / 2 - 0.02, (f"{r:,.0f}" if r >= 100 else f"{r:.1f}") + f"   {p / r:.1f}× {word}",
                    va="center", fontsize=9, color=t["text"], fontweight="bold")
        ax.set_xlim(0, xmax * 1.55)
        ax.set_title(title, fontsize=12)
        ax.grid(axis="y", visible=False); ax.tick_params(axis="y", length=0)
    axes[0].set_yticks(y, [f"{name(w)}\n{sub(w)}" for w in W], fontsize=10)
    axes[0].legend(loc="lower right", fontsize=9, bbox_to_anchor=(1.0, 1.08), ncol=2)
    m = res["machine"]
    fig.text(0.01, 0.01, f"Median of {res['repeats']} runs · same machine ({m['cores']} cores, {m['ram_gib']} GiB) · "
             "same work on both sides: staging → cleaning → HEP, or whole-recording cleaning → features",
             fontsize=8.5, color=t["text2"])
    fig.tight_layout(rect=(0, 0.04, 1, 1))
    fig.savefig(IMG / f"speed-{mode}.png"); plt.close(fig)


def fig_accuracy(res, mode):
    t = THEMES[mode]; style(t)
    pools = {}
    for w in res["workloads"]:
        for v in w["accuracy"]["values"]:
            a = pools.setdefault(v["output"], ([], []))
            a[0].extend(v["python"]); a[1].extend(v["eeg4ai"])
    order = [k for k in ("cleaned EEG", "HEP", "features") if k in pools]
    fig = plt.figure(figsize=(12.5, 8.4), dpi=DPI)
    gs = fig.add_gridspec(2, len(order), height_ratios=[1, 0.62], wspace=0.38, hspace=0.42)
    titles = {"cleaned EEG": ("Cleaned EEG samples", "µV", 1e6), "HEP": ("HEP waveforms", "µV", 1e6),
              "features": ("Recording features", "log₁₀ |value|", None)}
    for i, k in enumerate(order):
        ax = fig.add_subplot(gs[0, i])
        p, r = np.asarray(pools[k][0], float), np.asarray(pools[k][1], float)
        ok = np.isfinite(p) & np.isfinite(r)
        p, r = p[ok], r[ok]
        ttl, unit, sc = titles[k]
        if sc is None:
            nz = (p != 0) & (r != 0)
            p, r = np.log10(np.abs(p[nz])), np.log10(np.abs(r[nz]))
        else:
            p, r = p * sc, r * sc
        if len(p) > 4000:
            idx = np.random.default_rng(0).choice(len(p), 4000, replace=False); p, r = p[idx], r[idx]
        lo, hi = min(p.min(), r.min()), max(p.max(), r.max())
        pad = (hi - lo) * 0.05
        ax.plot([lo - pad, hi + pad], [lo - pad, hi + pad], color=t["grid"], lw=6, solid_capstyle="round", zorder=1)
        ax.scatter(p, r, s=9, color=t["s1"], alpha=0.55, lw=0, zorder=2)
        ax.set_xlim(lo - pad, hi + pad); ax.set_ylim(lo - pad, hi + pad); ax.set_aspect("equal")
        ax.set_title(ttl, fontsize=12)
        ax.set_xlabel(f"Python ({unit})", fontsize=10); ax.set_ylabel(f"eeg4ai ({unit})", fontsize=10)
        ax.locator_params(nbins=4)

    # max relative difference per output type, log scale, against float precision references
    ax = fig.add_subplot(gs[1, :])
    groups = {}
    for w in res["workloads"]:
        for c in w["accuracy"]["checks"]:
            if c.get("max_rel") is None or c["output"] == "R-peaks":
                continue
            groups.setdefault(c["output"], []).append(c["max_rel"])
    names = list(groups)
    floor = 1e-17
    eps64, eps32 = np.finfo(np.float64).eps, np.finfo(np.float32).eps
    ax.axvspan(floor, eps64 * 10, color=t["shade"], zorder=0)
    ax.axvline(eps64, color=t["text2"], lw=1, ls=(0, (3, 3)))
    ax.axvline(eps32, color=t["text2"], lw=1, ls=(0, (3, 3)))
    ax.text(eps64 * 1.3, len(names) - 0.45, "float64 machine ε", fontsize=9, color=t["text2"])
    ax.text(eps32 * 1.3, len(names) - 0.45, "float32 machine ε", fontsize=9, color=t["text2"])
    ax.text(floor * 1.4, -0.5, "round-off (≤ 10 ε)", fontsize=9, color=t["text2"])
    for j, n in enumerate(names):
        v = np.array(groups[n])
        exact = int((v == 0).sum())
        vv = np.maximum(v, floor * 1.5)
        ax.scatter(vv, np.full(len(vv), len(names) - 1 - j) + np.linspace(-0.12, 0.12, len(vv)), s=46,
                   color=t["s1"], edgecolor=t["bg"], lw=1.5, zorder=3)
        lbl = f"worst {v.max():.0e}" if v.max() > 0 else "difference 0 (identical)"
        if exact and v.max() > 0:
            lbl += f" · {exact}/{len(v)} bit-identical"
        ax.text(4e-6, len(names) - 1 - j, lbl, va="center", fontsize=10, color=t["text"], fontweight="bold")
    ax.set_xscale("log"); ax.set_xlim(floor, 1e-1)
    ax.set_yticks(range(len(names))[::-1], names, fontsize=10); ax.tick_params(axis="y", length=0)
    ax.set_ylim(-0.7, len(names) - 0.2)
    ax.grid(axis="y", visible=False)
    ax.set_xlabel("max relative difference vs Python (bit-identical plotted at the left edge)", fontsize=9.5)
    ax.set_title("Worst difference per output and subject, all workloads", fontsize=12)
    n = sum(w["accuracy"]["summary"]["values_compared"] for w in res["workloads"])
    fig.suptitle(f"eeg4ai vs Python on {n:,} output values: every point on the identity line", x=0.01, ha="left",
                 fontsize=13, fontweight="bold", y=0.99)
    fig.subplots_adjust(left=0.15, right=0.98, top=0.9, bottom=0.08)
    fig.savefig(IMG / f"accuracy-{mode}.png"); plt.close(fig)


def table(res):
    sys.path.insert(0, str(HERE))
    from benchmark import markdown
    m = res["machine"]
    lines = [f"Measured {res['date']} on {m['cpu']}, {m['cores']} cores, {m['ram_gib']} GiB RAM, {m['os']}.",
             f"Python {m['python']} with {m['python_packages']}; {m['eeg4ai']}. Median of {res['repeats']} runs.", "",
             markdown(res), ""]
    pw = sum(w["python"]["wall_s"] for w in res["workloads"]); rw = sum(w["eeg4ai"]["wall_s"] for w in res["workloads"])
    pc = sum(w["python"]["cpu_s"] for w in res["workloads"]); rc = sum(w["eeg4ai"]["cpu_s"] for w in res["workloads"])
    r1 = sum(w["eeg4ai_1thread"]["wall_s"] for w in res["workloads"])
    pcomp = [w["python"].get("compute_s") for w in res["workloads"]]
    lines += [f"All workloads: Python {pw:.0f} s wall / {pc:.0f} s CPU; eeg4ai {rw:.0f} s wall / {rc:.0f} s CPU "
              f"(**{pw / rw:.1f}× faster, {pc / rc:.1f}× less CPU**). eeg4ai on one thread: {r1:.0f} s ({pw / r1:.1f}× faster).", ""]
    if all(x is not None for x in pcomp):
        lines += [f"Python time inside the pipeline only (interpreter start-up and imports excluded): {sum(pcomp):.0f} s "
                  f"→ eeg4ai is still {sum(pcomp) / rw:.1f}× faster.", ""]
    full = [w for w in res["workloads"] if "eeg4ai_full" in w]
    if full:
        lines += ["Full default eeg4ai run (patient-specific CFAR, ~500 research features, HRV, brain-heart coupling, "
                  "figures, dashboard, CSV) vs the Python reference doing only staging, cleaning and HEP:", "",
                  "| workload | Python (less work) | eeg4ai full |", "|---|---:|---:|"]
        lines += [f"| {name(w)} | {w['python']['wall_s']:.1f} s | {w['eeg4ai_full']['wall_s']:.1f} s ({w['python']['wall_s'] / w['eeg4ai_full']['wall_s']:.1f}× faster) |" for w in full]
    return "\n".join(lines) + "\n"


def readme_block(res):
    """The README benchmark table and bullet points, from the results."""
    W = res["workloads"]
    gib = lambda m: f"{m / 1024:.1f}"
    rows = ["| workload (synthetic PSG) | Python | eeg4ai | faster | CPU time | peak memory (GiB) | worst difference |",
            "|---|---:|---:|---:|---:|---:|---:|"]
    for w in W:
        p, r, a = w["python"], w["eeg4ai"], w["accuracy"]["summary"]["worst_max_rel"]
        rows.append(f"| {name(w)} ({sub(w)}) | {p['wall_s']:.1f} s | {r['wall_s']:.1f} s | **{p['wall_s'] / r['wall_s']:.1f}×** | "
                    f"{p['cpu_s']:.0f} → {r['cpu_s']:.0f} s | {gib(p['peak_mib'])} → {gib(r['peak_mib'])} | {'0' if a == 0 else f'{a:.1e}'} |")
    pw, rw = sum(w["python"]["wall_s"] for w in W), sum(w["eeg4ai"]["wall_s"] for w in W)
    pc, rc = sum(w["python"]["cpu_s"] for w in W), sum(w["eeg4ai"]["cpu_s"] for w in W)
    rows.append(f"| **total** | **{pw:.0f} s** | **{rw:.0f} s** | **{pw / rw:.1f}×** | **{pc:.0f} → {rc:.0f} s ({pc / rc:.1f}×)** | | |")
    st = [w for w in W if w["workload"] == "run"]
    bul = []
    comp = [w["python"].get("compute_s") for w in W]
    if all(c is not None for c in comp):
        bul.append(f"- **Leaving out Python's start-up** (interpreter and imports), eeg4ai is still **{sum(comp) / rw:.1f}× faster**.")
    r1 = [w["eeg4ai_1thread"] for w in W]
    bul.append(f"- **On a single thread** eeg4ai is still {pw / sum(r['wall_s'] for r in r1):.1f}× faster and uses "
               f"{pc / sum(r['cpu_s'] for r in r1):.1f}× less CPU time, at {min(r['peak_mib'] for r in r1) / 1024:.1f}–"
               f"{max(r['peak_mib'] for r in r1) / 1024:.1f} GiB peak memory.")
    full = [w for w in st if "eeg4ai_full" in w]
    if full:
        sp = [w["python"]["wall_s"] / w["eeg4ai_full"]["wall_s"] for w in full]
        bul.append(f"- **With everything switched on,** eeg4ai is still {min(sp):.1f}–{max(sp):.1f}× faster than Python doing only "
                   "staging, cleaning and HEP. Everything means patient-specific CFAR, about 500 research features, HRV, "
                   "brain–heart coupling, figures, the dashboard and CSV.")
    if st:
        h = sum(w["hours"] for w in st)
        ph, rh = sum(w["python"]["wall_s"] for w in st) / h, sum(w["eeg4ai"]["wall_s"] for w in st) / h
        bul.append(f"- **At study scale:** extrapolating the measured per-hour rates linearly, sleep-stage processing of 1,000 "
                   f"overnight (8 h) recordings on one {res['machine']['cores']}-core machine takes about {ph * 8000 / 3600:.0f} hours "
                   f"in Python and about {rh * 8000 / 3600:.0f} hours in eeg4ai.")
    return "\n".join(rows) + "\n\n" + "\n".join(bul) + "\n"


def update_readme(res):
    p = HERE.parent / "README.md"
    s = p.read_text()
    a, b = s.index("<!-- bench:start -->"), s.index("<!-- bench:end -->")
    p.write_text(s[: a + len("<!-- bench:start -->")] + "\n" + readme_block(res) + s[b:])


def main():
    res = json.load(open(sys.argv[1]))
    for mode in ("light", "dark"):
        fig_speed(res, mode); fig_accuracy(res, mode)
    (HERE / "results.md").write_text(table(res))
    update_readme(res)
    slim = json.loads(json.dumps(res))
    for w in slim["workloads"]:
        w["accuracy"].pop("values", None)
    (HERE / "results.json").write_text(json.dumps(slim, indent=1))
    print((HERE / "results.md").read_text())


if __name__ == "__main__":
    main()
