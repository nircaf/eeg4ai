"""Scaling benchmark: how nEEG4speed and the Python reference grow with recording length, channel count and
threads, and where the time goes, stage by stage.

usage:
    NEEG4SPEED_PY_REFERENCE=/path/to/python/pipeline \\
    python bench/scaling.py --work /tmp/scaling [--bin target/release/neeg4speed] [--repeats 3]

Generates its own deterministic recordings (validation/make_synthetic_edf.py, stage W):
    length sweep   1, 2, 4 and 6 h, 19 EEG channels, 512 Hz
    channel sweep  6, 12 and 19 EEG channels, 2 h, 512 Hz
    thread sweep   nEEG4speed with 1, 2, 3 and 4 threads on the 4 h recording
Every Python and nEEG4speed run records per-stage times (read + filter + resample, sleep staging, cleaning,
HEP). Writes WORK/scaling.json, read by bench/plot_scaling.py.
"""
import argparse, json, os, shutil, subprocess, sys, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from benchmark import VAL, cpu_name, fresh, measure, repeat  # noqa: E402

HOURS = [1, 2, 4, 6]
CHANNELS = [6, 12, 19]
THREADS = [1, 2, 3, 4]


def make(work, name, minutes, n_eeg):
    d = work / "data" / name
    if not any(d.glob("*.edf")):
        d.mkdir(parents=True, exist_ok=True)
        subprocess.run([sys.executable, str(VAL / "make_synthetic_edf.py"), str(d / f"{name}-001.edf"),
                        "--minutes", str(minutes), "--n-eeg", str(n_eeg), "--seed", "1"], check=True,
                       stdout=subprocess.DEVNULL)
    return d


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--bin", default=str(HERE.parent / "target" / "release" / "neeg4speed"))
    ap.add_argument("--work", required=True)
    ap.add_argument("--repeats", type=int, default=3)
    ap.add_argument("--python-repeats", type=int, default=1)
    a = ap.parse_args()
    work = Path(a.work).resolve()
    work.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    renv = {**os.environ, "NEEG4SPEED_STAGE_TIMES": "1"}
    out = work / "scaling.json"
    res = json.loads(out.read_text()) if out.exists() else {}
    res.setdefault("machine", {"cpu": cpu_name(), "cores": os.cpu_count()})
    res["date"] = time.strftime("%Y-%m-%d")
    res["repeats"] = a.repeats

    def py(d, w):
        return measure([sys.executable, str(VAL / "run_python_reference.py"), "--edf-root", str(d), "--stage", "W",
                        "--workdir", str(fresh(w)), "--no-dump", "--stage-times"], env=env)

    def rs(d, w, *extra):
        return measure([a.bin, "--reference-channels", *extra, "run", str(d), "-o", str(fresh(w)), "--stage", "W", "-q",
                        "--no-cfar", "--skip-features", "--no-dashboard", "--no-figures"], env=renv)

    def point(key, d, label, sides):
        done = res.setdefault(key, {})
        if label in done:
            return
        w = work / "runs"
        r = {}
        for side, fn in sides.items():
            r[side] = fn(d, w / side)
            print(f"  {key} {label:>4} {side:<14} wall {r[side]['wall_s']:7.1f} s  cpu {r[side]['cpu_s']:7.1f} s  "
                  f"peak {r[side]['peak_mib']:6.0f} MiB", flush=True)
        done[label] = r
        out.write_text(json.dumps(res, indent=1))
        shutil.rmtree(w, ignore_errors=True)

    full = {"python": lambda d, w: repeat(a.python_repeats, lambda: py(d, w)),
            "neeg4speed": lambda d, w: repeat(a.repeats, lambda: rs(d, w)),
            "neeg4speed_exact": lambda d, w: repeat(a.repeats, lambda: rs(d, w, "--exact")),
            "neeg4speed_1thread": lambda d, w: repeat(1, lambda: rs(d, w, "--threads", "1"))}
    print("== length sweep (19 EEG, 512 Hz)", flush=True)
    for h in HOURS:
        point("hours", make(work, f"LEN{h}H", h * 60, 19), str(h), full)
    print("== channel sweep (2 h, 512 Hz)", flush=True)
    for c in CHANNELS:
        point("channels", make(work, f"CH{c}", 120, c), str(c),
              {"python": full["python"], "neeg4speed": full["neeg4speed"]})
    print("== thread sweep (4 h, 19 EEG)", flush=True)
    d = make(work, "LEN4H", 240, 19)
    for t in THREADS:
        point("threads", d, str(t), {"neeg4speed": lambda d, w, t=t: repeat(a.repeats, lambda: rs(d, w, "--threads", str(t))),
                                    "neeg4speed_exact": lambda d, w, t=t: repeat(a.repeats, lambda: rs(d, w, "--exact", "--threads", str(t)))})
    print("wrote", out)


if __name__ == "__main__":
    main()
