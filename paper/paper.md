---
title: 'nEEG4speed (native EEG for speed): Python-exact EEG cleaning, sleep staging and heartbeat-evoked potentials as one fast Rust binary for researchers and AI agents'
tags:
  - Rust
  - EEG
  - sleep staging
  - signal processing
  - heartbeat-evoked potential
  - reproducibility
  - AI agents
authors:
  - name: Nir Cafri
    affiliation: "1, 3"
  - name: Felix Benninger
    affiliation: "2, 3"
  - name: Pablo Blinder
    affiliation: "1, 2"
affiliations:
  - name: Department of Neurobiology, School of Neurobiology, Biochemistry and Biophysics, George S. Wise Faculty of Life Sciences, Tel Aviv University, Tel Aviv, Israel
    index: 1
  - name: Sagol School of Neuroscience, Tel Aviv University, Tel Aviv, Israel
    index: 2
  - name: Department of Neurology, Rabin Medical Center, Beilinson Hospital and Tel Aviv University, Petah Tikva, Israel
    index: 3
date: 25 December 2026
bibliography: paper.bib
---

# Summary

`nEEG4speed` (**n**ative **EEG** **for** **speed**; command `neeg4speed`) is a command-line tool and Rust library for EEG analysis. It reads recordings in three formats: EDF/BDF
[@kemp1992], BrainVision, or delimited text. It then runs a complete research pipeline:
- line-noise removal and band-pass filtering;
- automatic sleep staging;
- robust bad-channel detection and interpolation;
- data-driven epoch rejection;
- R-peak detection;
- heartbeat-evoked potentials;
- about 500 spectral, complexity, heart-rate-variability and brain–heart coupling features per recording.

Results are written as Parquet and CSV tables with units in their metadata, as SVG figures and as an HTML
dashboard. A `manifest.json` file indexes every output for programmatic and LLM-agent use.

The numerical core is a port of the reference Python implementations:
- MNE-Python's filters and FFT resampling [@gramfort2013];
- YASA's sleep staging [@vallat2021];
- PyPREP's noisy-channel detection and RANSAC [@bigdely2015; @appelhoff2022];
- AutoReject [@jas2017];
- NeuroKit2's ECG processing [@makowski2021].

The port extends to the details that decide the last bits of a floating-point result: pocketfft's transform
algorithms, NumPy's pairwise summation and the MT19937 random generator. In `--exact` mode the cleaned signals are
bit-identical to the Python pipeline. The default mode filters and resamples channels that are only analysed inside
the selected segment over that segment alone, on the exact full-length sample grid. It agrees with Python to within
1.1e-5 relative, with every discrete decision identical.

# Statement of need

Python dominates EEG analysis, and its tools are the de facto reference for published pipelines. Running them at
cohort scale is slow and memory-hungry, and it depends on a carefully pinned scientific Python environment. This is
a particular obstacle for AI agents and LLM-based tools. These increasingly run analyses unattended and need a
single, deterministic, self-describing tool, not an environment to assemble.

`neeg4speed` provides one static binary with the sleep-staging and ICLabel models compiled in. Its outputs are designed
to be read by both researchers and language models: column units and descriptions, per-subject status and reasons,
and an `AGENTS.md` guide. Because it reproduces the reference results, an analysis run through `neeg4speed` can be
reported, and checked, as the established MNE/YASA/PyPREP/AutoReject analysis.

# State of the field

General-purpose EEG toolboxes include MNE-Python [@gramfort2013], EEGLAB [@delorme2004], FieldTrip
[@oostenveld2011] and Brainstorm [@tadel2011]. They are written in Python or MATLAB and are built for interactive,
scripted use. Specialised packages cover sleep staging [@vallat2021], preprocessing [@bigdely2015; @appelhoff2022],
artifact rejection [@jas2017] and physiology [@makowski2021].

Across the Python ecosystem, rewriting a performance-critical core in Rust has become a common way to deliver large
speed-ups behind a familiar interface. Examples include Polars [@polars], Ruff [@ruff] and uv [@uv]. `neeg4speed`
applies this approach to EEG, but with an equivalence requirement that is uncommon in such rewrites. Every stage is
validated value by value against the Python implementation it replaces, and the validation harness is part of the
repository.

# Performance and validation

The repository's benchmark (`bench/`) runs the Python reference pipeline and `neeg4speed` on the same synthetic
polysomnograms and the same machine (4 cores), each doing the same work.

- **End to end.** Over five workloads, `neeg4speed` was 8.1× faster, used 3.4× less CPU time and 2.0× less peak memory.
- **Feature extraction.** Whole-recording feature extraction was 31× faster.
- **Scaling.** From 1 to 6 hours of recording, the speed-up stayed at 6.2–7.3×. At 6 hours, peak memory was 4.0 GiB
  against 9.5 GiB.
- **Per stage.** Each stage was 4.8–6.6× faster: filtering and resampling, sleep staging, PyPREP + AutoReject
  cleaning, and HEP.
- **Single thread.** On one thread, `neeg4speed` was still 3.1× faster than Python.
- **Accuracy.** 26 million output values were compared with the Python pipeline. Every discrete decision was
  identical: sleep stages, the selected segment, bad channels, rejected epochs and R-peaks. Continuous outputs agreed
  to within 1.1e-5 relative by default and to floating-point round-off (5e-15) with `--exact`.

The per-stage checks are documented in `VALIDATION.md`. A white paper with the full method and results is in
`docs/whitepaper/`.

# AI usage disclosure

Large parts of the Rust implementation, the benchmark harness, the documentation and drafts of this paper were
written with an AI coding assistant (Claude Code, Anthropic), under the direction of the first author. Correctness
does not rest on that process. Every ported stage is checked against the reference Python implementation by the
validation and benchmark harnesses in the repository, which compare outputs value by value. The authors reviewed
the results and take responsibility for the software and this paper.

# Acknowledgements

We thank the developers of MNE-Python, YASA, PyPREP, AutoReject and NeuroKit2, whose implementations `neeg4speed`
reproduces.

# References
