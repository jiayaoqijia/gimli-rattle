# Contributing

Use the pinned compiler and run both commands in the README on x86-64 Linux. Record the
build result and test counts. For a layout change, identify the DWARF section and version,
compare with the Rust crate pinned in tests/oracle, then write a minimal synthetic example.
Include truncation, endian and width boundaries. Confirm that both read and write paths
still work. Keep real debug information, generated data, local paths and secrets out of Git.

Keep each AnTT definition independent of implementation details. Preserve the public
contracts and totality checks. Inspect failed proof obligations after deliberate value
changes. A syntax or compiler error gives no evidence about the contract. Document Rust
adapter limitations separately. Contributions use GPL-3.0-only.
