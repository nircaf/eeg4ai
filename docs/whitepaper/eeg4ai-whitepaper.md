---
title: "eeg4ai: Python-exact EEG analysis at native speed"
subtitle: "A new baseline for EEG analysis by AI agents and LLM tools"
author: "The eeg4ai contributors"
date: "2026-12-24"
---

## Abstract

EEG research runs on a mature Python stack: MNE-Python, YASA, PyPREP, AutoReject and NeuroKit2. That stack
was built for a person at a notebook. It is not built for an AI agent that has to analyse hundreds of recordings
unattended, report the results with their units, and be checked afterwards. **eeg4ai** re-implements that stack as one
compiled binary. Its numerical routines (FFT, filters, resampling, robust statistics, random number generation,
linear algebra) are ports of the Python libraries' own algorithms, so it reproduces their results value for value.
Its outputs (Parquet and CSV tables carrying units, SVG figures and a machine-readable manifest) are designed to be
read by both people and language models.

On five sleep-EEG workloads, with both pipelines doing the same work on the same machine, eeg4ai is
**8.1× faster end to end**. It uses **3.4× less CPU time** and **2.0× less peak
memory**. Whole-recording feature extraction is 31× faster. Across 26 million compared output
values, the worst difference from Python is 1e-05 relative (≥ 99.998 % agreement), and every
discrete decision is identical: sleep stages, the selected segment, bad channels, rejected epochs and R-peaks. The
`--exact` mode is 5.2× faster than Python and agrees to 5e-15, which is floating-point round-off.

We argue that this combination should be the new baseline for EEG analysis by AI agents and LLM-based tools:
reference-grade numbers, deterministic outputs, no environment to manage, and results an agent can index and cite.

![eeg4ai vs the Python reference: total time, CPU time and peak memory over five workloads, with the accuracy of the results.](../img/headline-light.png)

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

No existing EEG toolkit is built around all four. eeg4ai is.

## 2. Design

### 2.1 Numerical fidelity by construction

eeg4ai does not approximate the Python libraries. It ports their algorithms, including the details that decide the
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
1. `eeg4ai inspect DIR --json`
2. `eeg4ai run DIR -o OUT --csv`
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
segment, typically 15–20 minutes out of several hours. By default eeg4ai processes those channels over that
segment plus 300 s of real data on each side:

- **Filters.** The FIR filters (notch and band-pass) reach about 7 s, so inside the window they give the same values
  as the full-length path.
- **Resampling.** MNE's FFT resampling is global in principle. Its output grid is placed by rounding
  `ratio × pad`. For a ratio p/q, the grid's sub-sample offset depends only on the left padding modulo 2q. eeg4ai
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

`bench/benchmark.py` runs the Python reference pipeline and eeg4ai on the same recordings and machine
(Intel(R) Xeon(R) Processor @ 2.60GHz, 4 cores, 16 GiB RAM). Each timing is the median of 3 runs. The Python side is the original research pipeline:
- `HEP_parquet_generation` (YASA staging, streak selection, PyPREP + AutoReject cleaning);
- the HEP worker (R-peaks, heartbeat-evoked potential, ECG-locked average);
- `edf_cleaning` (whole-recording cleaning and features).

eeg4ai runs the same steps (`--reference-channels --no-cfar --skip-features`).

For each side we measure:
- **wall time**, including Python's interpreter start-up;
- **CPU time** over the whole process tree;
- **peak resident memory.**

The Python pipeline then runs once more with every intermediate captured, and its outputs are compared with eeg4ai's
value by value:
- every cleaned EEG sample;
- every HEP and ECG-HEP value;
- every R-peak index;
- every recording feature;
- the channel names, types, orders and polarity flips.

The recordings are synthetic polysomnograms generated deterministically by `bench/make_data.sh`: 2–3.7 hours, 12–19
EEG channels, 256–512 Hz, with 50 or 60 Hz line noise.

### 4.2 Results

| workload | Python | eeg4ai | faster | eeg4ai --exact | CPU (Python → eeg4ai) | peak memory (GiB) | worst rel. difference |
|---|---:|---:|---:|---:|---:|---:|---:|
| SYN · light sleep<br><small>1 rec · 2.0 h</small> | 35.5 s | 5.5 s | **6.5×** | 6.3 s | 44 → 16 s | 2.2 → 1.0 | 9e-06 |
| SYN · wake<br><small>1 rec · 2.0 h</small> | 39.9 s | 6.3 s | **6.3×** | 7.4 s | 49 → 19 s | 2.2 → 1.0 | 8e-06 |
| SYN2 · wake<br><small>1 rec · 2.5 h</small> | 69.2 s | 9.5 s | **7.3×** | 14.2 s | 113 → 30 s | 4.1 → 1.7 | 4e-06 |
| MULTI · light sleep<br><small>2 rec · 3.7 h</small> | 68.4 s | 14.3 s | **4.8×** | 13.4 s | 103 → 47 s | 4.0 → 2.0 | 1e-05 |
| FEAT · recording features<br><small>1 rec · 0.4 h</small> | 100.6 s | 3.2 s | **31.4×** | – | 105 → 9 s | 1.2 → 0.7 | 0 |

![Wall time, CPU time and peak memory per workload.](../img/speed-light.png)

- **Totals.** Over all workloads eeg4ai takes 39 s against Python's 314 s. Leaving out Python's
  start-up (interpreter and imports), eeg4ai is still 6.8× faster.
- **One thread.** Restricted to a single thread, eeg4ai is still 3.4× faster than Python.
- **Full analysis.** With everything enabled, eeg4ai still finishes before Python finishes the reduced pipeline.
  Everything means patient-specific CFAR, about 500 research features, HRV, brain–heart coupling, figures, the
  dashboard and CSV.
- **At study scale.** Extrapolating linearly, sleep-stage processing of 1,000 overnight recordings on one 4-core
  machine drops from about 47 hours to about 8 hours.

![Accuracy: eeg4ai against Python for cleaned EEG, HEP waveforms and recording features (top); worst relative difference per output (bottom).](../img/accuracy-light.png)

**Accuracy.** In the default mode, 26 million output values agree with Python to within 1e-05
relative (≥ 99.998 %). Every discrete decision is identical: the staging electrode and stage counts, the selected
segment, the bad channels from every detector, the AutoReject thresholds and rejected epochs, the R-peaks and the
HEP polarity flips. In `--exact` mode the cleaned signals are bit-identical. The HEP and ECG-locked averages differ by
at most 5e-15, about 25 times float64 machine epsilon, which comes from the summation order inside the
averaging.

## 5. Beyond the reference: patient-specific CFAR

eeg4ai's default HEP pipeline goes beyond the reference with a **patient-specific cardiac-field artifact removal
(CFAR)**:
1. The scalp topography of each subject's cardiac field is estimated from their own ECG-locked EEG average, as its
   first spatial singular vector.
2. That pattern is projected out of the EEG before the heartbeat-evoked potential is averaged [9].

The uncleaned, Python-identical HEP is always kept next to the cleaned one, and the CFAR effect is reported per
subject (CFA r² before and after, and the fraction of EEG variance removed).

![Patient-specific CFAR: the subject's cardiac-field topography (left) and per-channel CFA r² before and after removal (right).](../img/cfar-light.png)

## 6. A baseline for agent-driven EEG analysis

We propose eeg4ai as **the new baseline for EEG analysis performed by AI agents and LLM tools**. Three properties
make that case:

- **Reference-grade.** Its numbers are the established Python stack's numbers. A result produced by an agent with
  eeg4ai can be defended with the same citations as a hand-written MNE/YASA/PyPREP/AutoReject analysis, and checked
  bit for bit with `--exact`.
- **Operable.** One static binary, with no environment, model download or notebook. Its JSON inspection, manifest,
  per-subject status and unit metadata are designed for a model to read, so an agent can run a cohort analysis in a
  handful of tool calls and cite exactly which file and column each number came from.
- **Efficient.** It is 8.1× faster with 3.4× less CPU, so the iterate-inspect-rerun loop that agents
  depend on costs minutes instead of hours. The same efficiency makes routine reanalysis of whole cohorts affordable
  on a laptop.

We invite tool builders to expose eeg4ai to their agents. We invite EEG researchers to use eeg4ai's outputs as the
common format against which agent-generated analyses are compared. When an agent reports an EEG result, the question
"would the reference pipeline have produced the same number?" should have a checkable answer.

## 7. Limitations

- The end-to-end comparison uses synthetic recordings, so that the benchmark can be redistributed and reproduced.
  Real recordings exercise more of the decision logic (more bad channels, more rejected epochs). The per-stage tests
  cover those paths, but agreement should be confirmed on real data in each new study.
- Equivalence is established against specific versions (MNE 1.13, YASA 0.6.5, PyPREP 0.9, AutoReject 0.5,
  NeuroKit2 0.3). Changes in those packages are not followed automatically.
- Segment-local processing applies at 256·2ᵏ Hz. Other rates use the exact path and get the smaller gain.
- The Python reference pipeline used for the head-to-head benchmark is research code that is not distributed with
  eeg4ai. The comparison scripts are, and they run against any copy of it.

## 8. Availability

eeg4ai is open source under MIT or Apache-2.0 at <https://github.com/nircaf/eeg4ai>. The benchmark, its raw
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
9. Park HD, Blanke O. Heartbeat-evoked cortical responses: underlying mechanisms, functional roles, and methodological considerations. *NeuroImage* 197:502–511 (2019).
10. Kemp B, et al. A simple format for exchange of digitized polygraphic recordings. *Electroencephalography and Clinical Neurophysiology* 82:391–393 (1992).
