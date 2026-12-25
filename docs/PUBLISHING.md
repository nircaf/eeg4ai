# Publishing the nEEG4speed paper

## Recommended: Journal of Open Source Software (JOSS)

JOSS (<https://joss.theoj.org>) publishes short, peer-reviewed papers about research software. Review is open, on
GitHub, and there are no fees; papers get a Crossref DOI. The submission is `paper/paper.md` + `paper/paper.bib`.

Requirements, and where nEEG4speed stands:

| JOSS requirement | status |
|---|---|
| public repository, browsable without registration | **to do**: make `nircaf/nEEG4speed` public |
| OSI-approved licence | done: MIT OR Apache-2.0 |
| substantial scholarly effort, research application | done |
| documentation: installation, example usage, API/CLI reference | done: README, docs/REFERENCE.md, AGENTS.md |
| automated tests | done: `cargo test`, validation harness, benchmark |
| community guidelines (contribute, report issues, get support) | done: CONTRIBUTING.md |
| paper of about 250–1000 words with summary, statement of need, state of the field, references | done: `paper/paper.md` |
| AI usage disclosure | done: section in `paper/paper.md`; check it matches your view |

Steps:
1. Make the repository public.
2. All authors read and approve `paper/paper.md`, the author order and the affiliations. Add ORCID iDs to the
   `authors:` block (`orcid: 0000-0000-0000-0000`).
3. Preview the paper: push, then use <https://whedon.theoj.org> or run the JOSS action
   (`openjournals/openjournals-draft-action`) to build the PDF.
4. Tag a release (for example `v0.1.0`) and archive it on Zenodo for a software DOI. JOSS asks for this at
   acceptance.
5. Submit at <https://joss.theoj.org/papers/new>, signing in with the GitHub account that owns the repository.

## Also recommended: a preprint of the white paper

`docs/whitepaper/neeg4speed-whitepaper.pdf` is a longer write-up with the full benchmark. [docs/whitepaper/ARXIV.md](whitepaper/ARXIV.md) has the arXiv form fields ready to paste. Post it on arXiv (cs.MS or
q-bio.QM; first submissions may need an endorsement) or bioRxiv (Neuroscience, "New Results" or "Tools & Resources")
for a citable DOI, and cite it from the JOSS paper.

## Later: a full methods journal

A longer article with validation on real clinical recordings would fit *Neuroinformatics*, *Frontiers in
Neuroinformatics*, or *Journal of Neuroscience Methods*.
