<div align="center">

# eeg4ai

**EEG analysis for researchers and AI agents, as one fast binary.**
Raw recordings in (EDF, BrainVision or text). Cleaned EEG, research-ready feature tables, figures
and a dashboard out. **The same numbers as the standard Python stack** (MNE · YASA · PyPREP · AutoReject ·
NeuroKit2), to floating-point round-off. **3.7–23× faster, with less than half the CPU time and about 1.5× less memory.**

![Rust](https://img.shields.io/badge/Rust-stable-b7410e?logo=rust&logoColor=white)
![Speed](https://img.shields.io/badge/vs_Python-5.7%C3%97_faster-f47230)
![CPU](https://img.shields.io/badge/CPU-2.2%C3%97_less-f47230)
![Python parity](https://img.shields.io/badge/Python_parity-%E2%89%A44e--15-2ea44f)
![Inputs](https://img.shields.io/badge/in-EDF%20%C2%B7%20BrainVision%20%C2%B7%20CSV-6a4ce2)
![Outputs](https://img.shields.io/badge/out-Parquet%20%C2%B7%20CSV%20%C2%B7%20SVG%20%C2%B7%20HTML-257de0)
![License](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-lightgrey)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/cfar_morph-dark.gif">
  <img src="docs/img/cfar_morph-light.gif" width="820" alt="Animated HEP butterfly plot morphing from the uncleaned heartbeat-evoked potential, which has a large cardiac spike at the R-peak, to the CFAR-cleaned HEP, as CFA r² drops from 0.62 to 0.07">
</picture>

<sub>A heartbeat-evoked potential before and after eeg4ai removes the patient's own cardiac-field artifact. Synthetic test recording.</sub>

</div>

---

**[Why](#why-eeg4ai)** · **[Benchmarks](#benchmarks-time-compute-accuracy)** · **[Install](#install)** · **[Quick start](#quick-start)** · **[Inputs](#inputs)** · **[What you get](#what-you-get)** · **[Pipeline](#the-pipeline)** · **[CFAR](#patient-specific-cfar)** · **[Validation](#validated-against-python)** · **[Agents](#for-ai-agents)** · **[Commands](#commands)** · **[License](#license)**

## Why eeg4ai

- **One binary, no environment.** There is no Python, conda, MNE version pinning or model download. The sleep-staging and ICLabel models are compiled in.
- **The same numbers as the Python tools you trust.** Cleaning, staging and feature code are numerical ports of MNE, YASA, PyPREP, AutoReject, NeuroKit2, NetworkX and SciPy's pocketfft. On the test recordings the cleaned signals are bit-identical and the waveforms agree to about 1e-15 ([VALIDATION.md](VALIDATION.md)).
- **Fast and frugal.** Over the five benchmark workloads it is 5.7× faster in total than the Python pipeline, uses 2.2× less CPU time and 1.4–1.7× less peak memory. Whole-recording feature extraction is 23× faster. Re-computing features from saved cleaned data takes about 2 s per recording.
- **Research-ready output.** You get one row per subject with about 500 documented features and units in the metadata, as Parquet and CSV, plus figures and a self-contained dashboard.
- **Made to be driven by agents.** Every run writes `manifest.json`, an index of what was produced. Tables carry their units and descriptions, and [AGENTS.md](AGENTS.md) maps tasks to commands.

## Benchmarks: time, compute, accuracy

Measured head to head on the same recordings and the same machine (4-core Xeon, 16 GiB), with both sides doing
the **same work**. Each figure is the median of 3 runs. [bench/](bench/) has the method, the raw
[results](bench/results.json) and the script to reproduce it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/speed-dark.png">
  <img src="docs/img/speed-light.png" width="900" alt="Three bar charts comparing the Python reference with eeg4ai over five workloads. Wall time: eeg4ai is 3.7 to 22.7 times faster. CPU time: 1.6 to 7.9 times less. Peak memory: 1.4 to 1.7 times less.">
</picture>

<!-- bench:start -->
| workload (synthetic PSG) | Python | eeg4ai | faster | CPU time | peak memory (GiB) | worst difference |
|---|---:|---:|---:|---:|---:|---:|
| SYN · light sleep (1 rec · 2.0 h) | 45.3 s | 9.2 s | **4.9×** | 54 → 28 s | 2.2 → 1.5 | 3.6e-15 |
| SYN · wake (1 rec · 2.0 h) | 45.7 s | 8.7 s | **5.3×** | 54 → 27 s | 2.2 → 1.4 | 4.1e-15 |
| SYN2 · wake (1 rec · 2.5 h) | 74.1 s | 19.8 s | **3.7×** | 118 → 69 s | 4.4 → 2.7 | 5.4e-15 |
| MULTI · light sleep (2 rec · 3.7 h) | 87.9 s | 23.6 s | **3.7×** | 126 → 80 s | 3.9 → 2.8 | 2.9e-15 |
| FEAT · recording features (1 rec · 0.4 h) | 123.6 s | 5.3 s | **23.3×** | 122 → 16 s | 1.2 → 0.6 | 0 |
| **total** | **377 s** | **67 s** | **5.7×** | **475 → 220 s (2.2×)** | | |

- **Leaving out Python's start-up** (interpreter and imports), eeg4ai is still **4.8× faster**.
- **On a single thread** eeg4ai is still 2.4× faster and uses 3.1× less CPU time, at 0.6–1.8 GiB peak memory.
- **With everything switched on,** eeg4ai is still 3.1–5.3× faster than Python doing only staging, cleaning and HEP. Everything means patient-specific CFAR, about 500 research features, HRV, brain–heart coupling, figures, the dashboard and CSV.
- **At study scale:** extrapolating the measured per-hour rates linearly, sleep-stage processing of 1,000 overnight (8 h) recordings on one 4-core machine takes about 55 hours in Python and about 13 hours in eeg4ai.
<!-- bench:end -->

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/accuracy-dark.png">
  <img src="docs/img/accuracy-light.png" width="900" alt="Top: three scatter plots of eeg4ai against Python values for cleaned EEG samples, HEP waveforms and recording features; every point lies on the identity line. Bottom: worst relative difference per output: cleaned EEG and recording features identical, HEP and ECG-locked averages at most 5e-15, about 25 times float64 machine epsilon and 20 million times smaller than float32 precision.">
</picture>

Across the benchmark, **26 million output values** were compared one by one:

| output | compared | result |
|---|---|---|
| cleaned EEG segments | every sample, plus channel names and types | **bit-identical** (difference exactly 0) |
| HEP waveforms and ECG-locked averages | every value, plus channel order and polarity flips | ≤ 5.4e-15 relative (round-off in the averaging) |
| R-peaks | every sample index | identical |
| recording feature rows | every column | identical |
| staging, segment choice, bad channels, rejected epochs | per decision ([validation suite](VALIDATION.md)) | identical |

A relative difference of 5e-15 means the values agree in their first 14 significant digits. That is far below
any EEG amplifier's resolution (typically 24-bit) and about 20 million times smaller than float32 precision.

## Install

```bash
cargo install --git https://github.com/nircaf/eeg4ai          # needs a Rust toolchain: https://rustup.rs
eeg4ai --help
```

Or build from source with `git clone https://github.com/nircaf/eeg4ai && cd eeg4ai && cargo build --release`.
This gives `target/release/eeg4ai`.

## Quick start

```bash
# 1. what is in my data? (duration, sampling rate, EEG / ECG / EOG / EMG channels, warnings)
eeg4ai inspect data/

# 2a. clean every recording and extract features (any state: rest, task, sleep)
eeg4ai recordings data/ -o results --csv

# 2b. sleep-stage analysis: staging, longest N3/REM/wake/light-sleep streak, cleaning, HEP, HRV, brain-heart coupling
eeg4ai run data/ -o results --stage N3,R,W,light_sleep --csv --jobs 2

# 3. one table for the whole study
eeg4ai cohort -o results
```

Then open `results/dashboard.html`, browse `results/figures/`, or load the tables:

```python
import pandas as pd
df = pd.read_parquet("results/cohort/research_table_wide.parquet")   # one row per subject
```

## Inputs

| format | extensions | notes |
|---|---|---|
| EDF / EDF+ / BDF | `.edf` `.bdf` | MNE-identical decoding, annotations, measurement date |
| BrainVision | `.vhdr` + `.eeg` + `.vmrk` | INT_16 / INT_32 / IEEE_FLOAT_32, multiplexed or vectorized; markers become annotations. Passing the `.eeg` works too |
| Text | `.csv` `.tsv` `.txt` | header row = channel names; optional `time` column; optional `# sfreq = 256` / `# unit = uV` lines; delimiter auto-detected. `--sfreq` and `--unit` set defaults |

Folders are searched recursively, and formats can be mixed. `eeg4ai convert in.edf out.csv` (or `.vhdr`, `.parquet`) converts
between formats. Feeding the same recording as EDF or CSV gives the same results to 3e-15. The float32 BrainVision copy agrees to 3e-10.

## What you get

<table>
<tr>
<td width="50%"><img src="docs/img/example_hep.svg" alt="Per-subject HEP figure: butterfly of 19 scalp channels with the CFAR-cleaned and uncleaned channel means"></td>
<td width="50%"><img src="docs/img/example_bandpower.svg" alt="Per-subject relative band power heat map, channels by delta to gamma"></td>
</tr>
<tr>
<td><img src="docs/img/example_hypnogram.svg" alt="Per-subject hypnogram with the selected light-sleep segment shaded"></td>
<td><img src="docs/img/example_psd.svg" alt="Per-recording power spectrum, channels and channel mean"></td>
</tr>
</table>
<sub>SVG figures exactly as eeg4ai writes them (<code>figures/</code>), for synthetic test recordings. They follow the viewer's light or dark theme.</sub>

```
results/
├── manifest.json                     index of every output (kind, rows, columns, description): start here
├── dashboard.html                    self-contained, updates during long runs
├── figures/…/*.svg                   HEP, hypnogram, band power, power spectrum
├── results/<project>_<stage>/research_table.{parquet,csv}   one row per subject, ~500 features
├── cohort/research_table_{long,wide}.{parquet,csv}         whole study
├── segments/ · cleaned_segments/     cleaned EEG (one column per channel, volts)
├── hep/                              heartbeat-evoked potentials (cleaned, uncleaned, ECG-HEP, R-peaks)
├── features/{bandpower,hrv,hypnogram,sleep_stats,qc,cfar,hep,brain_heart,ica}/
└── <project>.parquet · parquet_results/   recording-level feature rows and per-window spectra
```

| feature family | prefix | contents |
|---|---|---|
| Spectral EEG | `eeg_` | absolute and relative band power (δ θ α σ β γ), θ/β, slowing ratio, frontal alpha asymmetry, regional power, spectral entropy, Hjorth, aperiodic 1/f slope |
| Sleep | `sleep_` | YASA staging and `sleep_statistics` (TST, SE, WASO, latencies, % per stage); per-epoch hypnogram with stage probabilities |
| Heartbeat-evoked potential | `hep_` · `hepraw_` · `hepica_` | window means, 50 ms bins, peak and trough latency, SNR and residual ECG correlation, per region and channel |
| Cardiac field | `cfar_` | CFA r², CFA power and the cardiac share of EEG variance, before and after cleaning |
| HRV | `HRV_` | 90+ NeuroKit2 time, frequency and non-linear indices |
| Brain–heart coupling | `bhc_` | windowed graph efficiency, clustering, modularity and assortativity vs vagal SD1 and sympathetic SD2 |
| Cleaning QC | `qc_` | bad channels and the reason (RANSAC, deviation, correlation …), rejected epochs, snipped seconds |

Every column is defined, with units, in [RESEARCH_FEATURES.md](RESEARCH_FEATURES.md).

## The pipeline

```mermaid
flowchart LR
    A[(EDF · BrainVision<br/>CSV / TSV / TXT)] --> B[Notch · band-pass<br/>resample · channel roles]
    B --> C[Sleep staging<br/>YASA]
    C --> D[Stage streak<br/>selection]
    B --> E
    D --> E[Cleaning<br/>PyPREP · interpolation<br/>AutoReject]
    E --> F[R-peaks<br/>from ECG]
    F --> G{{Patient-specific<br/>CFAR}}
    G --> H[HEP]
    E --> I[Spectral features · QC<br/>brain–heart coupling]
    F --> J[HRV]
    H & I & J --> K[(Parquet · CSV)]
    K --> L[SVG figures]
    K --> M[dashboard.html]
    K --> N[manifest.json]
    style G fill:#f47230,color:#fff,stroke:#f47230
    style K fill:#257de0,color:#fff,stroke:#257de0
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/hep_average-dark.gif">
  <img src="docs/img/hep_average-light.gif" width="820" alt="Animation: ECG and EEG scroll by with each R-peak marked and the current epoch shaded, while the running average of the epochs converges from noise to a smooth heartbeat-evoked potential over 815 beats">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/hypnogram-dark.png">
  <img src="docs/img/hypnogram-light.png" width="820" alt="Hypnogram over two hours with the selected light-sleep segment shaded and per-epoch staging confidence below">
</picture>

## Patient-specific CFAR

The heart's electric field reaches the scalp differently in every person. eeg4ai estimates it from
**each subject's own ECG-locked average** and projects it out of the EEG before averaging the HEP:

1. epoch the cleaned EEG around the subject's R-peaks (−0.3…0.4 s) and average;
2. the cardiac-field pattern **u** is the first spatial singular vector of that evoked matrix;
3. remove it from every sample: **x ← x − u(uᵀx)**.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/cfar-dark.png">
  <img src="docs/img/cfar-light.png" width="900" alt="Left: scalp topography of one subject's cardiac-field pattern. Right: per-channel CFA r² before CFAR (0.2 to 0.8) and after (below 0.2 on every channel)">
</picture>

| synthetic test subject | beats | CFA r² before → after | CFA power left | EEG variance removed |
|---|---:|---:|---:|---:|
| SYN-001 | 544 | 0.42 → 0.01 | 0.6 % | 34 % |
| MULTI-001 | 815 | 0.62 → 0.07 | 3.9 % | 11 % |
| MULTI-002 | 992 | 0.36 → 0.08 | 13.2 % | 16 % |

The step is on by default. The uncleaned HEP is always kept (`hepraw_*`, `kind = hep_raw`), and `--no-cfar` turns the step off.

## Validated against Python

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/validation-dark.png">
  <img src="docs/img/validation-light.png" width="820" alt="Rust and Python HEP traces for three channels lie on top of each other; the residual panel shows relative differences of at most 1.9e-15 across all 22 channels">
</picture>

| check, on every test recording and stage | result |
|---|---|
| cleaned signal vs Python | **bit-identical** |
| HEP and ECG-HEP waveforms | ≤ 3.6e-15 relative |
| R-peaks, bad channels, rejected epochs, chosen segment, log lines | identical |
| recording-level feature rows | identical columns, dtypes and values |

The per-stage checks (filters, FFT, YASA features, PyPREP detectors, AutoReject thresholds, ICA, HRV, network metrics) are listed in [VALIDATION.md](VALIDATION.md).
Use `--reference-channels` for exact parity on recordings with 10-10 labels (T7, FC1, …). By default eeg4ai also
uses those labels, which the reference pipeline ignores. The comparison harness is in `validation/`, and the method and results are in [VALIDATION.md](VALIDATION.md).

## For AI agents

eeg4ai is designed to be called by an agent with no prior knowledge of the output layout:

1. `eeg4ai inspect DIR --json` tells it what the data is.
2. It runs `recordings` or `run` with `--csv`.
3. It reads `OUT/manifest.json`, whose `start_here` lists the research tables and dashboard, and each file's `kind`, `rows`, `columns` and `description`.
4. Units are in each Parquet file's `eeg4ai.units` metadata.

[AGENTS.md](AGENTS.md) has the task → command table and the reporting rules (for example, check `status` before using a subject's features). [llms.txt](llms.txt) is the short index.

## Commands

| command | does |
|---|---|
| `inspect` | overview of recordings; flags files without ECG (`--json`, `--line-freq`) |
| `recordings` | whole-recording cleaning and features, in 60-minute chunks |
| `run` | staging → stage segment → cleaning → R-peaks → CFAR → HEP → features (`--stage N3,R,W,light_sleep`) |
| `features` | recompute HEP, CFAR and all features from saved cleaned data, with no re-cleaning |
| `cohort` | merge every run's research table (long and wide) |
| `figures` · `dashboard` | regenerate figures, manifest and dashboard |
| `convert` | EDF / BrainVision / text → CSV, BrainVision or Parquet |

Common flags: `--csv`, `--jobs N`, `--threads N`, `--dry-run`, `--no-cfar`, `--ica`, `--hep-windows 200-400,400-600`,
`--hep-baseline=-200:-50`, `--sfreq`, `--unit`, `--reference-channels`, `-q`. The full reference is in [docs/REFERENCE.md](docs/REFERENCE.md).

## Contributing

Issues and pull requests are welcome. `cargo test --release --lib` must pass, and numerical changes must keep the
Python comparisons in `validation/` green. [AGENTS.md](AGENTS.md#working-on-this-repository) has the ground rules.
The README figures come from a real run via `docs/make_figures.py`.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. eeg4ai ports algorithms from, and
bundles model weights exported from, permissively licensed projects (MNE-Python, YASA, PyPREP, autoreject,
mne-icalabel, NeuroKit2 and others). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

<sub>All figures come from real eeg4ai output on synthetic recordings (`validation/make_synthetic_edf.py`). This repository contains no human data.</sub>
