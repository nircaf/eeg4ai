Measured 2026-12-24 on Intel(R) Xeon(R) Processor @ 2.60GHz, 4 cores, 16 GiB RAM, Linux-6.18.44-fc-v5705-x86_64-with-glibc2.39.
Python 3.13.18 with {'mne': '1.13.2', 'yasa': '0.6.5', 'pyprep': '0.9.0', 'autoreject': '0.5.2', 'neurokit2': '0.3.0', 'numpy': '2.1.3', 'scipy': '1.15.3'}; eeg4ai 0.1.0. Median of 3 runs.

| workload | data | Python wall | eeg4ai wall | speed-up | Python CPU | eeg4ai CPU | CPU saved | Python peak RAM | eeg4ai peak RAM | worst rel. diff | discrete outputs |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| SYN · light_sleep | 1 rec, 2.0 h | 45.3 s | 9.2 s | **4.9×** | 53.6 s | 28.4 s | **1.9×** | 2270 MiB | 1526 MiB | 3.6e-15 | identical |
| SYN · W | 1 rec, 2.0 h | 45.7 s | 8.7 s | **5.3×** | 54.3 s | 27.2 s | **2.0×** | 2253 MiB | 1465 MiB | 4.1e-15 | identical |
| SYN2 · W | 1 rec, 2.5 h | 74.1 s | 19.8 s | **3.7×** | 118.4 s | 68.7 s | **1.7×** | 4514 MiB | 2806 MiB | 5.4e-15 | identical |
| MULTI · light_sleep | 2 rec, 3.7 h | 87.9 s | 23.6 s | **3.7×** | 126.4 s | 79.7 s | **1.6×** | 3943 MiB | 2840 MiB | 2.9e-15 | identical |
| FEAT · whole recording | 1 rec, 0.4 h | 123.6 s | 5.3 s | **23.3×** | 121.8 s | 15.6 s | **7.8×** | 1232 MiB | 661 MiB | 0.0e+00 | identical |

All workloads: Python 377 s wall / 475 s CPU; eeg4ai 67 s wall / 220 s CPU (**5.7× faster, 2.2× less CPU**). eeg4ai on one thread: 156 s (2.4× faster).

Python time inside the pipeline only (interpreter start-up and imports excluded): 319 s → eeg4ai is still 4.8× faster.

Full default eeg4ai run (patient-specific CFAR, ~500 research features, HRV, brain-heart coupling, figures, dashboard, CSV) vs the Python reference doing only staging, cleaning and HEP:

| workload | Python (less work) | eeg4ai full |
|---|---:|---:|
| SYN · light sleep | 45.3 s | 12.1 s (3.7× faster) |
| SYN · wake | 45.7 s | 8.6 s (5.3× faster) |
| SYN2 · wake | 74.1 s | 21.4 s (3.5× faster) |
| MULTI · light sleep | 87.9 s | 28.3 s (3.1× faster) |
