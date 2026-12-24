#!/usr/bin/env bash
# Generate the synthetic benchmark recordings (deterministic: same bytes on every run).
# usage: bench/make_data.sh DATA_DIR
set -euo pipefail
D=${1:?usage: make_data.sh DATA_DIR}
V=$(cd "$(dirname "$0")/../validation" && pwd)
mkdir -p "$D"/{SYN,SYN2,MULTI,FEAT}
python "$V/make_synthetic_edf.py" "$D/SYN/SYN-001.edf"                                   # 2 h, 12 EEG, 512 Hz
python "$V/make_synthetic_edf.py" "$D/SYN2/SYN2-001.edf" --minutes 150 --n-eeg 19 --seed 1
python "$V/make_synthetic_edf.py" "$D/MULTI/MULTI-001.edf" --seed 3 --n-eeg 19 --line 60 --sfreq 500 --minutes 120
python "$V/make_synthetic_edf.py" "$D/MULTI/multi-002.edf" --seed 4 --n-eeg 12 --sfreq 256 --minutes 100
python "$V/make_synthetic_edf.py" "$D/FEAT/raw.edf" --minutes 25 --sfreq 256 --seed 2
python "$V/make_feature_fixtures.py" "$D/FEAT/raw.edf" "$D/FEAT/FEAT-001.edf"            # EDF+ annotations, header filters
rm "$D/FEAT/raw.edf"
