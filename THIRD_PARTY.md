# Sources

This project uses GPL-3.0-only. See [LICENSE](LICENSE).

- [DWARF 5](https://dwarfstd.org/dwarf5std.html), especially §§6.2 and 7.4–7.6, specifies the
  layouts and line number algorithm. No copy of the standard is distributed here.
- The test oracle depends on [gimli 0.34.1](https://docs.rs/gimli/0.34.1/gimli/),
  MIT OR Apache-2.0. Cargo fetches it using the checksum in tests/oracle/Cargo.lock.
  The tests generate inert synthetic section data. No third-party executable files are included.
- dwarf_bytes adapts the GPL-3.0-only obj_bytes source and proofs from object-rattle at
  4fbb26ad3f2336abfe82b36d6ece7e59375cbd81. dwarf_leb uses the GPL-3.0-only wide
  reader and proofs from wasmparser-rattle at deeba964ce7d4447a87484a121b5b7605b7213b5.
- Rattle at 3237c1496bb7566637d2bacf51c67d8c984d4e56 is a separate build dependency.
