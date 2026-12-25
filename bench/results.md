Measured 2026-12-24 on Intel(R) Xeon(R) Processor @ 2.60GHz, 4 cores, 16 GiB RAM, Linux-6.18.44-fc-v5705-x86_64-with-glibc2.39.
Python 3.13.18 with {'mne': '1.13.2', 'yasa': '0.6.5', 'pyprep': '0.9.0', 'autoreject': '0.5.2', 'neurokit2': '0.3.0', 'numpy': '2.1.3', 'scipy': '1.15.3'}; neeg4speed 0.1.0. Median of 3 runs.

| workload | data | Python wall | nEEG4speed wall | speed-up | Python CPU | nEEG4speed CPU | CPU saved | Python peak RAM | nEEG4speed peak RAM | worst rel. diff | discrete outputs |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| SYN · light_sleep | 1 rec, 2.0 h | 35.5 s | 5.5 s | **6.5×** | 43.7 s | 15.8 s | **2.8×** | 2262 MiB | 1038 MiB | 8.8e-06 | identical |
| SYN · W | 1 rec, 2.0 h | 39.9 s | 6.3 s | **6.3×** | 48.6 s | 18.8 s | **2.6×** | 2264 MiB | 1031 MiB | 7.7e-06 | identical |
| SYN2 · W | 1 rec, 2.5 h | 69.2 s | 9.5 s | **7.3×** | 113.5 s | 30.3 s | **3.7×** | 4173 MiB | 1757 MiB | 4.2e-06 | identical |
| MULTI · light_sleep | 2 rec, 3.7 h | 68.4 s | 14.3 s | **4.8×** | 103.4 s | 47.0 s | **2.2×** | 4062 MiB | 2061 MiB | 1.1e-05 | identical |
| FEAT · whole recording | 1 rec, 0.4 h | 100.6 s | 3.2 s | **31.4×** | 104.9 s | 9.2 s | **11.4×** | 1232 MiB | 712 MiB | 0.0e+00 | identical |

All workloads: Python 314 s wall / 414 s CPU; nEEG4speed 39 s wall / 121 s CPU (**8.1× faster, 3.4× less CPU**). nEEG4speed on one thread: 92 s (3.4× faster).

Python time inside the pipeline only (interpreter start-up and imports excluded): 264 s → nEEG4speed is still 6.8× faster.

Full default nEEG4speed run (patient-specific CFAR, ~500 research features, HRV, brain-heart coupling, figures, dashboard, CSV) vs the Python reference doing only staging, cleaning and HEP:

| workload | Python (less work) | nEEG4speed full |
|---|---:|---:|
| SYN · light sleep | 35.5 s | 7.2 s (5.0× faster) |
| SYN · wake | 39.9 s | 7.4 s (5.4× faster) |
| SYN2 · wake | 69.2 s | 13.9 s (5.0× faster) |
| MULTI · light sleep | 68.4 s | 15.7 s (4.4× faster) |
