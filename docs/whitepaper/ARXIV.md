# arXiv submission sheet for the nEEG4speed white paper

Everything below can be pasted into the arXiv submission form (<https://arxiv.org/submit>).

**File to upload:** `docs/whitepaper/neeg4speed-whitepaper.pdf` (PDF-only submission is accepted because it was not
produced from TeX; 11 pages, A4, all fonts embedded). Rebuild it with `python docs/whitepaper/build.py` after any
edit.

**Licence:** CC BY 4.0 (recommended, matches the open-source spirit; the software itself stays MIT OR Apache-2.0).

**Primary category:** q-bio.QM (Quantitative Methods)
**Cross-lists:** eess.SP (Signal Processing), cs.MS (Mathematical Software)

First-time submitters to a category may need an endorsement. arXiv shows a code to send to an endorser, for example
a colleague who has posted in q-bio or eess before.

**Title:**
nEEG4speed (native EEG for speed): Python-exact EEG analysis at native speed, a new baseline for EEG analysis by AI agents and LLM tools

**Authors:**
Nir Cafri, Felix Benninger, Pablo Blinder

**Comments:**
11 pages, 6 figures. Source code, benchmark data and scripts: https://github.com/nircaf/nEEG4speed

**Abstract** (1,245 characters, plain ASCII; arXiv's limit is 1,920):

EEG research runs on a mature Python stack (MNE-Python, YASA, PyPREP, AutoReject, NeuroKit2) built for a person at a
notebook, not for an AI agent that must analyse hundreds of recordings unattended and be checked afterwards.
nEEG4speed (native EEG for speed) re-implements that stack as one compiled Rust binary whose numerical routines are ports of the Python libraries' own
algorithms, so it reproduces their results value for value. Its outputs (Parquet and CSV tables with units, SVG
figures and a machine-readable manifest) are designed to be read by both people and language models. On five
sleep-EEG workloads, with both pipelines doing the same work on the same machine, nEEG4speed is 8.1x faster end to end
and uses 3.4x less CPU time and 2.0x less peak memory. Whole-recording feature extraction is 31x faster, and the
speed-up holds at 6.2-7.3x from 1 to 6 hours of recording. Across 26 million compared output values the worst
difference from Python is 1e-5 relative, and every discrete decision (sleep stages, segment, bad channels, rejected
epochs, R-peaks) is identical; an exact mode agrees to floating-point round-off. We argue that this combination
should be the new baseline for EEG analysis by AI agents and LLM-based tools.

## Before you submit

- All three authors approve the text and the author order.
- Make `github.com/nircaf/nEEG4speed` public, since the paper links to it.
- After the paper is announced, add the arXiv ID to `CITATION.cff` (`identifiers:`) and the README, and cite it from
  `paper/paper.md` for JOSS.
