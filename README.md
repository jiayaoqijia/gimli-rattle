# gimli-rattle

<img src="docs/logo.svg" width="82" alt="A compilation unit and its source lines">

Read and write DWARF debugging data from section bytes. Inspect compilation units,
attributes and source locations, then build new units and single-file line programs.
The compatibility reference is Rust [gimli 0.34.1](https://docs.rs/gimli/0.34.1/gimli/).

**Research preview.** Rattle checks individual record readers, line arithmetic and
writer framing. The Rust adapter handles whole trees, line programs and section
assembly. Those paths have differential tests only. Supply decompressed, relocated
sections from a controlled source. The port omits object loading, unwinding, expression
evaluation, relocation, semantic validation and parts of the gimli API. It has no
production audit.

## Quickstart

Use x86-64 Linux with Bazel 9.4.0 and Rust with Cargo. Check out
[Rattle at 3237c1496](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
in a sibling directory named `rattle`. [MODULE.bazel](MODULE.bazel) expects its module at
`../rattle/rattle`. Run these commands from this repository's root. Cargo downloads the
locked dependencies for the comparison on the first run.

```bash
bazel build //...
bazel-bin/example/example
./tests/run.sh
```

## Section flow

```mermaid
flowchart LR
    A[.debug_info] --> B[Unit header]
    B --> C[Entry tree]
    D[.debug_abbrev] --> C
    C --> E[Attributes]
    E --> F[Source locations]
    G[.debug_line] --> F
    H[Preorder entries] --> I[Writer]
    I --> A
    I --> D
    J[Source rows] --> K[Line writer]
    K --> G
```

## What is proved

The total Rattle modules give functional postconditions against AnTT definitions.

| Target | Checked behavior |
| --- | --- |
| dwarf_bytes and dwarf_leb | Checked integer reads in either byte order, NUL scan length, signed and unsigned 64-bit LEB128 values and cursor movement |
| dwarf_unit | DWARF32/64 lengths and bounds, .debug_info header fields for versions 2–5, including all six v5 unit types |
| dwarf_abbrev | Declaration and attribute records, children bit, terminator pairs and signed implicit constants |
| dwarf_form | Form widths, integer and byte range decoding, including three-byte indices, strings, 16-byte data and expression blocks |
| dwarf_line | Special opcode decomposition, saturating signed line updates and checked advances of an address and VLIW slot |
| dwarf_write | Byte layout and lengths of unsigned 16/32/64-bit fields, contribution framing and a compilation header with caller-supplied entry bytes |

The [Rust adapter](gimli/src) is tested only. It orchestrates the checked record operations,
resolves abbreviations, tracks DFS depth, handles indirect forms, runs the line machine, and
constructs sections. No theorem relates this implementation to the Rust crate, certifies the
adapter or proves complete round trips. See [SOUNDNESS.md](SOUNDNESS.md),
[SECURITY.md](SECURITY.md) and [THIRD_PARTY.md](THIRD_PARTY.md).

## Working with the sections

The [example](example/src/main.rs) uses `//gimli` from a Rust target in the Rattle
workspace. It writes two line rows and looks up a program counter between them.

```text
address       0x1200            0x1210             0x1220
              | line 7, col 1   | line 9, col 8    | end sequence
                                     ^
                                     0x1214
```

Use `gimli::Dwarf` with `info`, `abbrev`, `line`, `strings`, `line_strings` and the byte
order. Read `unit(0)`, then `unit(previous.end)` for the next unit. Entry offsets
are relative to their unit. Read attributes in wire order or use `Entry::attr`.
For an indirect attribute, `Entry::declared_forms` retains the abbreviation's form
and `Attribute::form` gives the effective form.

Use `Dwarf::string` for inline strings and direct `.debug_str` or `.debug_line_str`
references. `Dwarf::lines` follows the root's `DW_AT_stmt_list`. `Program::lookup`
uses half-open ranges. For multiple slots at one address, inspect `Program::rows`
and each row's `op_index`.

`gimli::write::unit` takes a preorder list starting with `DW_TAG_compile_unit`.
It assigns a separate abbreviation to each entry. The caller chooses forms and
final numeric offsets and supplies linked sections. `write::lines` generates one
sequence for one file in DWARF 4 or 5. Point the unit's statement-list attribute
at the beginning of the emitted contribution.

## Limits

- The reader expects an explicit abbreviation-table terminator, one balanced tree
  per unit, completed line sequences and nondecreasing addresses within a sequence.
  It rejects tombstone set-address instructions and segmented addresses. It accepts
  only selected DWARF 5 directory and file table forms. Unknown extended opcodes
  are skipped.
- Indexed values and references remain numbers. Expressions and `DW_FORM_data16`
  remain bytes. Success from the adapter means the requested structure decoded.
  File indices, string offsets, type references, tag and attribute classes, form
  legality by version and links between sections can remain invalid.
- Abbreviations, entries and line rows have separate budgets of 262,144 records
  each. The first two budgets also count their attributes. The 32 MiB writer
  limit includes the version and section-specific header but excludes the initial
  length field. Framing can therefore reject an entry list just under 32 MiB.
  Limit process resources independently.

## Linux comparison

The harness uses [gimli 0.34.1](tests/oracle/Cargo.lock) on synthetic sections in both byte
orders. The Rust reference reads 23,758 header cases, 5,632 signed and unsigned LEB128
fields, 64 entry trees and 192 source line matrices. The port compares the decoded fields,
including indirect forms, multi-slot advances and end-sequence rows. These 29,646 comparisons
include malformed inputs and deliberately repeated boundary cases. The oracle also reads
64 trees and 32 line programs emitted by the port. The example maps address 0x1214 to
column 8 of line 9 in main.c.

Twelve distinct [source substitutions](evidence/controls.tsv) left open contract goals.
They include accepting a reserved length, dropping a previous operation index and writing
the wrong DWARF64 marker. Apply one substitution at a time to its listed file and rebuild
that target with its contracts unchanged. Restore the original source before the next check.
