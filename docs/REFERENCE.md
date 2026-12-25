# nEEG4speed reference (CLI, outputs, internals)

nEEG4speed command-line and output reference. nEEG4speed takes EDF, BrainVision or text recordings (files or folders) and writes
Parquet (and CSV) tables, SVG figures, `manifest.json` and a self-contained HTML dashboard.

The numerical reference is a research Python pipeline built on MNE, YASA, PyPREP, AutoReject and NeuroKit2;
the table maps its functions (names as in that code base) to the Rust modules:

| Python | Rust |
|---|---|
| `HEP_parquet_generation.process_patients_n1_stage_hep` (EDF read, line-noise detection, notch, band-pass, 256 Hz resample, `rename_channels`, ECG/EEG checks, EOG/EMG choice, YASA staging over Cz/C3/C4, streak selection, crop) | `src/pipeline.rs`, `src/edf.rs`, `src/channels.rs`, `src/yasa/` |
| `edf_cleaning.clean_mne_raw` (PyPREP NoisyChannels, interpolation, PrepPipeline, AutoReject) | `src/clean/` |
| `6_hep_group_comparison._process_patient_worker` (ECG cleaning, R-peaks, HEP and ECG-HEP averages, polarity flip) | `src/hep/` |
| `6_hep_group_comparison._process_patient_worker(apply_ica=True)` / `_apply_ica_ecg_removal` (picard ICA, `find_bads_ecg`, ICLabel) | `src/ica/` (`--ica`) |
| `compute_brain_heart_coupling`, `compute_network_features` (networkx metrics, neurokit2 `ecg_process`) | `src/features/{brain_heart,network,nk}.rs` |
| `edf_cleaning.eeg_edf_cleaning_pipeline` / `process_file` (60-minute chunks, `clean_mne_raw`, `utils.eeg_utils.eeg_data_to_features`) | `src/recordings.rs`, `src/features/{recording,eeg_features}.rs` (`recordings` subcommand) |
| Research tables (new): neurokit2 HRV, YASA hypnogram + `sleep_statistics`, per-epoch `yasa.bandpower` / antropy features, cleaning QC, cohort table | `src/features/{hrv,hypnogram,bandpower,qc}.rs`, `src/research.rs` |
| Patient-specific CFAR (the reference patient-specific CFAR implementation: `cfa_pattern`, `project_out`, `cfa_r2`, `cfa_power`) — **on by default before HEP averaging** | `src/hep/cfar.rs` |
| HEP amplitude features (windows, 50 ms bins as in `hep_features_all.py`, peaks, SNR, ECG correlation, regions) | `src/features/hep_features.rs` |
| `HEP_parquet_generation_dashboard.py` | `src/dashboard.rs` (static HTML) |
| `RunStatusTracker`, log format, `clean_duplicate_pickles` | `src/tracker.rs`, `src/logging.rs`, `src/pipeline.rs` |

The MNE, SciPy and NumPy primitives it uses are re-implemented in `src/dsp/`: FIR design, overlap-add filtering, FFT resampling, Butterworth/`filtfilt`, Savitzky-Golay, `find_peaks`, Welch and NumPy pairwise sums.

## Build

```bash
cd neeg4speed
cargo build --release          # binary: target/release/neeg4speed
```

## Usage

```bash
# one or more EDF files / directories (recursive). Project = folder after EDF_Format.
neeg4speed run EDF_Format/MyStudy -o neeg4speed_output --stage light_sleep
neeg4speed run a.edf b.edf -o out --stage N3,R,W,light_sleep --jobs 2

# also compute the ICA variant of the HEP (slower: picard ICA per patient)
neeg4speed run EDF_Format/MyStudy -o out --stage light_sleep --ica

# whole-recording cleaning + feature extraction (edf_cleaning.py): one row per file / 60-min chunk
neeg4speed recordings EDF_Format/MyStudy -o out --jobs 4

# rebuild the dashboard from existing results
neeg4speed dashboard -o neeg4speed_output --refresh 60

# what would a run do? (process / skip / HEP-only per patient), nothing is written
neeg4speed run EDF_Format/MyStudy -o out --stage light_sleep,N3 --dry-run

# EDF overview before a run: duration, Hz, EEG/ECG/EOG/EMG after rename_channels, annotations;
# warns about files without ECG (--line-freq also detects 50/60 Hz, --json for scripts)
neeg4speed inspect EDF_Format/MyStudy

# recompute HEP (+CFAR) and every feature from the saved cleaned segments: no EDF reading,
# staging or cleaning (seconds per patient). Use after changing HEP options or upgrading.
neeg4speed features -o out --hep-windows 200-400,400-600 --hep-baseline=-200:-50
neeg4speed features -o out --project MyStudy --stage N3 --no-cfar

# merge every run's research table: cohort/research_table_long (row per project x stage x patient)
# and cohort/research_table_wide (row per patient, columns <stage>__<feature>)
neeg4speed cohort -o out

# group statistics with a clinical table (id + group [+ covariates, scores]); each stage separately.
# Writes out/stats/<group>/{feature_stats,table1,posthoc,correlations,matching}.csv, figures/, report.{md,html}
neeg4speed stats -f out -c clinical.csv -g diagnosis --control HC --covariates age,sex --correlate moca
neeg4speed stats -f out -c visits.csv -g visit --pair-by subject --groups pre,post      # paired design
neeg4speed stats -f out -c clinical.csv -g diagnosis --stage W --include '^(pswe|eeg)_'  # subset

# PSWE detection parameters (run / features): defaults shown
neeg4speed run ... --pswe-threshold 6 --pswe-min-duration 5 --pswe-window 2:1 --pswe-frequency median --pswe-min-channels 0

# cap CPU use on a shared server (global flag)
neeg4speed --threads 8 run ...
```

### Patient-specific CFAR (default for HEP)

Before the HEP is averaged, each patient's cardiac field artifact is estimated from **their own
ECG** and projected out of the cleaned EEG (as in the CFA paper's `make_cleaning_demo.py` and
`validate_ps_cfar.py`):

1. epoch the EEG channels around the patient's R-peaks (−0.3..0.4 s; epochs that run off the
   segment are dropped), average them and centre each channel;
2. the CFA spatial pattern `u` is the first left singular vector of that evoked matrix;
3. `x <- x − u(uᵀx)` at every sample of the continuous EEG; the HEP is then computed as usual.

Scores are computed outside the QRS (|t| > 50 ms) before and after cleaning: `cfa_r2` (corr² of the
evoked EEG with the evoked ECG), `cfa_power` (r² × evoked variance, µV²), and the template's share of
continuous EEG variance. Each patient's log line reads, for example, `CFAR: removed patient-specific
cardiac field pattern (815 beats, pattern share 0.79); CFA power 0.049 -> 0.002 uV^2 (3.9% left), CFA r2 0.621 -> 0.074`.
CFAR is skipped (warning logged, HEP left uncleaned) with fewer than 20 usable beats or fewer than 2 EEG channels.

`hep/<project>/<stage>/<pid>.parquet` then holds `kind = hep` (CFAR-cleaned) **and** `kind = hep_raw`
(the uncleaned HEP, identical to the Python worker). `--no-cfar` restores the plain Python output
(`hep` only). The ICA variant (`--ica`) is not CFAR-cleaned. On the test data the CFAR adds no measurable
runtime (one C×C eigendecomposition and one projection per patient).


The options match the Python CLI: `--step-sec`, `--n1-duration-min`, `--rerun-failed`, `--reverse`,
`--patient-ids-file`, `--excluded-csv`, and the `HEP_MINIMUM_USABLE_STREAK_EPOCHS` environment variable. Additions:
`--jobs` (patients processed at once), `--skip-hep`, `--skip-features` (no research tables), `--ica`,
`--no-cfar`, `--hep-windows` (default `200-400,250-400,100-250` ms), `--hep-baseline` (ms, default none),
`--hep-bin-ms` (default 50), `--dry-run`, `--no-dashboard`, `--rename-upper`, `-q` (silences every
per-step console message; the log files are unchanged) and the global `--threads`. While running, a
progress line per patient is printed to stderr: `[light_sleep] [12/80] P012: success in 9.8s | elapsed 00:02:01 | ETA 00:13:40`.
Patient IDs always come from the upper-cased file names, as in Python. Files are only renamed
on disk when you pass `--rename-upper`.

## Input formats and global flags

| input | read by |
|---|---|
| `.edf`, `.bdf` | `src/edf.rs` (MNE `read_raw_edf` semantics) |
| `.vhdr` / `.eeg` / `.vmrk` (BrainVision binary) | `src/formats.rs` |
| `.csv`, `.tsv`, `.txt` (header = channel names, optional `time` column, `# sfreq =` / `# unit =` lines) | `src/formats.rs` |

| global flag | effect |
|---|---|
| `--csv` | write a `.csv` next to every Parquet table |
| `--sfreq HZ`, `--unit uV\|mV\|V\|nV` | defaults for text inputs without a time column or `#` header lines (unit default µV) |
| `--reference-channels` | exact reference channel-name rules (only the config list is EEG; only `ECG`/`EKG` is ECG) |
| `--threads N` | cap the worker threads |
| `--exact` | process every channel over the full recording: bit-identical to Python, slower and uses more memory. By default, EEG channels not used for staging are processed only around the selected segment (±300 s, `NEEG4SPEED_DEFER_PAD`) |

Extra commands: `convert IN OUT` (any input → `.csv`, `.vhdr`, `.parquet`), `figures -o OUT` (regenerate SVGs and `manifest.json`).
`run`/`features` also take `--no-figures`.

## Outputs

```
out/
  segments/<project>/<stage>/<pid>_<stage>_<dur>_<step>.parquet  cleaned segment (replaces the pickle)
                                                                 one Float64 column per channel (volts);
                                                                 metadata: sfreq, ch_types, source file, electrode, start/end
  hep/<project>/<stage>/<pid>.parquet                            long format: project, stage, patient_id, channel,
                                                                 kind (hep | hep_raw | ecg_hep | rpeak), flipped, sample, time_s, amplitude_v
                                                                 hep = CFAR-cleaned, hep_raw = uncleaned (Python-identical)
  results/<project>_<stage>/run_status.json                      same schema and skip rules as the Python tracker
  results/<project>_<stage>/summary.parquet|json                 one row per patient (status, reason, electrode,
                                                                 segment, R-peak stats, flipped channels, timings)
  results/<project>_<stage>/hep_all.parquet                      every patient's HEP in one table
  results/<project>_<stage>/research_table.parquet|csv           ONE ROW PER PATIENT: summary columns + every scalar
                                                                 feature below (sleep_*, qc_*, eeg_*, HRV_*, bhc_*, hep_*,
                                                                 hepraw_*, hepica_*, cfar_*, ica_*)
  hep_ica/<project>/<stage>/<pid>.parquet                        HEP after ICA ECG-component removal (--ica)
  features/hypnogram/<project>/<stage>/<pid>_hypnogram.parquet   per 30 s epoch and candidate electrode: YASA stage,
                                                                 bridged/smoothed stage, 5 class probabilities, confidence
  features/sleep_stats/<project>/<stage>/<pid>_sleep_stats.parquet  yasa.sleep_statistics (TIB, TST, SE, latencies, %stage)
  features/qc/<project>/<stage>/<pid>_qc_{channels,epochs,summary}.parquet  cleaning QC: bad channels and why
                                                                 (RANSAC / deviation / correlation / flat ...), AutoReject
                                                                 votes and bad epochs, % rejected, snipped seconds
  features/bandpower/<project>/<stage>/<pid>_bandpower_{epochs,summary}.parquet  per epoch x channel: abs/rel band power
                                                                 (delta..gamma), total power, spectral entropy, Hjorth,
                                                                 aperiodic 1/f slope/offset
  features/hrv/<project>/<stage>/<pid>_{hrv,beats}.parquet       neurokit2 HRV (time, frequency, non-linear; 90+ indices),
                                                                 beat table (R-peak sample/time, RR interval)
  features/brain_heart/<project>_<stage>/<pid>_<stage>_results_<band>.parquet  compute_brain_heart_coupling per
                                                                 15 s window: graph efficiency/clustering/modularity/
                                                                 assortativity + vagal SD1 / sympathetic SD2
  features/hep/<project>/<stage>/<pid>_<variant>_features.parquet  per HEP channel (variant hep | hep_raw | hep_ica):
                                                                 region, mean / mean|.| per window, 50 ms bins 0-400 ms,
                                                                 peak/trough (uV, ms), pre-R RMS, SNR, corr with ECG-HEP
  features/cfar/<project>/<stage>/<pid>_cfar.parquet             per EEG channel: CFA pattern weight, cfa_r2 raw/clean;
                                                                 metadata: beats, pattern share, power, cardiac fraction
  cohort/research_table_{long,wide}.parquet|csv                  `neeg4speed cohort`
  features/pswe/<project>/<stage>/<pid>_pswe_{events,global,windows}.parquet   PSWE (parameters in file metadata)
  stats/<group>/[<stage>/]feature_stats.{parquet,csv}, table1.csv, posthoc.csv, correlations.csv,
      matching.csv, figures/*.svg, report.{md,html}, stats.json        `neeg4speed stats`
  features/ica/<project>/<stage>/<pid>_ica_components.parquet    ICA components: ECG score, ICLabel label + probabilities,
                                                                 excluded flag (--ica)
  figures/<project>/<stage>/<pid>_{hep,hypnogram,bandpower}.svg   per-patient figures (--no-figures to skip)
  manifest.json                                                  index of all outputs (kind, rows, columns, description)
  logs/hep_parquet_generation.log, logs/run_<project>_stage_<stage>_<ts>.log   Python log format and messages
  dashboard.html
```

Recordings mode (`neeg4speed recordings`, port of `edf_cleaning.py`):

```
out/
  parquet_results/<project>/<file>.edf[_3600_k].parquet          eeg_data_to_features row, same columns/dtypes as Python
                                                                 (read by 5_streamlit_view.py)
  parquet_results/<project>_windows/<name>_{windows,psd}.parquet  per 5 s window: MPF, dominant frequency, PSWE flag; PSD
  cleaned_segments/<project>/<name>.parquet                      cleaned EEG (same format as segments/)
  features/qc/<project>/recordings/<name>_qc_*.parquet           cleaning QC
  <project>.parquet                                              all rows combined, parquet_file_name first (as Python)
  results/<project>_recordings/recordings_status.json            per-file status and timings
```

See [`RESEARCH_FEATURES.md`](../RESEARCH_FEATURES.md) for column-level schemas and units.

The pipeline restarts where it left off, like the Python version. Patients the tracker marks as
done are skipped. Existing segment files are loaded instead of re-reading the EDF. Duplicate
segments are reduced to the longest one.

## Validation

`validation/` holds the Python reference harness and the comparison tools:

* `make_synthetic_edf.py` generates a synthetic PSG fixture.
* `run_python_reference.py` runs the original Python pipeline with probes and saves every intermediate result as `.npy`.
* `src/bin/*check.rs` compare each Rust stage with those dumps.

See [`VALIDATION.md`](../VALIDATION.md) for the full results. In summary, on every test recording and stage the discrete
decisions and the log lines are identical to Python. With `--exact` the cleaned segments are bit-identical and the HEP waveforms
differ by at most 4e-15 relative. In the default segment-local mode they differ by at most about 1e-8 (HEP) and 1e-5
(segment edge samples). See [Segment-local processing](../VALIDATION.md#segment-local-processing-default-and---exact).

Reading segment metadata from Python: `pyarrow.parquet.read_metadata(path).metadata` gives `neeg4speed.sfreq`,
`neeg4speed.ch_types`, `neeg4speed.ch_names` and the other `neeg4speed.*` keys.

## Performance notes

* **Segment-local processing.** EEG channels that are not staging candidates are notch-filtered, band-passed and
  resampled only over the selected segment ±300 s, on the same sample grid as the full recording. This cuts
  preprocessing by about 4× on 19-channel overnight data. `--exact` turns it off.
* **Profiling.** `NEEG4SPEED_PROFILE=1` prints stage timings with resident and peak memory, and `NEEG4SPEED_CLEAN_PROFILE=1`
  breaks the cleaning steps down further.

* Channels are filtered and resampled in parallel with rayon, and staging candidates run in parallel.
  Use `--jobs N` to process several patients at once.
* EDF files are memory-mapped and decoded in parallel.
* mimalloc is the global allocator. The overlap-add filter allocates large FFT buffers, and glibc's
  mmap/munmap for those made parallel filtering about 3 times slower.
* The FFT is a pocketfft port that produces exactly scipy's results, which keeps decisions such as YASA's
  zero-crossing features identical. It covers every length, including generic radix and Bluestein, and matches scipy bit-for-bit on 196 tested lengths. It is about 2 to 7 times slower than realfft, which is the cost of bit-exactness.
