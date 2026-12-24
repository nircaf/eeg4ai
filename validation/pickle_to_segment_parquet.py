"""Convert a Python cleaned-segment pickle (mne Raw) into the Rust segment Parquet layout,
so `eeg4ai run` resumes from it (tests HEP + outputs on exactly the Python-cleaned data)."""
import json, pickle, sys
import pyarrow as pa, pyarrow.parquet as pq

src, dst = sys.argv[1], sys.argv[2]
raw = pickle.load(open(src, 'rb'))
data = raw.get_data()
types = raw.get_channel_types()
tbl = pa.table({n: data[i] for i, n in enumerate(raw.ch_names)})
meta = {b'eeg4ai.sfreq': repr(float(raw.info['sfreq'])).encode(), b'eeg4ai.ch_types': json.dumps(types).encode(),
        b'eeg4ai.ch_names': json.dumps(raw.ch_names).encode(), b'eeg4ai.source_file': src.encode()}
tbl = tbl.replace_schema_metadata(meta)
pq.write_table(tbl, dst)
print('wrote', dst, data.shape)
