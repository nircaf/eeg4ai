"""Head-to-head benchmark: nEEG4speed vs the Python reference pipeline, on the same recordings and machine.

For every workload it measures, for each side:
    wall time (s), CPU time (user+sys over the whole process tree, s), peak memory (summed RSS of the
    process tree, sampled every 20 ms, MiB)
and then compares the outputs value by value (accuracy).

usage:
    NEEG4SPEED_PY_REFERENCE=/path/to/python/pipeline \\
    python bench/benchmark.py --bin target/release/neeg4speed --work /tmp/bench \\
        --run DATA/SYN:light_sleep --run DATA/MULTI:light_sleep --recordings DATA/FEAT --repeats 3

    --run DIR:STAGE     sleep-stage pipeline: staging -> segment -> cleaning -> HEP
                        Python: HEP_parquet_generation + 6_hep_group_comparison worker
                        neeg4speed: `run --reference-channels --no-cfar --skip-features` (the same work), in the
                        default segment-local mode and with `--exact`, plus the full default run (CFAR,
                        all features, figures, CSV)
    --recordings DIR    whole-recording cleaning + feature extraction (edf_cleaning.process_file vs `recordings`)

Writes WORK/results.json (read by bench/plot_benchmark.py) and prints a Markdown table.
"""
import argparse, glob, json, os, platform, shutil, statistics, subprocess, sys, time
from pathlib import Path

import numpy as np
import pandas as pd
import psutil
import pyarrow.parquet as pq

HERE = Path(__file__).resolve().parent
VAL = HERE.parent / "validation"


# ---------------------------------------------------------------- measurement
def measure(cmd, cwd=None, env=None):
    """Run cmd; return wall s, CPU s (user+sys of the process and its reaped children), peak memory MiB
    (max of the sampled summed RSS of the process tree and the kernel's per-process high-water mark)."""
    t0 = time.perf_counter()
    p = subprocess.Popen(cmd, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    ps = psutil.Process(p.pid)
    peak = 0
    import threading
    buf = {}
    readers = [threading.Thread(target=lambda k, f: buf.__setitem__(k, f.read()), args=(k, f)) for k, f in (("out", p.stdout), ("err", p.stderr))]
    for t in readers:
        t.start()
    while True:
        pid, status, ru = os.wait4(p.pid, os.WNOHANG)
        if pid:
            break
        try:
            rss = ps.memory_info().rss + sum(c.memory_info().rss for c in ps.children(recursive=True))
            peak = max(peak, rss)
        except psutil.Error:
            pass
        time.sleep(0.02)
    wall = time.perf_counter() - t0
    for t in readers:
        t.join()
    p.returncode = os.waitstatus_to_exitcode(status)
    if p.returncode != 0:
        sys.exit(f"command failed ({p.returncode}): {' '.join(map(str, cmd))}\n{buf['err'].decode(errors='replace')[-3000:]}")
    m = {"wall_s": wall, "cpu_s": ru.ru_utime + ru.ru_stime, "peak_mib": max(peak, ru.ru_maxrss * 1024) / 2**20}
    for line in buf["out"].decode(errors="replace").splitlines()[::-1]:
        if line.startswith('{"t_total"'):
            m["compute_s"] = json.loads(line)["t_total"]  # Python: time inside the pipeline, after imports
            break
    for stream in ("out", "err"):  # per-stage seconds (--stage-times / NEEG4SPEED_STAGE_TIMES)
        for line in buf[stream].decode(errors="replace").splitlines()[::-1]:
            if line.startswith('{"stage_times"'):
                m["stage_times"] = json.loads(line)["stage_times"]
                break
    return m


def repeat(n, fn):
    runs = [fn() for _ in range(n)]
    med = {k: statistics.median(r[k] for r in runs) for k in runs[0] if all(k in r for r in runs) and k != "stage_times"}
    if all("stage_times" in r for r in runs):
        med["stage_times"] = {k: statistics.median(r["stage_times"].get(k, 0.0) for r in runs) for k in runs[0]["stage_times"]}
    return {**med, "runs": runs}


def fresh(d):
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    return d


def rel(a, b):
    a, b = np.asarray(a, float), np.asarray(b, float)
    den = np.nanmax(np.abs(b))
    return float(np.nanmax(np.abs(a - b)) / den) if den > 0 else float(np.nanmax(np.abs(a - b)))


# ---------------------------------------------------------------- workloads
def stage_run(args, root, stage, env):
    root = os.path.abspath(root)
    project = os.path.basename(root.rstrip("/"))
    w = Path(args.work) / f"run_{project}_{stage}"
    n_files = len([f for f in os.listdir(root) if f.lower().endswith(".edf")])
    hours = sum(float(r["minutes"]) for r in inspect(args.bin, root)) / 60
    print(f"\n=== {project} / {stage}: {n_files} recording(s), {hours:.1f} h", flush=True)

    py = lambda dump: [sys.executable, str(VAL / "run_python_reference.py"), "--edf-root", root, "--stage", stage,
                       "--workdir", str(fresh(w / "py")), *([] if dump else ["--no-dump"])]
    rust_eq = lambda out, *extra: [args.bin, "--reference-channels", *extra, "run", root, "-o", str(fresh(out)),
                                   "--stage", stage, "-q", "--no-cfar", "--skip-features", "--no-dashboard", "--no-figures"]
    rust_full = [args.bin, "--csv", "run", root, "-o", str(w / "rust_full"), "--stage", stage, "-q"]

    res = {"workload": "run", "project": project, "stage": stage, "recordings": n_files, "hours": hours}
    res["python"] = repeat(args.repeats, lambda: measure(py(False), env=env)); print("  python      ", fmt(res["python"]), flush=True)
    res["neeg4speed"] = repeat(args.repeats, lambda: measure(rust_eq(w / "rust"))); print("  nEEG4speed      ", fmt(res["neeg4speed"]), flush=True)
    res["neeg4speed_exact"] = repeat(args.repeats, lambda: measure(rust_eq(w / "rust_exact", "--exact"))); print("  nEEG4speed exact", fmt(res["neeg4speed_exact"]), flush=True)
    res["neeg4speed_1thread"] = repeat(args.repeats, lambda: measure(rust_eq(w / "rust1", "--threads", "1")))
    print("  nEEG4speed (1 thread)", fmt(res["neeg4speed_1thread"]))
    res["neeg4speed_full"] = repeat(args.repeats, lambda: (fresh(w / "rust_full"), measure(rust_full))[1])
    print("  nEEG4speed full ", fmt(res["neeg4speed_full"]))

    # accuracy: one Python run with every intermediate captured, against the nEEG4speed run above
    measure(py(True), env=env)
    res["accuracy"] = compare_stage(w / "rust", w / "py", project, stage)
    res["accuracy_exact"] = compare_stage(w / "rust_exact", w / "py", project, stage)
    res["accuracy_exact"].pop("values", None)
    print("  accuracy (--exact)", json.dumps(res["accuracy_exact"]["summary"]))
    print("  accuracy    ", json.dumps(res["accuracy"]["summary"]), flush=True)
    if not args.keep:
        shutil.rmtree(w, ignore_errors=True)
    return res


def recordings_run(args, root, env):
    root = os.path.abspath(root)
    project = os.path.basename(root.rstrip("/"))
    w = Path(args.work) / f"rec_{project}"
    info = inspect(args.bin, root)
    hours = sum(float(r["minutes"]) for r in info) / 60
    print(f"\n=== {project} / recordings: {len(info)} recording(s), {hours:.1f} h", flush=True)
    py = [sys.executable, str(VAL / "eeg_features_reference.py"), "process", root, str(w / "py")]
    rust = [args.bin, "--reference-channels", "recordings", root, "-o", str(w / "rust"), "-q"]
    res = {"workload": "recordings", "project": project, "stage": "whole recording", "recordings": len(info), "hours": hours}
    res["python"] = repeat(args.repeats, lambda: (fresh(w / "py"), measure(py, env=env))[1]); print("  python      ", fmt(res["python"]), flush=True)
    res["neeg4speed"] = repeat(args.repeats, lambda: (fresh(w / "rust"), measure(rust))[1]); print("  nEEG4speed      ", fmt(res["neeg4speed"]), flush=True)
    res["neeg4speed_1thread"] = repeat(args.repeats, lambda: (fresh(w / "rust"), measure(rust[:2] + ["--threads", "1"] + rust[2:]))[1])
    print("  nEEG4speed (1 thread)", fmt(res["neeg4speed_1thread"]))
    res["accuracy"] = compare_recordings(w / "rust", w / "py", project)
    print("  accuracy    ", json.dumps(res["accuracy"]["summary"]), flush=True)
    if not args.keep:
        shutil.rmtree(w, ignore_errors=True)
    return res


def inspect(binary, root):
    out = subprocess.run([binary, "inspect", root, "--json"], capture_output=True, text=True, check=True).stdout
    rows = json.loads(out)
    for r in rows:
        r.setdefault("minutes", r.get("duration_min", r.get("duration_s", 0) / 60))
    return rows


# ---------------------------------------------------------------- accuracy
def compare_stage(rust, pyw, project, stage):
    import pickle
    checks, values = [], []
    pk_dir = pyw / "pickles_sleep_stage" / project / stage
    for pk in sorted(pk_dir.glob("*.pkl")):
        name = pk.stem
        pid, rest = name.split("_", 1)
        rp = rust / "segments" / project / stage / f"{pid.upper()}_{rest}.parquet"
        raw = pickle.load(open(pk, "rb"))
        P = raw.get_data()
        t = pq.read_table(rp)
        md = {k.decode(): v.decode() for k, v in (pq.read_metadata(rp).metadata or {}).items()}
        R = np.array([t.column(i).to_numpy() for i in range(t.num_columns)])
        same = R.shape == P.shape
        checks.append({"output": "cleaned EEG segment", "subject": pid.upper(), "n_values": int(P.size),
                       "max_rel": rel(R, P) if same else None, "max_abs_v": float(np.max(np.abs(R - P))) if same else None,
                       "bit_identical": bool(same and np.array_equal(R, P)),
                       "discrete_equal": bool(same and json.loads(md["neeg4speed.ch_names"]) == raw.ch_names
                                              and json.loads(md["neeg4speed.ch_types"]) == raw.get_channel_types())})
        idx = np.linspace(0, P.size - 1, 2000).astype(int)
        values.append({"output": "cleaned EEG", "python": P.ravel()[idx].tolist(), "neeg4speed": R.ravel()[idx].tolist()})
    dump = pyw / "py_dump"
    summ = json.load(open(dump / "summary.json"))["results"]
    for pid_py, info in summ.items():
        if info is None:
            continue
        pid = pid_py.upper()
        df = pd.read_parquet(rust / "hep" / project / stage / f"{pid}.parquet")
        hep = df[df.kind == "hep"]
        chans = list(dict.fromkeys(hep.channel))
        R = np.array([hep[hep.channel == c].amplitude_v.to_numpy() for c in chans])
        P = np.load(dump / f"hep_{pid_py}.npy")
        ecg = df[df.kind == "ecg_hep"].amplitude_v.to_numpy(); pecg = np.load(dump / f"ecg_hep_{pid_py}.npy").ravel()
        rp = df[df.kind == "rpeak"]["sample"].to_numpy(); prp = np.load(dump / f"rpeaks_{pid_py}.npy")
        flipped = sorted(set(hep[hep.flipped].channel))
        checks.append({"output": "HEP waveform", "subject": pid, "n_values": int(P.size), "max_rel": rel(R, P),
                       "max_abs_v": float(np.nanmax(np.abs(R - P))), "bit_identical": bool(np.array_equal(R, P, equal_nan=True)),
                       "discrete_equal": chans == info["ch_names"] and flipped == sorted(info["flipped"])})
        checks.append({"output": "ECG-locked average", "subject": pid, "n_values": int(pecg.size), "max_rel": rel(ecg, pecg),
                       "max_abs_v": float(np.nanmax(np.abs(ecg - pecg))), "bit_identical": bool(np.array_equal(ecg, pecg, equal_nan=True)),
                       "discrete_equal": True})
        checks.append({"output": "R-peaks", "subject": pid, "n_values": int(prp.size), "max_rel": 0.0 if np.array_equal(rp, prp) else None,
                       "max_abs_v": None, "bit_identical": bool(np.array_equal(rp, prp)), "discrete_equal": bool(np.array_equal(rp, prp))})
        values.append({"output": "HEP", "python": P.ravel().tolist(), "neeg4speed": R.ravel().tolist()})
    return {"checks": checks, "values": values, "summary": summarize(checks)}


def compare_recordings(rust, pyw, project):
    checks, values = [], []
    pyfiles = sorted(glob.glob(str(pyw / "parquet_results" / project / "*.parquet")))
    for pf in pyfiles:
        name = os.path.basename(pf)
        rf = rust / "parquet_results" / project / name
        if not rf.exists():
            checks.append({"output": "recording features", "subject": name, "max_rel": None, "discrete_equal": False}); continue
        p, r = pd.read_parquet(pf), pd.read_parquet(rf)
        worst, n, disc = 0.0, 0, list(p.columns) == list(r.columns)
        pv, rv = [], []
        for c in p.columns:
            if c not in r.columns:
                disc = False; continue
            if pd.api.types.is_float_dtype(p[c]):
                x, y = r[c].to_numpy(float), p[c].to_numpy(float)
                ok = np.isfinite(y) & np.isfinite(x)
                disc &= bool(np.array_equal(np.isnan(x), np.isnan(y)))
                # header-free signal features only; skip near-zero means of zero-mean signals (round-off scale)
                big = ok & (np.abs(y) > 1e-12 * max(1.0, np.nanmax(np.abs(y[ok])) if ok.any() else 1.0))
                if big.any():
                    worst = max(worst, float(np.max(np.abs(x[big] - y[big]) / np.abs(y[big]))))
                    n += int(big.sum()); pv += y[big].tolist(); rv += x[big].tolist()
            elif c != "file_path":
                disc &= [str(v) for v in r[c]] == [str(v) for v in p[c]]
        checks.append({"output": "recording features", "subject": name, "n_values": n, "max_rel": worst,
                       "bit_identical": False, "discrete_equal": bool(disc)})
        values.append({"output": "features", "python": pv, "neeg4speed": rv})
    return {"checks": checks, "values": values, "summary": summarize(checks)}


def summarize(checks):
    rels = [c["max_rel"] for c in checks if c.get("max_rel") is not None]
    return {"n_checks": len(checks), "worst_max_rel": max(rels) if rels else None,
            "all_discrete_equal": all(c.get("discrete_equal") for c in checks),
            "values_compared": int(sum(c.get("n_values") or 0 for c in checks))}


def fmt(m):
    return f"wall {m['wall_s']:7.1f} s   cpu {m['cpu_s']:7.1f} s   peak {m['peak_mib']:7.0f} MiB"


# ---------------------------------------------------------------- main
def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default=str(HERE.parent / "target" / "release" / "neeg4speed"))
    ap.add_argument("--work", required=True)
    ap.add_argument("--run", action="append", default=[], metavar="DIR:STAGE")
    ap.add_argument("--recordings", action="append", default=[], metavar="DIR")
    ap.add_argument("--repeats", type=int, default=3)
    ap.add_argument("--keep", action="store_true", help="keep each workload's outputs (default: delete after comparing)")
    args = ap.parse_args()
    args.bin = os.path.abspath(args.bin)
    if not os.environ.get("NEEG4SPEED_PY_REFERENCE"):
        sys.exit("set NEEG4SPEED_PY_REFERENCE to the Python reference pipeline's directory")
    os.makedirs(args.work, exist_ok=True)
    env = dict(os.environ)
    py_versions = subprocess.run([sys.executable, "-c", "import mne,yasa,pyprep,autoreject,neurokit2,numpy,scipy;"
                                  "print({m.__name__:m.__version__ for m in (mne,yasa,pyprep,autoreject,neurokit2,numpy,scipy)})"],
                                 capture_output=True, text=True).stdout.strip()
    results = {
        "machine": {"cpu": cpu_name(), "cores": os.cpu_count(), "ram_gib": round(psutil.virtual_memory().total / 2**30),
                    "os": platform.platform(), "python": platform.python_version(), "python_packages": py_versions,
                    "neeg4speed": subprocess.run([args.bin, "--version"], capture_output=True, text=True).stdout.strip()},
        "repeats": args.repeats, "date": time.strftime("%Y-%m-%d"), "workloads": [],
    }
    for spec in args.run:
        root, stage = spec.rsplit(":", 1)
        results["workloads"].append(stage_run(args, root, stage, env))
        save(args, results)
    for root in args.recordings:
        results["workloads"].append(recordings_run(args, root, env))
        save(args, results)
    out = save(args, results)
    print(f"\nwrote {out}\n")
    print(markdown(results))


def save(args, results):
    out = Path(args.work) / "results.json"
    out.write_text(json.dumps(results, indent=1))
    return out


def cpu_name():
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def markdown(res):
    rows = ["| workload | data | Python wall | nEEG4speed wall | speed-up | Python CPU | nEEG4speed CPU | CPU saved | Python peak RAM | nEEG4speed peak RAM | worst rel. diff | discrete outputs |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|"]
    for w in res["workloads"]:
        p, r, a = w["python"], w["neeg4speed"], w["accuracy"]["summary"]
        rows.append(f"| {w['project']} · {w['stage']} | {w['recordings']} rec, {w['hours']:.1f} h | {p['wall_s']:.1f} s | {r['wall_s']:.1f} s | "
                    f"**{p['wall_s'] / r['wall_s']:.1f}×** | {p['cpu_s']:.1f} s | {r['cpu_s']:.1f} s | **{p['cpu_s'] / r['cpu_s']:.1f}×** | "
                    f"{p['peak_mib']:.0f} MiB | {r['peak_mib']:.0f} MiB | {a['worst_max_rel']:.1e} | {'identical' if a['all_discrete_equal'] else 'DIFFER'} |")
    return "\n".join(rows)


if __name__ == "__main__":
    main()
