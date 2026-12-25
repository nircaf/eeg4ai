# Third-party notices

nEEG4speed re-implements, in Rust, numerical behaviour of the open-source Python projects below so that
its results match theirs. It also bundles a few data files (model weights, a montage) exported from
them. Their licences are permissive, and their copyright notices are kept here as they require.
No source file of these projects is copied verbatim into this repository except where a module says so.

| project | licence | used for | where |
|---|---|---|---|
| [MNE-Python](https://github.com/mne-tools/mne-python) | BSD-3-Clause | EDF reading, filtering, resampling, interpolation, ICA helpers; `standard_1020` montage (`assets/standard_1020.json`) | `src/edf.rs`, `src/dsp/`, `src/clean/`, `src/ica/` |
| [YASA](https://github.com/raphaelvallat/yasa) | BSD-3-Clause | sleep staging features and the pre-trained LightGBM staging models (`assets/yasa/`) | `src/yasa/` |
| [PyPREP](https://github.com/sappelhoff/pyprep) | MIT | noisy-channel detection (RANSAC, deviation, correlation …) | `src/clean/noisy.rs` |
| [autoreject](https://github.com/autoreject/autoreject) | BSD-3-Clause | epoch rejection / interpolation | `src/clean/` |
| [mne-icalabel](https://github.com/mne-tools/mne-icalabel) | BSD-3-Clause | ICLabel features and network weights (`assets/iclabel/`); original ICLabel by Pion-Tonachini et al. | `src/ica/iclabel*.rs` |
| [python-picard](https://github.com/pierreablin/picard) | BSD-3-Clause | Picard ICA | `src/ica/picard.rs` |
| [NumPy](https://github.com/numpy/numpy) / [SciPy](https://github.com/scipy/scipy) / pocketfft | BSD-3-Clause | FFT (pocketfft port), pairwise summation, signal-processing routines | `src/dsp/`, `src/yasa/pocketfft*` |
| [NeuroKit2](https://github.com/neuropsychology/NeuroKit) | MIT | ECG processing and HRV indices | `src/features/nk.rs`, `src/features/hrv.rs` |
| [WFDB-Python](https://github.com/MIT-LCP/wfdb-python) | MIT | XQRS R-peak detection | `src/hep/xqrs.rs` |
| [NetworkX](https://github.com/networkx/networkx) | BSD-3-Clause | graph metrics for brain-heart coupling | `src/features/network.rs` |
| [AntroPy](https://github.com/raphaelvallat/antropy) | BSD-3-Clause | entropy / Hjorth features | `src/features/bandpower.rs` |

The full licence texts are available in each project's repository. If you redistribute the bundled
model weights, keep this notice with them.
