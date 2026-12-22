# What the proofs cover

The implementation and specifications target x86-64 Linux with the pinned compiler in
[README.md](README.md). Only a successful `bazel build //...` checks all obligations.
The contracts relate each total Rattle function to a mathematical model. The following
examples explain how the model connects to the wire representation.

- [Unit bounds](dwarf_unit/specs/Lib.antt) distinguish a normal 32-bit length from the
  reserved range and the all-ones marker followed by a 64-bit length. A successful header
  returns the first entry position and exclusive end within the supplied slice. The adapter
  truncates the slice at that end for entry reads.
- [Abbreviations](dwarf_abbrev/specs/Lib.antt) check that attribute name and form terminate
  together, carry an implicit constant only for form 33 and advance within the section.
  [Attribute forms](dwarf_form/specs/Lib.antt) select address, offset, fixed or LEB128 widths.
  A zero-byte form can succeed without cursor movement. The adapter iterates over a finite
  list of specifications for each entry.
- [Source line operations](dwarf_line/specs/Lib.antt) compute a new instruction address
  and operation slot. The current slot contributes to the quotient and remainder.
  A signed line increment saturates to the unsigned 64-bit range.
- [Writing](dwarf_write/specs/Lib.antt) specifies exact output bytes and lengths. A successful
  DWARF32 v4 compilation contributes 11 bytes plus the provided entry bytes. Version 5
  needs a further byte for the unit type. DWARF64 adds 12 bytes to either header.

The specification itself can be wrong or incomplete. Rattle, AnTT, their libraries,
the generated code and the platform remain trusted. The Rust section adapter and
interoperability harness are outside these proofs. In particular, tree balance, dispatch
between record readers, whole line programs, relocation correctness, the shape of generated
abbreviation tables and end-to-end interoperability have no machine-checked theorem here.
See [SECURITY.md](SECURITY.md) before using this code.

## Negative controls

The [control table](evidence/controls.tsv) records the first open value goal per distinct
source change. The original and substituted cells each describe one exact text fragment.
The independent review proposed eight substitutions. The author's seven included three
of the same changes. Both archive builds succeeded after restoration. This exercise
demonstrates sensitivity to those changes and does not establish completeness.
