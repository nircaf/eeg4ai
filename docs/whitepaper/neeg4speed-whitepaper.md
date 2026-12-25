---
title: "nEEG4speed (native EEG for speed): Python-exact EEG analysis at native speed"
subtitle: "A new baseline for EEG analysis by AI agents and LLM tools"
author:
  - "Nir Cafri^1,3^"
  - "Felix Benninger^2,3^"
  - "Pablo Blinder^1,2^"
date: "2026-12-24"
---

::: affil
^1^ Department of Neurobiology, School of Neurobiology, Biochemistry and Biophysics, George S. Wise Faculty of Life
Sciences, Tel Aviv University, Tel Aviv, Israel · ^2^ Sagol School of Neuroscience, Tel Aviv University, Tel Aviv,
Israel · ^3^ Department of Neurology, Rabin Medical Center, Beilinson Hospital and Tel Aviv University, Petah Tikva,
Israel
:::

## Abstract

The name nEEG4speed stands for **n**ative **EEG** **4** (for) **speed**.

EEG research runs on a mature Python stack: MNE-Python, YASA, PyPREP, AutoReject and NeuroKit2. That stack
was built for a person at a notebook. It is not built for an AI agent that has to analyse hundreds of recordings
unattended, report the results with their units, and be checked afterwards. **nEEG4speed** re-implements that stack as one
compiled binary. Its numerical routines (FFT, filters, resampling, robust statistics, random number generation,
linear algebra) are ports of the Python libraries' own algorithms, so it reproduces their results value for value.
Its outputs (Parquet and CSV tables carrying units, SVG figures and a machine-readable manifest) are designed to be
read by both people and language models.

On five sleep-EEG workloads, with both pipelines doing the same work on the same machine, nEEG4speed is
**8.1× faster end to end**. It uses **3.4× less CPU time** and **2.0× less peak
memory**. Whole-recording feature extraction is 31× faster. Across 26 million compared output
values, the worst difference from Python is 1e-05 relative (≥ 99.998 % agreement), and every
discrete decision is identical: sleep stages, the selected segment, bad channels, rejected epochs and R-peaks. The
`--exact` mode is 5.2× faster than Python and agrees to 5e-15, which is floating-point round-off.

We argue that this combination should be the new baseline for EEG analysis by AI agents and LLM-based tools:
reference-grade numbers, deterministic outputs, no environment to manage, and results an agent can index and cite.

![nEEG4speed vs the Python reference: total time, CPU time and peak memory over five workloads, with the accuracy of the results.](../img/headline-light.png)

## 1. Why EEG analysis needs a new baseline

### 1.1 The Python stack is the reference, and the bottleneck

Most published EEG pipelines are built from a small set of Python packages:
- MNE-Python for I/O, filtering, resampling and epoching [1];
- YASA for automatic sleep staging [2];
- PREP / PyPREP for robust referencing and bad-channel detection [3, 4];
- AutoReject for data-driven epoch rejection [5];
- NeuroKit2 for ECG and heart-rate variability [6];
- ICLabel and Picard for ICA-based artifact removal [7, 8].

These tools are well validated, and their outputs are what reviewers expect. They are also slow and heavy:
- a single overnight recording takes minutes;
- memory peaks at several gigabytes;
- reproducing a result depends on exact package versions and BLAS builds.

### 1.2 AI agents change the requirements

Researchers increasingly delegate analysis to AI agents: language-model systems that plan, call tools and report.
An agent analysing EEG needs:

1. **One callable tool, not an environment.** Installing and pinning a scientific Python stack is a frequent source of
   failures for autonomous agents.
2. **Throughput.** Agents iterate. They inspect, run, check and rerun, often over whole cohorts. Every minute of
   compute per recording is multiplied by the number of iterations.
3. **Deterministic, verifiable numbers.** An agent's conclusions are only as trustworthy as the numbers it read.
   They must match the accepted reference implementation and be identical from run to run.
4. **Self-describing outputs.** The agent must find the result tables, know what every column means and its unit,
   and know which subjects failed and why, without reading source code.

No existing EEG toolkit is built around all four. nEEG4speed is.

### 1.3 Related work: Rust rewrites of Python tools

nEEG4speed follows a pattern that has reshaped several parts of the Python ecosystem: a performance-critical core is
rewritten in Rust, its behaviour is pinned to the incumbent tool, and the result is offered as a drop-in
replacement. Examples include:
- **Polars**, a DataFrame library [11];
- **Ruff**, a linter and formatter [12];
- **uv**, a package installer [13];
- Hugging Face **tokenizers** [14];
- **pydantic-core**, the validation engine behind Pydantic v2 [15].

These projects benchmark their claims in a recognisable way, and we follow it:
1. end-to-end time against the incumbent on the same inputs and machine;
2. how that time scales with input size and with the number of threads;
3. a per-operation or per-query breakdown showing where the gains come from;
4. memory use.

EEG analysis has not yet had such a rewrite. Its established tools (MNE-Python [1], EEGLAB [10], FieldTrip, Brainstorm) are
written in Python or MATLAB, and the speed of their pipelines is rarely reported. nEEG4speed adds one property those
rewrites seldom need but science does: equivalence with the incumbent is checked value by value, not only through
its test suite.

## 2. Design

### 2.1 Numerical fidelity by construction

nEEG4speed does not approximate the Python libraries. It ports their algorithms, including the details that decide the
last bits of a floating-point result:

- **FFT:** a line-by-line port of pocketfft, the FFT library inside NumPy and SciPy. It covers mixed-radix
  passes, the generic odd-factor passes and Bluestein's algorithm, so every transform length gives the same bits as
  `scipy.fft`.
- **Reductions:** NumPy's pairwise summation, with 8-way unrolled leaves and 8192-element blocks, wherever the
  reference calls `np.sum` or `np.mean`. Complex products use FMA-based rounding to match NumPy's SIMD loops.
- **Randomness:** an MT19937 port, so RANSAC channel subsets and the cross-validation splits match the reference
  exactly.
- **Filters and resampling:**
  - MNE's FIR design (firwin, Hamming window), overlap-add filtering and `npad='auto'` FFT resampling;
  - SciPy's `filtfilt` and `lfilter_zi` semantics;
  - the exact reflection padding used at each step.
- **Models:** YASA's LightGBM staging models and ICLabel's network are exported and evaluated natively, with no
  runtime download.

Every stage was checked against the reference on its own (`validation/`): filters, FFT, YASA features and
probabilities, PyPREP detectors, AutoReject thresholds, ICA, HRV indices and network metrics. The pipeline was then
checked end to end.

### 2.2 Inputs and outputs designed for agents

| | |
|---|---|
| **inputs** | EDF/EDF+/BDF, BrainVision (`.vhdr`/`.eeg`/`.vmrk`), CSV/TSV/TXT with optional time column and `# sfreq` header |
| **tables** | Parquet (and CSV with `--csv`), with units and column descriptions in the file metadata |
| **figures** | SVG per subject (HEP, hypnogram, band power, spectrum), light/dark aware |
| **index** | `manifest.json`: every output with its kind, rows, columns, description and a `start_here` list |
| **status** | per-subject status and reason (`no_ecg`, `no_stage`, …) before any feature is used |
| **agent docs** | `AGENTS.md` maps tasks to commands and gives the reporting rules; `llms.txt` is the short index |

A typical agent session is three tool calls:
1. `neeg4speed inspect DIR --json`
2. `neeg4speed run DIR -o OUT --csv`
3. read `OUT/manifest.json`, then the research table it points to (one row per subject, about 500 documented features).

The agent never writes signal-processing code, so it never introduces its own bugs into the numbers.

## 3. Where the speed comes from

### 3.1 Compiled, parallel, allocation-aware code

Native code removes the interpreter overhead, but most of the gain is structural:
- channels, candidate electrodes, cross-validation folds and RANSAC windows are processed in parallel (rayon);
- FFT plans are shared between threads;
- resampling runs in place on the transform's packed output, with no complex intermediate arrays;
- each channel is freed as soon as it has been resampled.

### 3.2 Exact restructurings

Several hot loops were rewritten so that every output value is computed with exactly the same operations in the
same order, but in a cache- and SIMD-friendly layout. The results are unchanged to the last bit:

- **RANSAC:** predictions are computed contiguously per channel and the medians are taken from a small buffer. The
  strided 10 MB buffer per window is gone. **2.0× faster.**
- **PyPREP's 101-tap `filtfilt`:** eight outputs are computed side by side, each keeping its own summation order.
  **3× faster.**
- **AutoReject's consensus grid:** consensus levels that select the same set of good epochs share one loss
  evaluation.

### 3.3 Segment-local processing

The sleep pipeline filters and resamples **every channel over the whole night**, but only the staging channels
(central EEG, EOG, EMG) are used over the whole night. Every other EEG channel is used only inside the selected
segment, typically 15–20 minutes out of several hours. By default nEEG4speed processes those channels over that
segment plus 300 s of real data on each side:

- **Filters.** The FIR filters (notch and band-pass) reach about 7 s, so inside the window they give the same values
  as the full-length path.
- **Resampling.** MNE's FFT resampling is global in principle. Its output grid is placed by rounding
  `ratio × pad`. For a ratio p/q, the grid's sub-sample offset depends only on the left padding modulo 2q. nEEG4speed
  pads each window congruently and starts it on a whole second, so the window's samples fall **exactly** on the
  full-length grid.
- **What remains.** The only remaining effect is from data more than 300 s away. It changes the cleaned signal by a
  median of about 1e-9, and by at most 1e-05 at the segment edges.
- **Fallback.** Recordings whose rate is not 256·2ᵏ Hz (for example 500 Hz), where no window can reproduce the
  grid, use the exact full-length path automatically. `--exact` forces it everywhere.

On the 19-channel benchmark recording this step alone cuts preprocessing time by about 2.5× and peak memory by about a
third.

## 4. Evaluation

### 4.1 Method

`bench/benchmark.py` runs the Python reference pipeline and nEEG4speed on the same recordings and machine
(Intel(R) Xeon(R) Processor @ 2.60GHz, 4 cores, 16 GiB RAM). Each timing is the median of 3 runs. The Python side is the original research pipeline:
- `HEP_parquet_generation` (YASA staging, streak selection, PyPREP + AutoReject cleaning);
- the HEP worker (R-peaks, heartbeat-evoked potential, ECG-locked average);
- `edf_cleaning` (whole-recording cleaning and features).

nEEG4speed runs the same steps, with its own additions to the pipeline turned off (`--reference-channels --skip-features`
and no extra HEP cleaning).

For each side we measure:
- **wall time**, including Python's interpreter start-up;
- **CPU time** over the whole process tree;
- **peak resident memory.**

The Python pipeline then runs once more with every intermediate captured, and its outputs are compared with nEEG4speed's
value by value:
- every cleaned EEG sample;
- every HEP and ECG-HEP value;
- every R-peak index;
- every recording feature;
- the channel names, types, orders and polarity flips.

The recordings are synthetic polysomnograms generated deterministically by `bench/make_data.sh`: 2–3.7 hours, 12–19
EEG channels, 256–512 Hz, with 50 or 60 Hz line noise.

### 4.2 Results

| workload | Python | nEEG4speed | faster | nEEG4speed --exact | CPU (Python → nEEG4speed) | peak memory (GiB) | worst rel. difference |
|---|---:|---:|---:|---:|---:|---:|---:|
| SYN · light sleep<br><small>1 rec · 2.0 h</small> | 35.5 s | 5.5 s | **6.5×** | 6.3 s | 44 → 16 s | 2.2 → 1.0 | 9e-06 |
| SYN · wake<br><small>1 rec · 2.0 h</small> | 39.9 s | 6.3 s | **6.3×** | 7.4 s | 49 → 19 s | 2.2 → 1.0 | 8e-06 |
| SYN2 · wake<br><small>1 rec · 2.5 h</small> | 69.2 s | 9.5 s | **7.3×** | 14.2 s | 113 → 30 s | 4.1 → 1.7 | 4e-06 |
| MULTI · light sleep<br><small>2 rec · 3.7 h</small> | 68.4 s | 14.3 s | **4.8×** | 13.4 s | 103 → 47 s | 4.0 → 2.0 | 1e-05 |
| FEAT · recording features<br><small>1 rec · 0.4 h</small> | 100.6 s | 3.2 s | **31.4×** | – | 105 → 9 s | 1.2 → 0.7 | 0 |

![Wall time, CPU time and peak memory per workload.](../img/speed-light.png)

- **Totals.** Over all workloads nEEG4speed takes 39 s against Python's 314 s. Leaving out Python's
  start-up (interpreter and imports), nEEG4speed is still 6.8× faster.
- **One thread.** Restricted to a single thread, nEEG4speed is still 3.4× faster than Python.
- **Full analysis.** With everything enabled, nEEG4speed still finishes before Python finishes the reduced pipeline.
  Everything means about 500 research features, HRV, brain–heart coupling, figures, the dashboard and CSV.
- **At study scale.** Extrapolating linearly, sleep-stage processing of 1,000 overnight recordings on one 4-core
  machine drops from about 47 hours to about 8 hours.

![Accuracy: nEEG4speed against Python for cleaned EEG, HEP waveforms and recording features (top); worst relative difference per output (bottom).](../img/accuracy-light.png)

**Accuracy.** In the default mode, 26 million output values agree with Python to within 1e-05
relative (≥ 99.998 %). Every discrete decision is identical: the staging electrode and stage counts, the selected
segment, the bad channels from every detector, the AutoReject thresholds and rejected epochs, the R-peaks and the
HEP polarity flips. In `--exact` mode the cleaned signals are bit-identical. The HEP and ECG-locked averages differ by
at most 5e-15, about 25 times float64 machine epsilon, which comes from the summation order inside the
averaging.

### 4.3 Scaling with recording length, channels and threads

`bench/scaling.py` generates recordings of 1 to 6 hours and with 6 to 19 EEG channels, and runs both pipelines on
each, recording the time spent in every stage. nEEG4speed is also run with 1 to 4 threads.

![Wall time, peak memory and speed-up against recording length (19 EEG channels, 512 Hz).](../img/scaling-light.png)

| length | Python | nEEG4speed | faster | nEEG4speed --exact | nEEG4speed, 1 thread | peak memory (GiB) |
|---:|---:|---:|---:|---:|---:|---:|
| 1 h | 47.9 s | 6.5 s | **7.3×** | 7.9 s | 16.4 s | 1.9 → 0.7 |
| 2 h | 58.2 s | 9.4 s | **6.2×** | 11.6 s | 19.7 s | 3.5 → 1.2 |
| 4 h | 73.7 s | 11.1 s | **6.6×** | 17.3 s | 25.8 s | 6.7 → 2.3 |
| 6 h | 100.7 s | 14.9 s | **6.8×** | 24.2 s | 32.5 s | 9.5 → 4.0 |

- **Throughput.** On the 6 h recording nEEG4speed processes 24.2 hours of EEG per minute, against Python's
  3.6. That is 6.8× faster, with 2.4× less peak memory.
- **How the cost grows.** Both pipelines have a whole-night part (reading, filtering, resampling, staging), which grows
  linearly with length, and a segment part (cleaning, HEP), which does not, because the segment is capped at 20
  minutes. Python's whole-night part grows by 10.0 s per recorded hour and nEEG4speed's by 1.4 s.
- **Memory.** Python's peak memory grows by 1.5 GiB per recorded hour and nEEG4speed's by 0.7 GiB.
  A 6-hour recording needs 9.5 GiB in Python and 4.0 GiB in nEEG4speed.

![Where the time goes: per-stage time on the longest recording, Python against nEEG4speed.](../img/stages-light.png)

**Per stage.** Every stage is faster, from 4.8× to 6.6×:

| stage | Python | nEEG4speed | faster |
|---|---:|---:|---:|
| read + filter + resample | 40.7 s | 6.16 s | **6.6×** |
| sleep staging | 18.1 s | 2.95 s | **6.1×** |
| cleaning (PyPREP + AutoReject) | 29.3 s | 4.97 s | **5.9×** |
| HEP (R-peaks + averaging) | 0.7 s | 0.15 s | **4.8×** |

The largest gain is in reading, filtering and resampling (6.6×). That stage combines native code with
segment-local processing (Section 3.3). Cleaning and HEP are exact ports of the same algorithms, so their gains
(5.9× and 4.8×) are those of compiled, parallel code alone.

![Thread scaling on the 4 h recording (left) and channel-count scaling on a 2 h recording (right).](../img/threads-light.png)

- **Threads.** On 4 threads nEEG4speed is 2.2× faster than on one; with `--exact` the gain is 2.4×. Even on
  one thread it is 3.1× faster than Python on the 6 h recording, so the gains are not only
  parallelism.
- **Channels.** Going from 6 to 19 EEG channels on a 2 h recording costs Python 25.8 s more and
  nEEG4speed 4.8 s more.

## 5. A baseline for agent-driven EEG analysis

We propose nEEG4speed as **the new baseline for EEG analysis performed by AI agents and LLM tools**. Three properties
make that case:

- **Reference-grade.** Its numbers are the established Python stack's numbers. A result produced by an agent with
  nEEG4speed can be defended with the same citations as a hand-written MNE/YASA/PyPREP/AutoReject analysis, and checked
  bit for bit with `--exact`.
- **Operable.** One static binary, with no environment, model download or notebook. Its JSON inspection, manifest,
  per-subject status and unit metadata are designed for a model to read, so an agent can run a cohort analysis in a
  handful of tool calls and cite exactly which file and column each number came from.
- **Efficient.** It is 8.1× faster with 3.4× less CPU, so the iterate-inspect-rerun loop that agents
  depend on costs minutes instead of hours. The same efficiency makes routine reanalysis of whole cohorts affordable
  on a laptop.

We invite tool builders to expose nEEG4speed to their agents. We invite EEG researchers to use nEEG4speed's outputs as the
common format against which agent-generated analyses are compared. When an agent reports an EEG result, the question
"would the reference pipeline have produced the same number?" should have a checkable answer.

## 6. Limitations

- The end-to-end comparison uses synthetic recordings, so that the benchmark can be redistributed and reproduced.
  Real recordings exercise more of the decision logic (more bad channels, more rejected epochs). The per-stage tests
  cover those paths, but agreement should be confirmed on real data in each new study.
- Equivalence is established against specific versions (MNE 1.13, YASA 0.6.5, PyPREP 0.9, AutoReject 0.5,
  NeuroKit2 0.3). Changes in those packages are not followed automatically.
- Segment-local processing applies at 256·2ᵏ Hz. Other rates use the exact path and get the smaller gain.
- The Python reference pipeline used for the head-to-head benchmark is research code that is not distributed with
  nEEG4speed. The comparison scripts are, and they run against any copy of it.

## 7. Availability

nEEG4speed is open source under MIT or Apache-2.0 at <https://github.com/nircaf/nEEG4speed>. The benchmark, its raw
results and the scripts that produced every figure in this paper are in `bench/` and `docs/`.

## References

1. Gramfort A, et al. MEG and EEG data analysis with MNE-Python. *Frontiers in Neuroscience* 7:267 (2013).
2. Vallat R, Walker MP. An open-source, high-performance tool for automated sleep staging. *eLife* 10:e70092 (2021).
3. Bigdely-Shamlo N, et al. The PREP pipeline: standardized preprocessing for large-scale EEG analysis. *Frontiers in Neuroinformatics* 9:16 (2015).
4. Appelhoff S, et al. PyPREP: a Python implementation of the PREP pipeline. Software, <https://github.com/sappelhoff/pyprep>.
5. Jas M, et al. Autoreject: automated artifact rejection for MEG and EEG data. *NeuroImage* 159:417–429 (2017).
6. Makowski D, et al. NeuroKit2: a Python toolbox for neurophysiological signal processing. *Behavior Research Methods* 53:1689–1696 (2021).
7. Pion-Tonachini L, Kreutz-Delgado K, Makeig S. ICLabel: an automated electroencephalographic independent component classifier, dataset, and website. *NeuroImage* 198:181–197 (2019).
8. Ablin P, Cardoso J-F, Gramfort A. Faster independent component analysis by preconditioning with Hessian approximations. *IEEE Transactions on Signal Processing* 66(15):4040–4049 (2018).
9. Kemp B, et al. A simple format for exchange of digitized polygraphic recordings. *Electroencephalography and Clinical Neurophysiology* 82:391–393 (1992).
10. Delorme A, Makeig S. EEGLAB: an open source toolbox for analysis of single-trial EEG dynamics including independent component analysis. *Journal of Neuroscience Methods* 134:9–21 (2004).
11. Vink R, et al. Polars: DataFrames for the new era. Software, <https://github.com/pola-rs/polars>.
12. Astral. Ruff: an extremely fast Python linter and code formatter, written in Rust. Software, <https://github.com/astral-sh/ruff>.
13. Astral. uv: an extremely fast Python package and project manager, written in Rust. Software, <https://github.com/astral-sh/uv>.
14. Hugging Face. Tokenizers: fast state-of-the-art tokenizers optimized for research and production. Software, <https://github.com/huggingface/tokenizers>.
15. Pydantic. pydantic-core: core validation logic for Pydantic, written in Rust. Software, <https://github.com/pydantic/pydantic-core>.
