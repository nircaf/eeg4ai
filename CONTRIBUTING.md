# Contributing to nEEG4speed

Thank you for helping. Bug reports, questions, new readers, features and validation on real data are all welcome.

## Reporting a problem or asking for help

Open an issue at <https://github.com/nircaf/nEEG4speed/issues>. Please include:
- the `neeg4speed --version` output and your operating system;
- the command you ran and its log (`--log-level debug` helps);
- if you can share it, a small recording that shows the problem (or `neeg4speed inspect FILE --json` output if you can't).

Never attach recordings that contain identifiable patient data.

## Contributing code

1. Fork the repository and create a branch.
2. `cargo build --release` and `cargo test --release --lib` must pass.
3. If the change touches a ported algorithm, show that it still matches the Python reference:
   - run the relevant checker in `src/bin/` against dumps from `validation/run_python_reference.py`;
   - or run `bench/benchmark.py` and include the accuracy summary.
   Results must stay identical in `--exact` mode.
4. Open a pull request describing what changed and how you checked it.

## Code of conduct

Be respectful and constructive. Harassment or discrimination of any kind is not tolerated. Maintainers may remove
comments or contributors that break this rule.
