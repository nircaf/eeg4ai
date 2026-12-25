# Benchmark: nEEG4speed vs the Python reference

`benchmark.py` runs the Python reference pipeline and nEEG4speed on the **same recordings, on the same machine,
doing the same work**. It measures each side, then compares their outputs value by value. The numbers in
[results.md](results.md) and the README figures (`docs/img/speed-*.png`, `docs/img/accuracy-*.png`) come from it.

## What is measured

| metric | how |
|---|---|
| wall time | `time.perf_counter` around the whole process: interpreter start-up and imports included for Python |
| CPU time | user + sys from `wait4` on the process (its threads and reaped child processes) |
| peak memory | max of the process tree's summed RSS (sampled every 20 ms) and the kernel's high-water mark |
| Python compute only | time measured inside the Python pipeline, after imports, reported separately |

Each timing is the median of `--repeats` runs (default 3).

## Workloads

| workload | Python reference | nEEG4speed |
|---|---|---|
| `--run DIR:STAGE` | `HEP_parquet_generation.process_patients_n1_stage_hep` (YASA staging, streak selection, PyPREP + AutoReject cleaning), then the `6_hep_group_comparison` worker (R-peaks, HEP, ECG-HEP) | `run --reference-channels --no-cfar --skip-features`, which is the same work. Also timed with `--threads 1`, and as the full default run (CFAR, all features, figures, CSV) |
| `--recordings DIR` | `edf_cleaning.process_file` on every file (cleaning, `eeg_data_to_features`) | `recordings --reference-channels` |

## Accuracy

After timing, the Python pipeline runs once more with every intermediate saved (`validation/run_python_reference.py`).
These outputs are compared:

- **Cleaned EEG segments:** every sample, plus channel names and types.
- **HEP and ECG-locked averages:** every value, plus channel order and polarity flips.
- **R-peaks:** exact sample indices.
- **Scaling:** `bench/scaling.py` sweeps recording length (1–6 h), channel count (6–19) and threads (1–4), and records per-stage times on both sides (`--stage-times` in the Python runner, `NEEG4SPEED_STAGE_TIMES=1` for nEEG4speed). `bench/plot_scaling.py` draws the figures.
- **Both nEEG4speed modes:** the default (segment-local) run and the `--exact` run are each timed and compared with Python.
- **Recording feature rows:** every column. Header and text columns must match exactly. Float columns are compared by relative difference, skipping values within 1e-12 of the column's scale, which are round-off around a zero mean.

## Reproduce

```bash
pip install mne==1.13.2 yasa==0.6.5 pyprep==0.9.0 autoreject==0.5.2 neurokit2==0.3.0 psutil pandas pyarrow matplotlib
cargo build --release
bench/make_data.sh data                  # the synthetic recordings, byte-identical on every machine
NEEG4SPEED_PY_REFERENCE=/path/to/python/pipeline \
python bench/benchmark.py --work /tmp/bench \
    --run data/SYN:light_sleep --run data/SYN:W --run data/SYN2:W --run data/MULTI:light_sleep \
    --recordings data/FEAT --repeats 3
python bench/plot_benchmark.py /tmp/bench/results.json   # figures, results.md, results.json
```

`NEEG4SPEED_PY_REFERENCE` is the directory holding the reference Python pipeline (`HEP_parquet_generation.py`,
`edf_cleaning.py`, `6_hep_group_comparison.py`, `utils/`). That pipeline is not part of this repository.
Without it you can still time nEEG4speed on the same data or on your own, with plain `neeg4speed run` or `neeg4speed recordings`.
Absolute times depend on the machine, so compare the ratios.
