<div align="center">

# nEEG4speed

<b>n</b>ative <b>EEG</b> <b>4</b> (for) <b>speed</b>

**EEG analysis for researchers and AI agents, as one fast binary.**
Raw recordings in (EDF, BrainVision or text). Cleaned EEG, research-ready feature tables, figures
and a dashboard out. **The same numbers as the standard Python stack** (MNE · YASA · PyPREP · AutoReject ·
NeuroKit2), **8× faster, with 3.4× less CPU time and half the memory.**

![Rust](https://img.shields.io/badge/Rust-stable-b7410e?logo=rust&logoColor=white)
![Speed](https://img.shields.io/badge/vs_Python-8.1%C3%97_faster-f47230)
![CPU](https://img.shields.io/badge/CPU-3.4%C3%97_less-f47230)
![Memory](https://img.shields.io/badge/memory-2%C3%97_less-f47230)
![Python parity](https://img.shields.io/badge/agreement_with_Python-%E2%89%A599.998%25-2ea44f)
![Inputs](https://img.shields.io/badge/in-EDF%20%C2%B7%20BrainVision%20%C2%B7%20CSV-6a4ce2)
![Outputs](https://img.shields.io/badge/out-Parquet%20%C2%B7%20CSV%20%C2%B7%20SVG%20%C2%B7%20HTML-257de0)
![License](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-lightgrey)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/headline-dark.png">
  <img src="docs/img/headline-light.png" width="100%" alt="Three big bar charts, Python against nEEG4speed over five benchmark workloads. Total time: 314 s against 39 s, 8.1 times faster. CPU time: 414 s against 121 s, 3.4 times less compute. Peak memory: 4.1 GiB against 2.0 GiB, 2 times less memory. Caption: 26 million output values compared, worst difference 1e-5 relative, every discrete decision identical.">
</picture>

<sub>Head-to-head on the same machine and recordings, both sides doing the same work ([method](bench/), [white paper](docs/whitepaper/neeg4speed-whitepaper.pdf)).</sub>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/accuracy-dark.png">
  <img src="docs/img/accuracy-light.png" width="100%" alt="Top: three scatter plots of nEEG4speed against Python values for cleaned EEG samples, HEP waveforms and recording features; every point lies on the identity line. Bottom: worst relative difference per output. Default mode: cleaned EEG at most 1e-5, HEP 2e-7, ECG-locked average 5e-15, recording features identical. With --exact: cleaned EEG identical, HEP and ECG-locked averages at most 5e-15, floating-point round-off.">
</picture>

<sub>Accuracy: 26 million output values compared one by one with the Python pipeline. Every discrete decision (sleep stages, segment, bad channels, rejected epochs, R-peaks) is identical. `--exact` is bit-identical on the cleaned EEG.</sub>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/cfar_morph-dark.gif">
  <img src="docs/img/cfar_morph-light.gif" width="820" alt="Animated HEP butterfly plot morphing from the uncleaned heartbeat-evoked potential, which has a large cardiac spike at the R-peak, to the CFAR-cleaned HEP, as CFA r² drops from 0.62 to 0.07">
</picture>

<sub>A heartbeat-evoked potential before and after nEEG4speed removes the patient's own cardiac-field artifact. Synthetic test recording.</sub>

</div>

---

**[White paper](docs/whitepaper/neeg4speed-whitepaper.pdf)** · **[Why](#why-nEEG4speed)** · **[Benchmarks](#benchmarks-time-compute-accuracy)** · **[Install](#install)** · **[Quick start](#quick-start)** · **[Inputs](#inputs)** · **[What you get](#what-you-get)** · **[Pipeline](#the-pipeline)** · **[CFAR](#patient-specific-cfar)** · **[Validation](#validated-against-python)** · **[Agents](#for-ai-agents)** · **[Commands](#commands)** · **[License](#license)**

## Why nEEG4speed

**The name.** nEEG4speed means **n**ative **EEG** **for** (**4**) **speed**. "Native" works on two levels. The
code is native, compiled Rust rather than interpreted Python. The numbers are native too: the algorithms are
numerically native ports of the reference Python implementations, so the results are the same.


- **One binary, no environment.** There is no Python, conda, MNE version pinning or model download. The sleep-staging and ICLabel models are compiled in.
- **The same numbers as the Python tools you trust.** Cleaning, staging and feature code are numerical ports of MNE, YASA, PyPREP, AutoReject, NeuroKit2, NetworkX and SciPy's pocketfft. Every discrete decision matches Python. Continuous outputs agree to at most 1e-5 relative by default, and with `--exact` the cleaned signals are bit-identical and the waveforms agree to about 1e-15 ([VALIDATION.md](VALIDATION.md)).
- **Fast and frugal.** Over the five benchmark workloads it is 8.1× faster in total than the Python pipeline, uses 3.4× less CPU time and about half the peak memory. Whole-recording feature extraction is 31× faster. Re-computing features from saved cleaned data takes about 2 s per recording.
- **Segment-local processing.** Channels that are only needed inside the analysed segment are filtered and resampled only there, on the exact full-length sample grid. This is the largest single saving. `--exact` turns it off for bit-for-bit audits ([details](VALIDATION.md#segment-local-processing-default-and---exact)).
- **Research-ready output.** You get one row per subject with about 500 documented features and units in the metadata, as Parquet and CSV, plus figures and a self-contained dashboard.
- **Made to be driven by agents.** Every run writes `manifest.json`, an index of what was produced. Tables carry their units and descriptions, and [AGENTS.md](AGENTS.md) maps tasks to commands.

## Benchmarks: time, compute, accuracy

Measured head to head on the same recordings and the same machine (4-core Xeon, 16 GiB), with both sides doing
the **same work**. Each figure is the median of 3 runs. [bench/](bench/) has the method, the raw
[results](bench/results.json) and the script to reproduce it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/speed-dark.png">
  <img src="docs/img/speed-light.png" width="100%" alt="Three bar charts comparing the Python reference with nEEG4speed per workload. Wall time: nEEG4speed is 4.8 to 31 times faster. CPU time: 2.2 to 11 times less. Peak memory: 1.7 to 2.4 times less.">
</picture>

<!-- bench:start -->
| workload (synthetic PSG) | Python | nEEG4speed | faster | CPU time | peak memory (GiB) | worst difference | `--exact` (difference) |
|---|---:|---:|---:|---:|---:|---:|---:|
| SYN · light sleep (1 rec · 2.0 h) | 35.5 s | 5.5 s | **6.5×** | 44 → 16 s | 2.2 → 1.0 | 9e-06 | 6.3 s (4e-15) |
| SYN · wake (1 rec · 2.0 h) | 39.9 s | 6.3 s | **6.3×** | 49 → 19 s | 2.2 → 1.0 | 8e-06 | 7.4 s (4e-15) |
| SYN2 · wake (1 rec · 2.5 h) | 69.2 s | 9.5 s | **7.3×** | 113 → 30 s | 4.1 → 1.7 | 4e-06 | 14.2 s (5e-15) |
| MULTI · light sleep (2 rec · 3.7 h) | 68.4 s | 14.3 s | **4.8×** | 103 → 47 s | 4.0 → 2.0 | 1e-05 | 13.4 s (3e-15) |
| FEAT · recording features (1 rec · 0.4 h) | 100.6 s | 3.2 s | **31.4×** | 105 → 9 s | 1.2 → 0.7 | 0 | same |
| **total** | **314 s** | **39 s** | **8.1×** | **414 → 121 s (3.4×)** | | | |

- **Leaving out Python's start-up** (interpreter and imports), nEEG4speed is still **6.8× faster**.
- **On a single thread** nEEG4speed is still 3.4× faster and uses 4.5× less CPU time, at 0.7–1.2 GiB peak memory.
- **With everything switched on,** nEEG4speed is still 4.4–5.4× faster than Python doing only staging, cleaning and HEP. Everything means patient-specific CFAR, about 500 research features, HRV, brain–heart coupling, figures, the dashboard and CSV.
- **At study scale:** extrapolating the measured per-hour rates linearly, sleep-stage processing of 1,000 overnight (8 h) recordings on one 4-core machine takes about 47 hours in Python and about 8 hours in nEEG4speed.
<!-- bench:end -->

### Scaling: recording length, stages, threads and channels

Benchmarks in the style of other Rust rewrites of Python tools (Polars, Ruff, uv): how the time grows with input size
and threads, and where it goes. Each point is a fresh synthetic recording (19 EEG channels, 512 Hz unless noted);
the numbers are in [bench/scaling.md](bench/scaling.md) and the harness is [bench/scaling.py](bench/scaling.py).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/scaling-dark.png">
  <img src="docs/img/scaling-light.png" width="100%" alt="Left: wall time against recording length from 1 to 6 hours. Python rises from 48 to 101 s, nEEG4speed from 6.5 to 15 s, nEEG4speed --exact from 8 to 24 s, nEEG4speed on one thread from 16 to 32 s. Middle: peak memory, Python 1.9 to 9.5 GiB, nEEG4speed 0.7 to 4.0 GiB. Right: speed-up over Python, 6.2 to 7.3 times for nEEG4speed and 4.2 to 6.0 times with --exact.">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/stages-dark.png">
  <img src="docs/img/stages-light.png" width="100%" alt="Per-stage time on a 6 hour recording. Read, filter and resample: Python 40.7 s, nEEG4speed 6.2 s, 6.6 times faster. Sleep staging: 18.1 s against 2.9 s, 6.1 times. Cleaning with PyPREP and AutoReject: 29.3 s against 5.0 s, 5.9 times. HEP: 0.7 s against 0.15 s, 4.8 times. Start-up and I/O: 11.8 s against 0.6 s.">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/threads-dark.png">
  <img src="docs/img/threads-light.png" width="100%" alt="Left: nEEG4speed speed-up over one thread on a 4 hour recording, 2.2 times on 4 threads (2.4 times with --exact), against the ideal line. Right: wall time against EEG channel count on a 2 hour recording, Python 31 to 56 s, nEEG4speed 4.0 to 8.8 s.">
</picture>

- **Throughput:** on a 6-hour recording nEEG4speed processes 24 hours of EEG per minute, against Python's 3.6.
- **Every stage is faster**, by 4.8–6.6×. Cleaning and HEP, which are exact ports, gain 5.9× and 4.8× from compiled, parallel code alone.
- **Not just threads:** on a single thread nEEG4speed is still 3.1× faster than Python on the 6-hour recording.
- **Memory grows half as fast:** 0.7 GiB per recorded hour, against Python's 1.5 GiB.

### Accuracy

Across the benchmark, **26 million output values** were compared one by one:

| output | compared | result |
|---|---|---|
| cleaned EEG segments | every sample, plus channel names and types | ≤ 1.1e-5 relative (largest at the segment's edge samples); **bit-identical** with `--exact` |
| HEP waveforms and ECG-locked averages | every value, plus channel order and polarity flips | ≤ 2e-7 relative; ≤ 5.4e-15 with `--exact` (round-off in the averaging) |
| R-peaks | every sample index | identical |
| recording feature rows | every column | identical |
| staging, segment choice, bad channels, rejected epochs | per decision ([validation suite](VALIDATION.md)) | identical |

A relative difference of 1e-5 means the values agree in their first 5 significant digits (99.999 %), far
below the noise floor of any EEG recording, and only at a few edge samples of the segment. With `--exact`
the agreement is 5e-15 (14 digits), about 20 million times smaller than float32 precision.

The full write-up of the method, the benchmark and why we see this as the new baseline for agent-driven EEG analysis
is the [white paper](docs/whitepaper/neeg4speed-whitepaper.pdf) ([HTML](docs/whitepaper/neeg4speed-whitepaper.html),
[Markdown](docs/whitepaper/neeg4speed-whitepaper.md)).

## Install

```bash
cargo install --git https://github.com/nircaf/nEEG4speed          # needs a Rust toolchain: https://rustup.rs
neeg4speed --help
```

Or build from source with `git clone https://github.com/nircaf/nEEG4speed && cd neeg4speed && cargo build --release`.
This gives `target/release/neeg4speed`.

## Quick start

```bash
# 1. what is in my data? (duration, sampling rate, EEG / ECG / EOG / EMG channels, warnings)
neeg4speed inspect data/

# 2a. clean every recording and extract features (any state: rest, task, sleep)
neeg4speed recordings data/ -o results --csv

# 2b. sleep-stage analysis: staging, longest N3/REM/wake/light-sleep streak, cleaning, HEP, HRV, brain-heart coupling
neeg4speed run data/ -o results --stage N3,R,W,light_sleep --csv --jobs 2

# 3. one table for the whole study
neeg4speed cohort -o results

# 4. compare groups using your clinical table (subject id, group, covariates, scores)
neeg4speed stats -f results -c clinical.csv -g diagnosis --covariates age,sex --correlate moca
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

Folders are searched recursively, and formats can be mixed. `neeg4speed convert in.edf out.csv` (or `.vhdr`, `.parquet`) converts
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
<sub>SVG figures exactly as nEEG4speed writes them (<code>figures/</code>), for synthetic test recordings. They follow the viewer's light or dark theme.</sub>

```
results/
├── manifest.json                     index of every output (kind, rows, columns, description): start here
├── dashboard.html                    self-contained, updates during long runs
├── figures/…/*.svg                   HEP, hypnogram, band power, power spectrum
├── results/<project>_<stage>/research_table.{parquet,csv}   one row per subject, ~500 features
├── cohort/research_table_{long,wide}.{parquet,csv}         whole study
├── segments/ · cleaned_segments/     cleaned EEG (one column per channel, volts)
├── hep/                              heartbeat-evoked potentials (cleaned, uncleaned, ECG-HEP, R-peaks)
├── features/{bandpower,pswe,hrv,hypnogram,sleep_stats,qc,cfar,hep,brain_heart,ica}/
├── stats/<group>/                    group comparison with clinical data (neeg4speed stats)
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
| Paroxysmal slow waves | `pswe_` | PSWE per channel and multichannel (global): rate per minute, % of time, duration, event median power frequency, spatial extent; event tables with onset / offset |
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

## Group statistics with clinical data

Give `neeg4speed stats` a clinical table (CSV, TSV or Parquet: one row per subject with an id that
matches `patient_id`, a group column, and any covariates or clinical scores) and it runs the group
comparison and writes a report you can build a paper on.

```bash
neeg4speed stats -f results -c clinical.csv -g diagnosis                     # two or more groups
neeg4speed stats -f results -c clinical.csv -g diagnosis --control HC \
    --covariates age,sex --correlate moca,disease_duration                    # adjusted + correlations
neeg4speed stats -f results -c visits.csv -g visit --pair-by subject --groups pre,post   # paired
```

<table>
<tr>
<td width="50%"><img src="docs/img/example_stats_volcano.svg" alt="Volcano plot: Hedges' g against minus log10 p for every feature, FDR-significant features in blue"></td>
<td width="50%"><img src="docs/img/example_stats_forest.svg" alt="Forest plot: Hedges' g with 95 % confidence intervals for the top features"></td>
</tr>
</table>
<sub>Figures from <code>stats</code> on a synthetic cohort (40 controls, 35 patients).</sub>

**What it does, per sleep stage and per feature:**

| step | method |
|---|---|
| descriptives | n, mean ± SD, median [IQR] per group |
| assumptions | Shapiro-Wilk per group (or on paired differences), Brown-Forsythe variance test |
| two groups | Welch t-test or Mann-Whitney U; Hedges' g (95 % CI) or rank-biserial r (95 % CI) |
| three or more groups | Welch ANOVA or Kruskal-Wallis; ω² or ε²; pairwise post hoc, Holm-corrected |
| paired / pre-post | paired t-test or Wilcoxon signed-rank; Cohen's dz or matched-pairs rank-biserial r |
| covariates | ANCOVA: feature ~ group + covariates (OLS, F test vs covariates-only model, partial η², adjusted difference with 95 % CI) |
| clinical scores | Spearman ρ of every feature with every `--correlate` variable |
| multiple comparisons | Benjamini-Hochberg FDR across features (plus within family, and Holm) |
| Table 1 | demographics and clinical variables by group: t / ANOVA, Mann-Whitney / Kruskal-Wallis, χ² / Fisher exact |

The test for each feature is chosen from its distribution (`--test auto`, the default), or fixed with
`--test parametric|nonparametric`. Per-channel columns are left out unless you pass `--per-channel`,
which keeps the multiple-comparison burden reasonable.

**Outputs** (`results/stats/<group>/`): `feature_stats.{csv,parquet}` (every test and effect size
for every feature), `table1.csv`, `posthoc.csv`, `correlations.csv`, `matching.csv` (ids found in only
one table), `figures/*.svg` (volcano, forest, distributions, correlations), `stats.json`, `report.html`,
and `report.md` with draft **Methods** and **Results** paragraphs plus Tables 1 and 2.

**Checked against scipy and statsmodels:** `validation/validate_stats.py` recomputes every reported
statistic on synthetic cohorts (two groups with covariates, three groups, paired, small samples with
ties). 695 of 695 values agree to within 1e-6.

## Paroxysmal slow wave events (PSWE)

PSWE are stretches of cortical slowing linked to blood-brain barrier dysfunction, epilepsy and
cognitive decline (Milikovsky et al., *Sci. Transl. Med.* 2019). nEEG4speed detects them in every
cleaned segment:

1. 2-s windows every 1 s; Welch spectrum over 1–40 Hz; the window's **median power frequency**;
2. a window is slow below **6 Hz**; a run of slow windows lasting **≥ 5 s** is a channel event;
3. a **global** event is a period when at least 25 % of channels (minimum 2) are in an event at once.

Each recording gets `features/pswe/…/<id>_pswe_{events,global,windows}.parquet`, and its research row
gets `pswe_*` columns: event rate, % of time, durations, event frequency, spatial extent, the global
measures and the rate per channel. Every parameter can be changed (`--pswe-threshold`,
`--pswe-min-duration`, `--pswe-window 2:1`, `--pswe-frequency median|mean`, `--pswe-min-channels`)
and is stored in the file metadata.

PSWE are defined for awake EEG: compare groups on the `W` stage (`run --stage W`). Sleep slow waves
fall below 6 Hz by nature, so during N2 and N3 almost every window counts as slow. The legacy
mean-power-frequency PSWE measures of the `recordings` command are unchanged.

## Patient-specific CFAR

The heart's electric field reaches the scalp differently in every person. nEEG4speed estimates it from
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
| cleaned signal vs Python | ≤ 1.1e-5 relative by default; **bit-identical** with `--exact` |
| HEP and ECG-HEP waveforms | ≤ 2e-7 relative by default; ≤ 5.4e-15 with `--exact` |
| R-peaks, bad channels, rejected epochs, chosen segment, log lines | identical |
| recording-level feature rows | identical columns, dtypes and values |

The per-stage checks (filters, FFT, YASA features, PyPREP detectors, AutoReject thresholds, ICA, HRV, network metrics) are listed in [VALIDATION.md](VALIDATION.md).
Use `--reference-channels` for exact parity on recordings with 10-10 labels (T7, FC1, …). By default nEEG4speed also
uses those labels, which the reference pipeline ignores. The comparison harness is in `validation/`, and the method and results are in [VALIDATION.md](VALIDATION.md).

## For AI agents

nEEG4speed is designed to be called by an agent with no prior knowledge of the output layout:

1. `neeg4speed inspect DIR --json` tells it what the data is.
2. It runs `recordings` or `run` with `--csv`.
3. It reads `OUT/manifest.json`, whose `start_here` lists the research tables and dashboard, and each file's `kind`, `rows`, `columns` and `description`.
4. Units are in each Parquet file's `neeg4speed.units` metadata.

[AGENTS.md](AGENTS.md) has the task → command table and the reporting rules (for example, check `status` before using a subject's features). [llms.txt](llms.txt) is the short index.

## Commands

| command | does |
|---|---|
| `inspect` | overview of recordings; flags files without ECG (`--json`, `--line-freq`) |
| `recordings` | whole-recording cleaning and features, in 60-minute chunks |
| `run` | staging → stage segment → cleaning → R-peaks → CFAR → HEP → features (`--stage N3,R,W,light_sleep`) |
| `features` | recompute HEP, CFAR and all features from saved cleaned data, with no re-cleaning |
| `cohort` | merge every run's research table (long and wide) |
| `stats` | join clinical data and compare groups: tests, effect sizes, ANCOVA, paired, correlations, FDR, Table 1, report |
| `figures` · `dashboard` | regenerate figures, manifest and dashboard |
| `convert` | EDF / BrainVision / text → CSV, BrainVision or Parquet |

Common flags: `--csv`, `--jobs N`, `--threads N`, `--dry-run`, `--no-cfar`, `--ica`, `--hep-windows 200-400,400-600`,
`--hep-baseline=-200:-50`, `--sfreq`, `--unit`, `--reference-channels`, `-q`. The full reference is in [docs/REFERENCE.md](docs/REFERENCE.md).

## Contributing

Issues and pull requests are welcome. `cargo test --release --lib` must pass, and numerical changes must keep the
Python comparisons in `validation/` green. [AGENTS.md](AGENTS.md#working-on-this-repository) has the ground rules.
The README figures come from a real run via `docs/make_figures.py`.

## Citing

If you use nEEG4speed in your research, please cite it. [CITATION.cff](CITATION.cff) has the details (GitHub's "Cite this
repository" button reads it). The software paper is in [paper/](paper/), and the
[white paper](docs/whitepaper/neeg4speed-whitepaper.pdf) has the full method and benchmark.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. nEEG4speed ports algorithms from, and
bundles model weights exported from, permissively licensed projects (MNE-Python, YASA, PyPREP, autoreject,
mne-icalabel, NeuroKit2 and others). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

<sub>All figures come from real nEEG4speed output on synthetic recordings (`validation/make_synthetic_edf.py`). This repository contains no human data.</sub>
