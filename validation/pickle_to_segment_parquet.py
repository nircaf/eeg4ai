"""Convert a Python cleaned-segment pickle (mne Raw) into the Rust segment Parquet layout,
so `neeg4speed run` resumes from it (tests HEP + outputs on exactly the Python-cleaned data)."""
import json, pickle, sys
import pyarrow as pa, pyarrow.parquet as pq

src, dst = sys.argv[1], sys.argv[2]
raw = pickle.load(open(src, 'rb'))
data = raw.get_data()
types = raw.get_channel_types()
tbl = pa.table({n: data[i] for i, n in enumerate(raw.ch_names)})
meta = {b'neeg4speed.sfreq': repr(float(raw.info['sfreq'])).encode(), b'neeg4speed.ch_types': json.dumps(types).encode(),
        b'neeg4speed.ch_names': json.dumps(raw.ch_names).encode(), b'neeg4speed.source_file': src.encode()}
tbl = tbl.replace_schema_metadata(meta)
pq.write_table(tbl, dst)
print('wrote', dst, data.shape)
