# nEEG4speed for AI agents

nEEG4speed means **n**ative **EEG** **for** **speed**. The command is `neeg4speed`.

This file tells an AI agent (or a script) how to use `neeg4speed` to analyse EEG recordings, and how to
work on this repository. Humans: see [README.md](README.md).

## What the tool does, in one paragraph

`neeg4speed` is a single self-contained binary. You give it EEG recordings (EDF/BDF, BrainVision, or
CSV/TSV/TXT). It cleans them: line-noise notch, band-pass, bad-channel detection and interpolation
(PyPREP), and epoch rejection (AutoReject). It stages sleep (YASA models compiled in), and it detects
R-peaks when an ECG channel exists. It then computes features: band power, spectral entropy, Hjorth
parameters, 1/f slope, HRV, brain–heart coupling, and heartbeat-evoked potentials with
patient-specific cardiac-field removal (CFAR). Everything is written as Parquet (plus CSV with
`--csv`), SVG figures, an HTML dashboard and a `manifest.json` index. Results match the reference
Python stack (MNE, YASA, PyPREP, AutoReject): to about 1e-8 by default, and to floating-point round-off
with `--exact`. Use `--exact` when a result must be reproduced bit for bit against the Python pipeline.

## Install

```bash
cargo install --git https://github.com/nircaf/nEEG4speed      # → ~/.cargo/bin/neeg4speed
# or: git clone … && cargo build --release && ./target/release/neeg4speed
```

No Python, no model downloads, no network access at run time.

## Pick the command

| the user wants … | run |
|---|---|
| to know what is in some files | `neeg4speed inspect <files/dirs> [--json]` |
| cleaned EEG + one feature row per recording (any recording, awake or asleep) | `neeg4speed recordings <files/dirs> -o OUT --csv` |
| sleep-stage-specific analysis, HEP, HRV, brain–heart coupling (needs ECG for HEP/HRV) | `neeg4speed run <files/dirs> -o OUT --stage N3,R,W,light_sleep --csv` |
| a preview of what `run` would do | add `--dry-run` |
| one table across all runs / patients | `neeg4speed cohort -o OUT` |
| group differences / clinical associations (needs a clinical CSV: id + group [+ covariates, scores]) | `neeg4speed stats -f OUT -c clinical.csv -g GROUPCOL [--covariates age,sex] [--correlate SCORE] [--pair-by SUBJECT]` → `OUT/stats/GROUPCOL/report.md`, `feature_stats.csv` |
| to change HEP windows / baseline and recompute quickly | `neeg4speed features -o OUT --hep-windows 200-400,400-600 --hep-baseline=-200:-50` |
| a file in another format | `neeg4speed convert in.edf out.csv` (or `.vhdr`, `.parquet`) |
| figures or the dashboard rebuilt | `neeg4speed figures -o OUT` · `neeg4speed dashboard -o OUT` |

Global flags: `--csv` (CSV next to every Parquet), `--threads N`, `--sfreq HZ` and `--unit uV|mV|V|nV`
(text inputs only), `-q` (quiet). `neeg4speed <command> --help` documents everything.

Stage names: `W`, `N3`, `R` and `light_sleep` (N1 + N2). `run` keeps the longest continuous
streak of the requested stage per patient (at least 10 min by default, `--n1-duration-min`).

## Inputs

| format | how it is read |
|---|---|
| `.edf`, `.bdf` | MNE-identical decoding, annotations, measurement date |
| `.vhdr` (+ `.eeg`, `.vmrk`) | BrainVision binary (INT_16 / INT_32 / IEEE_FLOAT_32); passing the `.eeg` also works |
| `.csv`, `.tsv`, `.txt` | header row = channel names; optional `time`/`time_s` column; optional `# sfreq = 256` and `# unit = uV` lines; delimiter auto-detected |

Channel roles come from names. EEG means the 10-20 / 10-10 / 10-05 labels (`Fp1`, `C3`, `T3`/`T7`, `FC1`, `POz`, …)
and common bipolar or referenced forms (`Fp1-F3`, `C3-G2`, …). ECG is `ECG`/`EKG`, or by default the first channel whose
name starts with ECG/EKG. `EOG` and `EMG` are recognised by name, and everything else is ignored as `misc`.
`--reference-channels` restores the reference pipeline's exact, narrower rules. A recording without an ECG channel still
gets cleaning and spectral features but no HEP or HRV (`run` reports `no_ecg`). Folders are searched recursively. The patient ID is the file name up to the
first dot, unless the name contains a `dddd-ddd` or `sub-I…` ID.

## Outputs: start from `OUT/manifest.json`

`manifest.json` lists every file with `kind`, `format`, `bytes`, and for Parquet the `rows`, `columns` and
`description`. `start_here` points at the research tables, the cohort tables and the dashboard.

| kind | path pattern | one row per |
|---|---|---|
| `research_table` | `results/<project>_<stage>/research_table.parquet` | patient: about 500 scalar features |
| `cohort_table` | `cohort/research_table_{long,wide}.parquet` | patient × stage, or patient |
| `recording_features` | `<project>.parquet`, `parquet_results/<project>/<file>.parquet` | recording / 60-min chunk |
| `cleaned_eeg` | `segments/…`, `cleaned_segments/…` | sample (one Float64 column per channel, volts) |
| `hep` | `hep/<project>/<stage>/<pid>.parquet` | (channel, kind, time); kind ∈ hep, hep_raw, ecg_hep, rpeak |
| `features` | `features/<family>/…` | channel, epoch, window or beat, depending on the family |
| `figure` | `figures/<project>/<stage>/<pid>_{hep,hypnogram,bandpower}.svg`, `figures/<project>/recordings/<name>_psd.svg` | – |
| `run_summary` | `results/<project>_<stage>/summary.parquet`, `run_status.json` | patient: status, failure reason, timings |

Units are stored in each Parquet file's metadata (`neeg4speed.units`, JSON column → unit), and the table
purpose is in `neeg4speed.description`. Column prefixes in research tables: `hep_` (CFAR-cleaned HEP),
`hepraw_` (uncleaned), `hepica_`, `cfar_`, `sleep_`, `eeg_`, `HRV_`, `bhc_`, `qc_`, `ica_`.
[RESEARCH_FEATURES.md](RESEARCH_FEATURES.md) defines every column.

```python
import json, pandas as pd, pyarrow.parquet as pq
m = json.load(open("OUT/manifest.json"))
t = pd.read_parquet("OUT/" + m["start_here"]["research_tables"][0])
units = json.loads(pq.read_metadata("OUT/" + m["start_here"]["research_tables"][0]).metadata[b"neeg4speed.units"])
```

## Reporting results correctly

For group comparisons report q (FDR) rather than raw p, with the effect size and its CI from
`feature_stats.csv`; `report.md` already contains a draft Methods paragraph that names every test.
PSWE (`pswe_*`) are meaningful in the awake (`W`) stage only.

- Check `status` and `reason` in `summary.parquet` before interpreting features. Failed or skipped patients have a reason such as `no_ecg`, `no_stage` or `too_short`.
- `hep_*` is CFAR-cleaned by default; `hepraw_*` is the conventional, uncleaned HEP. Say which one you report.
- Amplitudes in tables are in µV, unless the unit metadata says V (raw traces in `hep/` and `segments/` are in volts).
- The run is resumable: re-running skips finished patients. Use `--rerun-failed` to retry failures, or `features` to recompute without re-cleaning.

## Working on this repository

- `cargo test --release --lib` must pass. `cargo build --release` gives `target/release/neeg4speed`.
- Numerical code is a port of the Python reference and must stay bit-for-bit compatible. Do not "simplify" the order of floating-point operations, summation order or FFT plans. The `src/bin/*_check.rs` tools and `validation/` scripts compare against Python dumps ([VALIDATION.md](VALIDATION.md)).
- New output tables go through `output::Table` or `features::research_table::Table`, so they get units, descriptions, the CSV mirror and manifest entries automatically.
- Commit no data. Test recordings come from `validation/make_synthetic_edf.py`.
