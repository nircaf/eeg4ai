"""Render the README figures (light + dark variants) from a eeg4ai output directory.

usage:
    python docs/make_figures.py OUT_DIR PY_DUMP_DIR [--project MULTI --stage light_sleep --pid MULTI-001]

OUT_DIR      a `eeg4ai run` output (CFAR on, features on)
PY_DUMP_DIR  the Python reference dump of the same run (validation/run_python_reference.py),
             used only for the Rust-vs-Python figure

Writes docs/img/<name>-{light,dark}.{png,gif}. Every figure is drawn from real pipeline output; the
example recordings are the synthetic test EDFs made by validation/make_synthetic_edf.py.
"""
import argparse, json
from pathlib import Path

import numpy as np
import pandas as pd
import pyarrow.parquet as pq
import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.animation import FuncAnimation, PillowWriter
from scipy.interpolate import griddata

HERE = Path(__file__).resolve().parent
IMG = HERE / "img"
IMG.mkdir(exist_ok=True)

# Validated categorical slots (light on #ffffff, dark on GitHub's #0d1117), blue<->red diverging.
THEMES = {
    "light": dict(bg="#ffffff", text="#191919", text2="#666666", grid="#e6e6e6", s1="#257de0", s2="#f47230",
                  s3="#00b894", faint="#b5cbe6", shade="#f2f2f2", div=["#1b64be", "#84b9f3", "#efefef", "#f59a9a", "#c42f30"]),
    "dark": dict(bg="#0d1117", text="#efefef", text2="#9c9c9c", grid="#262b33", s1="#338ced", s2="#e76624",
                 s3="#00a888", faint="#2a4566", shade="#161b22", div=["#338ced", "#1f4f86", "#383838", "#8a3434", "#eb6263"]),
}
DPI = 110


def save_gif(anim, path, fps):
    """Render with Pillow, then re-encode with ffmpeg (one global palette, only changed rectangles
    per frame) when available: ~3-5x smaller files, same look."""
    import shutil, subprocess, tempfile
    anim.save(path, writer=PillowWriter(fps=fps))
    if not shutil.which("ffmpeg"):
        return
    tmp = Path(tempfile.mkdtemp()) / "x.gif"
    vf = "split[a][b];[a]palettegen=max_colors=96:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle"
    r = subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(path), "-vf", vf, "-loop", "0", str(tmp)])
    if r.returncode == 0 and tmp.stat().st_size < Path(path).stat().st_size:
        shutil.move(tmp, path)


def style(t):
    plt.rcParams.update({
        "figure.facecolor": t["bg"], "axes.facecolor": t["bg"], "savefig.facecolor": t["bg"],
        "text.color": t["text"], "axes.labelcolor": t["text2"], "xtick.color": t["text2"], "ytick.color": t["text2"],
        "axes.edgecolor": t["grid"], "axes.grid": True, "grid.color": t["grid"], "grid.linewidth": 0.8,
        "axes.spines.top": False, "axes.spines.right": False, "axes.spines.left": False,
        "font.family": "DejaVu Sans", "font.size": 11, "axes.titlesize": 13, "axes.titleweight": "bold",
        "axes.titlelocation": "left", "legend.frameon": False, "axes.axisbelow": True,
    })


def hep_traces(out, project, stage, pid, kind):
    df = pd.read_parquet(out / f"hep/{project}/{stage}/{pid}.parquet")
    d = df[df.kind == kind]
    chans = list(dict.fromkeys(d.channel))
    t = d[d.channel == chans[0]].time_s.to_numpy()
    return t, chans, np.array([d[d.channel == c].amplitude_v.to_numpy() for c in chans]) * 1e6


def scalp(chans):
    pos = montage()
    return [i for i, c in enumerate(chans) if c in pos]


def montage():
    m = json.load(open(HERE.parent / "assets/standard_1020.json"))
    names, xyz = m["ch_names"], np.array(m["ch_pos"])
    # azimuthal equidistant projection around the montage's centre (as in MNE topomaps)
    c = xyz.mean(0); c[2] = xyz[:, 2].min() + 0.6 * (xyz[:, 2].max() - xyz[:, 2].min()) - 0.04
    v = xyz - c
    r = np.linalg.norm(v, axis=1)
    th = np.arccos(np.clip(v[:, 2] / r, -1, 1)); ph = np.arctan2(v[:, 1], v[:, 0])
    xyz = np.c_[th * np.cos(ph), th * np.sin(ph)]
    alias = {"T3": "T7", "T4": "T8", "T5": "P7", "T6": "P8"}
    p = {n: xyz[i] for i, n in enumerate(names)}
    for a, b in alias.items():
        p[a] = p[b]
    return p


# ----------------------------------------------------------------------------------------------
def fig_cfar_morph(out, project, stage, pid, mode):
    """Hero animation: the patient's HEP butterfly morphing from uncleaned to CFAR-cleaned."""
    t_ = THEMES[mode]; style(t_)
    t, chans, raw = hep_traces(out, project, stage, pid, "hep_raw")
    _, chans2, cln = hep_traces(out, project, stage, pid, "hep")
    te, _, ecg = hep_traces(out, project, stage, pid, "ecg_hep")
    keep = [i for i in scalp(chans) if chans[i] in chans2]
    raw = raw[keep]; cln = np.array([cln[chans2.index(chans[i])] for i in keep])
    ms = t * 1000
    rep = pq.read_metadata(out / f"features/cfar/{project}/{stage}/{pid}_cfar.parquet").metadata
    r2r, r2c = float(rep[b"eeg4ai.cfar_r2_raw"]), float(rep[b"eeg4ai.cfar_r2_clean"])

    fig = plt.figure(figsize=(9, 4.6), dpi=DPI)
    gs = fig.add_gridspec(2, 1, height_ratios=[1, 3.2], hspace=0.08)
    ax0 = fig.add_subplot(gs[0]); ax = fig.add_subplot(gs[1], sharex=ax0)
    ax0.plot(te * 1000, ecg[0] / np.abs(ecg[0]).max(), color=t_["s2"], lw=2)
    ax0.set_yticks([]); ax0.tick_params(labelbottom=False)
    ax0.text(-295, 0.55, "ECG-HEP", color=t_["text2"], fontsize=10)
    lo, hi = min(raw.min(), cln.min()), max(raw.max(), cln.max())
    pad = 0.08 * (hi - lo)
    ax.set_ylim(lo - pad, hi + pad); ax.set_xlim(ms[0], ms[-1])
    for a in (ax0, ax):
        a.axvspan(-50, 50, color=t_["shade"], zorder=0, lw=0)
        a.axvline(0, color=t_["text2"], lw=1, ls=(0, (3, 3)))
    ax.set_xlabel("Time from R-peak (ms)"); ax.set_ylabel("HEP amplitude (µV)")
    lines = [ax.plot(ms, r, color=t_["faint"], lw=1)[0] for r in raw]
    mean_l, = ax.plot(ms, raw.mean(0), color=t_["s1"], lw=2.4)
    title = fig.suptitle("", x=0.07, ha="left", fontsize=14, fontweight="bold", color=t_["text"])
    sub = ax.text(0.99, 0.96, "", transform=ax.transAxes, ha="right", va="top", fontsize=11, color=t_["text"])
    ax.text(0.01, 0.04, f"{len(keep)} scalp channels · channel mean in bold · synthetic {pid}", transform=ax.transAxes,
            fontsize=9, color=t_["text2"])

    hold, move = 14, 26
    seq = [0.0] * hold + list(np.linspace(0, 1, move)) + [1.0] * (hold + 6) + list(np.linspace(1, 0, move))
    ease = lambda a: a * a * (3 - 2 * a)

    def draw(k):
        a = ease(seq[k])
        y = (1 - a) * raw + a * cln
        for l, r in zip(lines, y):
            l.set_ydata(r)
        mean_l.set_ydata(y.mean(0))
        title.set_text("Uncleaned HEP" if a < 0.5 else "After patient-specific CFAR")
        sub.set_text(f"CFA r² {(1 - a) * r2r + a * r2c:.2f}")
        return lines + [mean_l, title, sub]

    fig.subplots_adjust(left=0.08, right=0.98, top=0.88, bottom=0.13)
    save_gif(FuncAnimation(fig, draw, frames=len(seq), blit=False), IMG / f"cfar_morph-{mode}.gif", 16)
    plt.close(fig)


def fig_running_average(out, project, stage, pid, mode, ch="Cz"):
    """Animation: scrolling ECG/EEG with R-peaks, and the HEP emerging as beats are averaged."""
    t_ = THEMES[mode]; style(t_)
    seg = next((out / f"segments/{project}/{stage}").glob(f"{pid}_{stage}_*.parquet"))
    sf = float(pq.read_metadata(seg).metadata[b"eeg4ai.sfreq"])
    df = pq.read_table(seg, columns=[ch, "ECG"]).to_pandas()
    eeg, ecg = df[ch].to_numpy() * 1e6, df["ECG"].to_numpy()
    hep = pd.read_parquet(out / f"hep/{project}/{stage}/{pid}.parquet")
    rp = hep[hep.kind == "rpeak"]["sample"].to_numpy().astype(int)
    pre, post = int(0.3 * sf), int(0.4 * sf)
    rp = rp[(rp >= int(30 * sf)) & (rp + post < len(eeg))]  # start 30 s in (cleaner-interpolated span at the very start)
    ep = np.stack([eeg[p - pre:p + post] for p in rp])
    ep -= ep[:, : int(0.25 * sf)].mean(1, keepdims=True)
    cum = np.cumsum(ep, 0) / np.arange(1, len(ep) + 1)[:, None]
    ms = (np.arange(-pre, post) / sf) * 1000
    counts = np.unique(np.round(np.geomspace(1, len(ep), 70)).astype(int))
    counts = list(counts) + [len(ep)] * 14

    fig = plt.figure(figsize=(9, 5.2), dpi=DPI)
    gs = fig.add_gridspec(2, 1, height_ratios=[1.25, 2], hspace=0.42)
    ax0 = fig.add_subplot(gs[0]); ax = fig.add_subplot(gs[1])
    win = int(6 * sf)
    ecg_n = (ecg - np.median(ecg)) / (np.percentile(np.abs(ecg - np.median(ecg)), 99.5) + 1e-12)
    eeg_n = (eeg - np.median(eeg)) / (np.percentile(np.abs(eeg - np.median(eeg)), 99.5) + 1e-12)
    l_ecg, = ax0.plot([], [], color=t_["s2"], lw=1.4)
    l_eeg, = ax0.plot([], [], color=t_["s1"], lw=1)
    marks = ax0.scatter([], [], s=36, color=t_["s2"], edgecolor=t_["bg"], linewidth=2, zorder=3)
    box = ax0.axvspan(0, 0, color=t_["shade"], zorder=0, lw=0)
    ax0.set_ylim(-3.2, 1.6); ax0.set_yticks([]); ax0.set_xlabel("Time (s)")
    ax0.set_title("1 · Epoch the EEG around each R-peak", pad=6)
    ax0.text(1.0, 1.02, f"ECG  ·  EEG {ch}", transform=ax0.transAxes, ha="right", fontsize=10, color=t_["text2"])
    ax.set_title("2 · Average the epochs: the heartbeat-evoked potential emerges", pad=6)
    ghost = [ax.plot(ms, np.full_like(ms, np.nan), color=t_["faint"], lw=0.8)[0] for _ in range(12)]
    l_avg, = ax.plot(ms, cum[0], color=t_["s1"], lw=2.4)
    final = cum[-1]
    span = np.abs(ep[:12]).max()
    ax.set_xlim(ms[0], ms[-1]); ax.set_ylim(-0.6 * span, 0.6 * span)
    ax.axvline(0, color=t_["text2"], lw=1, ls=(0, (3, 3)))
    ax.set_xlabel("Time from R-peak (ms)"); ax.set_ylabel("µV")
    cnt = ax.text(0.99, 0.95, "", transform=ax.transAxes, ha="right", va="top", fontsize=12, fontweight="bold")
    ax.text(0.01, 0.05, f"synthetic {pid}, cleaned light-sleep segment, beats from 30 s on", transform=ax.transAxes, fontsize=9, color=t_["text2"])
    lim = [0.6 * span]

    def draw(k):
        n = counts[k]
        p = rp[n - 1]
        a0 = min(max(0, p - win // 2), len(ecg) - win); a1 = a0 + win
        x = np.arange(a0, a1) / sf
        l_ecg.set_data(x, ecg_n[a0:a1] * 0.7 + 0.6)
        l_eeg.set_data(x, eeg_n[a0:a1] * 0.9 - 1.9)
        inside = rp[(rp >= a0) & (rp < a1)]
        marks.set_offsets(np.c_[inside / sf, ecg_n[inside] * 0.7 + 0.6])
        box.set_x((p - pre) / sf); box.set_width((pre + post) / sf)
        ax0.set_xlim(x[0], x[-1])
        for j, g in enumerate(ghost):
            i = n - 1 - j
            g.set_ydata(ep[i] if i >= 0 and n < 60 else np.full_like(ms, np.nan))
        l_avg.set_ydata(cum[n - 1])
        target = max(np.abs(cum[n - 1]).max() * 1.35, np.abs(final).max() * 1.35)
        if n < 60:
            target = max(target, np.abs(ep[max(0, n - 12):n]).max() * 0.8)
        lim[0] += (target - lim[0]) * 0.35
        ax.set_ylim(-lim[0], lim[0])
        cnt.set_text(f"{n} beat{'s' if n > 1 else ''} averaged")
        return []

    fig.subplots_adjust(left=0.08, right=0.98, top=0.93, bottom=0.1)
    save_gif(FuncAnimation(fig, draw, frames=len(counts)), IMG / f"hep_average-{mode}.gif", 10)
    plt.close(fig)


def fig_benchmark(mode):
    """Wall time per run, Python vs Rust (VALIDATION.md end-to-end table, same machine)."""
    t_ = THEMES[mode]; style(t_)
    runs = [("SYN-001 · light sleep", 19.7, 5.3), ("SYN-001 · wake", 19.2, 6.1), ("SYN2-001 · wake (19 EEG)", 47.7, 13.6),
            ("SYN2-001 · N3 search", 30.3, 6.8), ("MULTI · 2 patients", 45.4, 18.1)]
    fig, ax = plt.subplots(figsize=(9, 3.9), dpi=DPI)
    y = np.arange(len(runs))[::-1]
    h = 0.36
    ax.barh(y + h / 2 + 0.02, [r[1] for r in runs], h, color=t_["s2"], label="Python (MNE · YASA · PyPREP · AutoReject)")
    ax.barh(y - h / 2 - 0.02, [r[2] for r in runs], h, color=t_["s1"], label="Rust (eeg4ai)")
    for yi, (_, p, r) in zip(y, runs):
        ax.text(p + 0.6, yi + h / 2 + 0.02, f"{p:.1f} s", va="center", fontsize=10, color=t_["text2"])
        ax.text(r + 0.6, yi - h / 2 - 0.02, f"{r:.1f} s  ·  {p / r:.1f}× faster", va="center", fontsize=10, color=t_["text"], fontweight="bold")
    ax.set_yticks(y, [r[0] for r in runs]); ax.tick_params(axis="y", length=0)
    ax.grid(axis="y", visible=False); ax.set_xlabel("Wall time, EDF → cleaned segment + HEP (s)")
    ax.set_xlim(0, 60)
    ax.legend(loc="upper right", fontsize=10)
    ax.set_title("End-to-end runtime, same outputs")
    fig.tight_layout(); fig.savefig(IMG / f"benchmark-{mode}.png"); plt.close(fig)


def fig_validation(out, pydump, project, stage, pid, mode, chans_show=("Fp1", "Cz", "O2")):
    t_ = THEMES[mode]; style(t_)
    t, chans, R = hep_traces(out, project, stage, pid, "hep_raw")
    key = next(p.stem[4:] for p in Path(pydump).glob("hep_*.npy") if p.stem[4:].upper() == pid and not p.stem.startswith("hep_times"))
    P = np.load(Path(pydump) / f"hep_{key}.npy") * 1e6
    ms = t * 1000
    fig, axes = plt.subplots(2, 1, figsize=(9, 4.8), dpi=DPI, sharex=True, gridspec_kw={"height_ratios": [2.2, 1], "hspace": 0.12})
    ax, ax2 = axes
    cols = [t_["s1"], t_["s2"], t_["s3"]]
    for c, col in zip(chans_show, cols):
        i = chans.index(c)
        ax.plot(ms, P[i], color=col, lw=5, alpha=0.28, solid_capstyle="round")
        ax.plot(ms, R[i], color=col, lw=1.6, label=c)
    rel_all = (R - P) / np.nanmax(np.abs(P))
    worst = np.nanmax(np.abs(rel_all))
    for k, r in enumerate(rel_all):
        ax2.plot(ms, r * 1e15, color=t_["s1"], lw=1, alpha=0.6)
    ax2.set_ylim(-3, 3)
    ax.set_ylabel("HEP (µV)")
    ax.set_title("Rust vs Python on the same EDF: the traces coincide")
    ax.plot([], [], color=t_["text2"], lw=5, alpha=0.35, label="Python")
    ax.plot([], [], color=t_["text2"], lw=1.6, label="Rust")
    ax.legend(loc="upper left", fontsize=10, ncol=5)
    ax2.set_ylabel("rel. diff (×10⁻¹⁵)"); ax2.set_xlabel("Time from R-peak (ms)")
    ax2.text(0.99, 0.92, f"all {len(chans)} channels · worst |Rust − Python| / max|HEP| = {worst:.1e}  (float64 round-off)", transform=ax2.transAxes,
             ha="right", va="top", fontsize=10, color=t_["text"])
    ax.set_xlim(ms[0], ms[-1])
    fig.subplots_adjust(left=0.1, right=0.97, top=0.92, bottom=0.12)
    fig.savefig(IMG / f"validation-{mode}.png"); plt.close(fig)


def fig_cfar(out, project, stage, pid, mode):
    """CFA topography (the patient's own pattern) + per-channel ECG-coupling before/after."""
    t_ = THEMES[mode]; style(t_)
    df = pd.read_parquet(out / f"features/cfar/{project}/{stage}/{pid}_cfar.parquet")
    pos = montage()
    allxy = np.array(list(pos.values()))
    xy = np.array([pos[c] for c in df.channel]) / (np.pi / 2) * 0.95
    w = df.pattern.to_numpy()
    fig = plt.figure(figsize=(10, 4.6), dpi=DPI)
    a1 = fig.add_axes([0.02, 0.08, 0.36, 0.78]); a2 = fig.add_axes([0.5, 0.13, 0.47, 0.73])
    from matplotlib.colors import LinearSegmentedColormap
    cmap = LinearSegmentedColormap.from_list("div", t_["div"])
    gx, gy = np.mgrid[-1:1:240j, -1:1:240j]
    from scipy.interpolate import RBFInterpolator
    gz = RBFInterpolator(xy, w, kernel="thin_plate_spline", smoothing=1e-3)(np.c_[gx.ravel(), gy.ravel()]).reshape(gx.shape)
    gz[gx ** 2 + gy ** 2 > 1] = np.nan
    v = np.abs(w).max()
    im = a1.imshow(gz.T, origin="lower", extent=(-1, 1, -1, 1), cmap=cmap, vmin=-v, vmax=v)
    a1.contour(gx, gy, np.ma.masked_invalid(gz), levels=np.linspace(-v, v, 9), colors=t_["bg"], linewidths=0.6, alpha=0.7)
    th = np.linspace(0, 2 * np.pi, 200)
    a1.plot(np.cos(th), np.sin(th), color=t_["text2"], lw=1.5)
    a1.plot([-0.1, 0, 0.1], [0.99, 1.1, 0.99], color=t_["text2"], lw=1.5)
    a1.scatter(xy[:, 0], xy[:, 1], s=10, color=t_["text"], zorder=3)
    for (x, y), c in zip(xy, df.channel):
        a1.text(x, y - 0.075, c, ha="center", va="top", fontsize=7.5, color=t_["text"])
    a1.set_xlim(-1.15, 1.15); a1.set_ylim(-1.1, 1.18); a1.axis("off"); a1.set_aspect("equal")
    a1.set_title("This patient's cardiac-field pattern", loc="center", fontsize=12)
    cb = fig.colorbar(im, ax=a1, fraction=0.04, pad=0.0, shrink=0.7)
    cb.outline.set_visible(False); cb.ax.tick_params(labelsize=8); cb.set_label("pattern weight", fontsize=9)

    order = np.argsort(df.cfa_r2_raw.to_numpy())
    y = np.arange(len(order))
    rr, rc = df.cfa_r2_raw.to_numpy()[order], df.cfa_r2_clean.to_numpy()[order]
    a2.hlines(y, rc, rr, color=t_["grid"], lw=3)
    a2.scatter(rr, y, s=46, color=t_["s2"], edgecolor=t_["bg"], linewidth=2, zorder=3, label="before CFAR")
    a2.scatter(rc, y, s=46, color=t_["s1"], edgecolor=t_["bg"], linewidth=2, zorder=3, label="after CFAR")
    a2.set_yticks(y, df.channel.to_numpy()[order], fontsize=8.5); a2.tick_params(axis="y", length=0)
    a2.grid(axis="y", visible=False); a2.set_xlim(0, 1)
    a2.set_xlabel("CFA r²: evoked EEG vs evoked ECG, |t| > 50 ms")
    a2.legend(loc="lower right", fontsize=10)
    a2.set_title("Heartbeat-locked ECG coupling per channel", fontsize=12)
    fig.suptitle(f"Patient-specific CFAR · synthetic {pid}", x=0.02, ha="left", fontsize=14, fontweight="bold")
    fig.savefig(IMG / f"cfar-{mode}.png"); plt.close(fig)


def fig_hypnogram(out, project, stage, pid, mode):
    t_ = THEMES[mode]; style(t_)
    h = pd.read_parquet(out / f"features/hypnogram/{project}/{stage}/{pid}_hypnogram.parquet")
    h = h[h.chosen]
    order = ["N3", "N2", "N1", "R", "W"]
    lv = h.stage_smoothed.map({s: i for i, s in enumerate(order)}).to_numpy()
    tm = h.onset_s.to_numpy() / 60
    fig, axes = plt.subplots(2, 1, figsize=(9, 3.6), dpi=DPI, sharex=True, gridspec_kw={"height_ratios": [2.3, 1], "hspace": 0.15})
    ax, ax2 = axes
    sel = h.in_selected_segment.to_numpy()
    if sel.any():
        a, b = tm[sel].min(), tm[sel].max() + 0.5
        for a_ in axes:
            a_.axvspan(a, b, color=t_["s2"], alpha=0.14, lw=0, zorder=0)
        ax.text((a + b) / 2, 4.55, "selected light-sleep segment → HEP", ha="center", fontsize=10, color=t_["text"])
    ax.step(tm, lv, where="post", color=t_["s1"], lw=2)
    ax.set_yticks(range(5), order); ax.set_ylim(-0.5, 5.0); ax.tick_params(axis="y", length=0)
    ax.set_title(f"YASA staging on {h.electrode.iloc[0]} and segment selection · synthetic {pid}")
    ax2.fill_between(tm, h.confidence.to_numpy(), step="post", color=t_["s1"], alpha=0.35, lw=0)
    ax2.set_ylim(0, 1); ax2.set_ylabel("confidence", fontsize=10); ax2.set_xlabel("Time (min)")
    ax2.set_xlim(tm[0], tm[-1] + 0.5)
    fig.subplots_adjust(left=0.08, right=0.98, top=0.9, bottom=0.15)
    fig.savefig(IMG / f"hypnogram-{mode}.png"); plt.close(fig)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("out", type=Path); ap.add_argument("pydump", type=Path)
    ap.add_argument("--project", default="MULTI"); ap.add_argument("--stage", default="light_sleep")
    ap.add_argument("--pid", default="MULTI-001")
    ap.add_argument("--only", nargs="*")
    a = ap.parse_args()
    jobs = {
        "cfar_morph": lambda m: fig_cfar_morph(a.out, a.project, a.stage, a.pid, m),
        "hep_average": lambda m: fig_running_average(a.out, a.project, a.stage, a.pid, m),
        "benchmark": fig_benchmark,
        "validation": lambda m: fig_validation(a.out, a.pydump, a.project, a.stage, a.pid, m),
        "cfar": lambda m: fig_cfar(a.out, a.project, a.stage, a.pid, m),
        "hypnogram": lambda m: fig_hypnogram(a.out, a.project, a.stage, a.pid, m),
    }
    for name, f in jobs.items():
        if a.only and name not in a.only:
            continue
        for mode in ("light", "dark"):
            f(mode)
            print("wrote", name, mode)
