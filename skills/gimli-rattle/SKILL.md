---
name: gimli-rattle
description: Read or emit DWARF compilation records, inspect line rows and compare this Rattle port with gimli.
license: GPL-3.0-only
---

# DWARF records in Rattle

Read README.md, SOUNDNESS.md and SECURITY.md. Use only inert synthetic bytes on the
pinned x86-64 Linux toolchain. Run `bazel build //...` and `./tests/run.sh`.

Use dwarf_unit::header on a section slice and a section-relative offset. The final two
fields give the first entry and exclusive end. Check the unit kind, offset width and
address width independently. Use dwarf_abbrev for declarations and specifications.
Pass only bytes inside the unit to dwarf_form. Interpret signed bits as two's complement.

For trees use gimli::Dwarf with relocated sections, then unit, string and lines.
Entry offsets are relative to the unit. Use the effective form on Attribute and
declared_forms on Entry when a producer uses indirection. Check Program::file before
using any file register. Never evaluate expressions or open paths found in the input.

Use gimli::write::unit for a preorder tree with concrete offsets. Generate v4 or v5 line
programs with write::lines and set the root statement-list attribute explicitly.
Keep the correct final offsets across all linked sections. Exercise readback through
the pinned upstream reader. Distinguish record proofs from tested-only Rust adapters.
