"""Render the scaling figures (light + dark) from bench/scaling.py's scaling.json.

usage: python bench/plot_scaling.py WORK/scaling.json
Writes docs/img/{scaling,stages,threads}-{light,dark}.png, bench/scaling.md and bench/scaling.json.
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

STAGES = ["read + filter + resample", "sleep staging", "cleaning (PyPREP + AutoReject)", "HEP (R-peaks + averaging)"]


def series(t):
    return {"python": ("Python reference", t["s2"], "-", "o"),
            "neeg4speed": ("nEEG4speed", t["s1"], "-", "o"),
            "neeg4speed_exact": ("nEEG4speed --exact", t["s1"], (0, (4, 2)), "s"),
            "neeg4speed_1thread": ("nEEG4speed, 1 thread", t["s3"], "-", "^")}


def xs(d):
    return sorted(d, key=float)


def fig_scaling(res, mode):
    """Time, peak memory and speed-up against recording length."""
    t = THEMES[mode]; style(t); S = series(t)
    H = res["hours"]; hs = xs(H); x = [float(h) for h in hs]
    fig, axes = plt.subplots(1, 3, figsize=(14, 4.6), dpi=DPI)
    ax = axes[0]
    for k, (lbl, c, ls, mk) in S.items():
        y = [H[h][k]["wall_s"] for h in hs if k in H[h]]
        ax.plot(x[:len(y)], y, color=c, ls=ls, marker=mk, lw=2, ms=7, label=lbl, mec=t["bg"], mew=1.5)
        ax.annotate(f"{y[-1]:.0f} s", (x[len(y) - 1], y[-1]), xytext=(8, 0), textcoords="offset points",
                    va="center", fontsize=10, color=t["text"])
    ax.set_title("Wall time vs recording length")
    ax.set_xlabel("recording length (hours, 19 EEG channels, 512 Hz)"); ax.set_ylabel("seconds")
    ax.set_ylim(0); ax.set_xlim(0, max(x) * 1.18); ax.set_xticks(x)
    ax.legend(fontsize=9.5, loc="upper left")

    ax = axes[1]
    for k in ("python", "neeg4speed", "neeg4speed_1thread"):
        lbl, c, ls, mk = S[k]
        y = [H[h][k]["peak_mib"] / 1024 for h in hs if k in H[h]]
        ax.plot(x[:len(y)], y, color=c, ls=ls, marker=mk, lw=2, ms=7, label=lbl, mec=t["bg"], mew=1.5)
        ax.annotate(f"{y[-1]:.1f} GiB", (x[len(y) - 1], y[-1]), xytext=(8, 0), textcoords="offset points",
                    va="center", fontsize=10, color=t["text"])
    ax.set_title("Peak memory vs recording length")
    ax.set_xlabel("recording length (hours)"); ax.set_ylabel("GiB")
    ax.set_ylim(0); ax.set_xlim(0, max(x) * 1.22); ax.set_xticks(x)

    ax = axes[2]
    w = 0.38
    sp = [H[h]["python"]["wall_s"] / H[h]["neeg4speed"]["wall_s"] for h in hs]
    se = [H[h]["python"]["wall_s"] / H[h]["neeg4speed_exact"]["wall_s"] for h in hs]
    i = np.arange(len(hs))
    ax.bar(i - w / 2, sp, w * 0.94, color=t["s1"], label="nEEG4speed")
    ax.bar(i + w / 2, se, w * 0.94, color=t["faint"], label="nEEG4speed --exact")
    for j in i:
        ax.text(j - w / 2, sp[j] + max(sp) * 0.015, f"{sp[j]:.1f}×", ha="center", va="bottom", fontsize=10, fontweight="bold", color=t["text"])
        ax.text(j + w / 2, se[j], f"{se[j]:.1f}×", ha="center", va="bottom", fontsize=9, color=t["text2"])
    ax.set_xticks(i, [f"{h} h" for h in hs]); ax.tick_params(axis="x", length=0)
    ax.set_title("Speed-up over Python"); ax.set_ylabel("× faster"); ax.grid(axis="x", visible=False)
    ax.set_ylim(0, max(sp) * 1.38); ax.legend(fontsize=9.5, loc="upper center", ncol=2)
    fig.tight_layout(w_pad=2.5)
    fig.savefig(IMG / f"scaling-{mode}.png"); plt.close(fig)


def fig_stages(res, mode):
    """Per-stage time, Python vs nEEG4speed, on the longest recording (one bar pair per stage, like a per-query chart)."""
    t = THEMES[mode]; style(t)
    H = res["hours"]; h = xs(H)[-1]
    py, rs = H[h]["python"]["stage_times"], H[h]["neeg4speed"]["stage_times"]
    other_py = H[h]["python"]["wall_s"] - sum(py.get(s, 0) for s in STAGES)
    other_rs = H[h]["neeg4speed"]["wall_s"] - sum(rs.get(s, 0) for s in STAGES)
    names = STAGES + ["start-up, I/O and the rest"]
    pv = [py.get(s, 0) for s in STAGES] + [other_py]
    rv = [rs.get(s, 0) for s in STAGES] + [other_rs]
    fig, ax = plt.subplots(figsize=(11, 4.8), dpi=DPI)
    y = np.arange(len(names))[::-1]
    hgt = 0.36
    ax.barh(y + hgt / 2, pv, hgt * 0.92, color=t["s2"], label="Python reference")
    ax.barh(y - hgt / 2, rv, hgt * 0.92, color=t["s1"], label="nEEG4speed")
    for yi, p, r in zip(y, pv, rv):
        ax.text(p + max(pv) * 0.01, yi + hgt / 2, f"{p:.1f} s", va="center", fontsize=9.5, color=t["text2"])
        ax.text(r + max(pv) * 0.01, yi - hgt / 2, f"{r:.1f} s   {p / r:.1f}× faster" if r > 0 else "", va="center",
                fontsize=10, fontweight="bold", color=t["text"])
    ax.set_yticks(y, names); ax.tick_params(axis="y", length=0)
    ax.set_xlim(0, max(pv) * 1.22); ax.grid(axis="y", visible=False)
    ax.set_xlabel("seconds")
    ax.set_title(f"Where the time goes: {h} h recording, 19 EEG channels, 512 Hz")
    ax.legend(loc="lower right", fontsize=10)
    fig.tight_layout()
    fig.savefig(IMG / f"stages-{mode}.png"); plt.close(fig)


def fig_threads(res, mode):
    """Thread scaling (speed-up over 1 thread, with the ideal line) and channel-count scaling."""
    t = THEMES[mode]; style(t); S = series(t)
    T = res["threads"]; ts = xs(T); x = [int(v) for v in ts]
    fig, axes = plt.subplots(1, 2, figsize=(12.5, 4.6), dpi=DPI)
    ax = axes[0]
    ax.plot(x, x, color=t["text2"], lw=1, ls=(0, (3, 3)), label="ideal (linear)")
    for k in ("neeg4speed", "neeg4speed_exact"):
        lbl, c, ls, mk = S[k]
        base = T[ts[0]][k]["wall_s"]
        y = [base / T[v][k]["wall_s"] for v in ts]
        ax.plot(x, y, color=c, ls=ls, marker=mk, lw=2, ms=7, label=lbl, mec=t["bg"], mew=1.5)
        ax.annotate(f"{y[-1]:.1f}×  ({T[ts[-1]][k]['wall_s']:.1f} s)", (x[-1], y[-1]), xytext=(8, 0),
                    textcoords="offset points", va="center", fontsize=10, color=t["text"])
    ax.set_xticks(x); ax.set_xlim(0.8, max(x) * 1.45); ax.set_ylim(0.8, max(x) + 0.3)
    ax.set_xlabel("threads"); ax.set_ylabel("speed-up over 1 thread")
    ax.set_title("Thread scaling: 4 h recording"); ax.legend(fontsize=9.5, loc="upper left")

    ax = axes[1]
    C = res["channels"]; cs = xs(C); cx = [int(v) for v in cs]
    for k in ("python", "neeg4speed"):
        lbl, c, ls, mk = S[k]
        y = [C[v][k]["wall_s"] for v in cs]
        ax.plot(cx, y, color=c, ls=ls, marker=mk, lw=2, ms=7, label=lbl, mec=t["bg"], mew=1.5)
        for xv, yv in zip(cx, y):
            ax.annotate(f"{yv:.0f} s" if yv >= 10 else f"{yv:.1f} s", (xv, yv), xytext=(0, 9), textcoords="offset points",
                        ha="center", fontsize=9.5, color=t["text"])
    ax.set_xticks(cx); ax.set_ylim(0, max(C[v]["python"]["wall_s"] for v in cs) * 1.2)
    ax.set_xlabel("EEG channels (2 h recording, 512 Hz)"); ax.set_ylabel("seconds")
    ax.set_title("Channel-count scaling"); ax.legend(fontsize=9.5, loc="upper left")
    fig.tight_layout(w_pad=3)
    fig.savefig(IMG / f"threads-{mode}.png"); plt.close(fig)


def table(res):
    H, C, T = res["hours"], res["channels"], res["threads"]
    L = [f"Measured {res['date']} on {res['machine']['cpu']}, {res['machine']['cores']} cores. Synthetic PSG, stage W, "
         f"nEEG4speed median of {res['repeats']} runs.", "",
         "### Recording length (19 EEG channels, 512 Hz)", "",
         "| length | Python | nEEG4speed | faster | `--exact` | 1 thread | Python peak | nEEG4speed peak | hours of EEG per minute (Python → nEEG4speed) |",
         "|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for h in xs(H):
        r = H[h]; p, e = r["python"], r["neeg4speed"]
        L.append(f"| {h} h | {p['wall_s']:.1f} s | {e['wall_s']:.1f} s | **{p['wall_s'] / e['wall_s']:.1f}×** | "
                 f"{r['neeg4speed_exact']['wall_s']:.1f} s | {r['neeg4speed_1thread']['wall_s']:.1f} s | {p['peak_mib'] / 1024:.1f} GiB | "
                 f"{e['peak_mib'] / 1024:.1f} GiB | {float(h) * 60 / p['wall_s']:.1f} → {float(h) * 60 / e['wall_s']:.1f} |")
    h = xs(H)[-1]
    py, rs = H[h]["python"]["stage_times"], H[h]["neeg4speed"]["stage_times"]
    L += ["", f"### Per stage ({h} h recording)", "", "| stage | Python | nEEG4speed | faster |", "|---|---:|---:|---:|"]
    for s in STAGES:
        L.append(f"| {s} | {py.get(s, 0):.1f} s | {rs.get(s, 0):.2f} s | **{py.get(s, 0) / max(rs.get(s, 0), 1e-9):.1f}×** |")
    L += ["", "### Channel count (2 h)", "", "| EEG channels | Python | nEEG4speed | faster |", "|---:|---:|---:|---:|"]
    for c in xs(C):
        p, e = C[c]["python"]["wall_s"], C[c]["neeg4speed"]["wall_s"]
        L.append(f"| {c} | {p:.1f} s | {e:.1f} s | **{p / e:.1f}×** |")
    L += ["", "### Threads (4 h recording)", "", "| threads | nEEG4speed | speed-up | `--exact` | speed-up |", "|---:|---:|---:|---:|---:|"]
    b, be = T[xs(T)[0]]["neeg4speed"]["wall_s"], T[xs(T)[0]]["neeg4speed_exact"]["wall_s"]
    for v in xs(T):
        e, x = T[v]["neeg4speed"]["wall_s"], T[v]["neeg4speed_exact"]["wall_s"]
        L.append(f"| {v} | {e:.1f} s | {b / e:.2f}× | {x:.1f} s | {be / x:.2f}× |")
    return "\n".join(L) + "\n"


def main():
    res = json.load(open(sys.argv[1]))
    for mode in ("light", "dark"):
        fig_scaling(res, mode); fig_stages(res, mode); fig_threads(res, mode)
    slim = json.loads(json.dumps(res))
    for grp in ("hours", "channels", "threads"):
        for pt in slim.get(grp, {}).values():
            for side in pt.values():
                side.pop("runs", None)
    (HERE / "scaling.json").write_text(json.dumps(slim, indent=1))
    (HERE / "scaling.md").write_text(table(res))
    print(table(res))


if __name__ == "__main__":
    main()
