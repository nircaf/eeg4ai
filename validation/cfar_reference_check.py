"""Check the Rust ps-CFAR against the Python reference functions of
the reference patient-specific CFAR implementation (cfa_pattern / project_out / cfa_r2 / cfa_power) and
ica_ecg_component_variance.epoch_around_r_peaks, re-implemented verbatim below (numpy only).

usage: cfar_reference_check.py OUT PROJECT STAGE PID
Uses OUT/segments (cleaned segment), OUT/hep (R-peaks) and OUT/features/cfar (Rust pattern + scores).
"""
import glob, json, sys
import numpy as np, pyarrow.parquet as pq, pandas as pd

HEP_TMIN, HEP_TMAX, QRS_EXCLUDE_SEC = -0.3, 0.4, 0.05

def epoch_around_r_peaks(data, r_peak_samples, sfreq, tmin=HEP_TMIN, tmax=HEP_TMAX):
    pre = int(round(-tmin * sfreq)); post = int(round(tmax * sfreq)); n = data.shape[-1]
    valid = [int(p) for p in r_peak_samples if p - pre >= 0 and p + post <= n]
    return np.stack([data[..., p - pre:p + post] for p in valid], axis=0)

def epoch_times(sfreq):
    return np.arange(-int(round(-HEP_TMIN * sfreq)), int(round(HEP_TMAX * sfreq))) / sfreq

def cfa_pattern(eeg, peaks, sfreq):
    ev = epoch_around_r_peaks(eeg, peaks, sfreq).mean(0)
    u, _, _ = np.linalg.svd(ev - ev.mean(1, keepdims=True), full_matrices=False)
    return u[:, 0]

def project_out(eeg, u):
    return eeg - np.outer(u, u @ eeg)

def cfa_r2(eeg, ecg, peaks, sfreq):
    ev = epoch_around_r_peaks(eeg, peaks, sfreq).mean(0)
    ecg_ev = epoch_around_r_peaks(ecg, peaks, sfreq).mean(0)
    keep = np.abs(epoch_times(sfreq)) > QRS_EXCLUDE_SEC
    return np.array([np.corrcoef(c[keep], ecg_ev[keep])[0, 1] ** 2 for c in ev]), ev, ecg_ev

def cfa_power(eeg, ecg, peaks, sfreq):
    r2, ev, _ = cfa_r2(eeg, ecg, peaks, sfreq)
    keep = np.abs(epoch_times(sfreq)) > QRS_EXCLUDE_SEC
    return float(np.mean(r2 * ev[:, keep].var(1)))

out, project, stage, pid = sys.argv[1:5]
seg = glob.glob(f"{out}/segments/{project}/{stage}/{pid}_{stage}_*.parquet")[0]
md = pq.read_metadata(seg).metadata
types = json.loads(md[b"neeg4speed.ch_types"]); sf = float(md[b"neeg4speed.sfreq"])
df = pq.read_table(seg).to_pandas()
hep = pd.read_parquet(f"{out}/hep/{project}/{stage}/{pid}.parquet")
peaks = hep[hep.kind == "rpeak"]["sample"].to_numpy()
rust = pd.read_parquet(f"{out}/features/cfar/{project}/{stage}/{pid}_cfar.parquet")
eeg_names = list(rust.channel)
eeg = df[eeg_names].to_numpy().T * 1e6
u = cfa_pattern(eeg, peaks, sf)
u = u * np.sign(u[np.argmax(np.abs(u))])
ur = rust.pattern.to_numpy()
print(f"{pid}: {len(eeg_names)} EEG, {len(peaks)} peaks | pattern |cos| = {abs(u @ ur):.15f}, max abs diff {np.max(np.abs(u - ur)):.2e}")
clean = project_out(eeg, u)
print(f"  variance removed: python {1 - clean.var(1).sum() / eeg.var(1).sum():.6f} rust {pq.read_metadata(f'{out}/features/cfar/{project}/{stage}/{pid}_cfar.parquet').metadata[b'neeg4speed.cfar_variance_removed'].decode()}")
ok = abs(u @ ur) > 1 - 1e-9
sys.exit(0 if ok else 1)
