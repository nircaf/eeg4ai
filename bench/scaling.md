Measured 2026-12-24 on Intel(R) Xeon(R) Processor @ 2.60GHz, 4 cores. Synthetic PSG, stage W, nEEG4speed median of 3 runs.

### Recording length (19 EEG channels, 512 Hz)

| length | Python | nEEG4speed | faster | `--exact` | 1 thread | Python peak | nEEG4speed peak | hours of EEG per minute (Python → nEEG4speed) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 h | 47.9 s | 6.5 s | **7.3×** | 7.9 s | 16.4 s | 1.9 GiB | 0.7 GiB | 1.3 → 9.2 |
| 2 h | 58.2 s | 9.4 s | **6.2×** | 11.6 s | 19.7 s | 3.5 GiB | 1.2 GiB | 2.1 → 12.8 |
| 4 h | 73.7 s | 11.1 s | **6.6×** | 17.3 s | 25.8 s | 6.7 GiB | 2.3 GiB | 3.3 → 21.6 |
| 6 h | 100.7 s | 14.9 s | **6.8×** | 24.2 s | 32.5 s | 9.5 GiB | 4.0 GiB | 3.6 → 24.2 |

### Per stage (6 h recording)

| stage | Python | nEEG4speed | faster |
|---|---:|---:|---:|
| read + filter + resample | 40.7 s | 6.16 s | **6.6×** |
| sleep staging | 18.1 s | 2.95 s | **6.1×** |
| cleaning (PyPREP + AutoReject) | 29.3 s | 4.97 s | **5.9×** |
| HEP (R-peaks + averaging) | 0.7 s | 0.15 s | **4.8×** |

### Channel count (2 h)

| EEG channels | Python | nEEG4speed | faster |
|---:|---:|---:|---:|
| 6 | 30.6 s | 4.0 s | **7.7×** |
| 12 | 38.2 s | 5.8 s | **6.6×** |
| 19 | 56.4 s | 8.8 s | **6.4×** |

### Threads (4 h recording)

| threads | nEEG4speed | speed-up | `--exact` | speed-up |
|---:|---:|---:|---:|---:|
| 1 | 22.9 s | 1.00× | 36.3 s | 1.00× |
| 2 | 14.2 s | 1.61× | 23.8 s | 1.53× |
| 3 | 11.9 s | 1.93× | 19.0 s | 1.92× |
| 4 | 10.5 s | 2.17× | 15.4 s | 2.36× |
