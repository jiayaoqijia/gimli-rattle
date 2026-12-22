# gimli-rattle

Private DWARF reader and writer checkpoint. Supply decompressed, relocated section bytes.
This profile reads a single balanced DIE tree per compilation unit and decodes non-segmented
source line programs. It writes compilation units with explicit forms and single-file line
programs. No object loader, unwinder, expression evaluation, reference relocation, semantic
validation or complete gimli API. Research preview for controlled data only.

## Reproduce on x86-64 Linux

Set the neighboring Rattle checkout to 3237c1496bb7566637d2bacf51c67d8c984d4e56.
The comparison needs Cargo and the dependencies in tests/oracle/Cargo.lock.

```bash
bazel build //...
./tests/run.sh
```

## Proof boundary

The total Rattle modules give functional postconditions against AnTT definitions.

| Target | Checked behavior |
| --- | --- |
| dwarf_bytes and dwarf_leb | Checked integer reads in either byte order, NUL scan length, signed and unsigned 64-bit LEB128 values and cursor movement |
| dwarf_unit | DWARF32/64 lengths and bounds, .debug_info header fields for versions 2–5, including all six v5 unit types |
| dwarf_abbrev | Declaration and attribute records, children bit, terminator pairs and signed implicit constants |
| dwarf_form | Form widths, integer and byte range decoding, including three-byte indices, strings, 16-byte data and expression blocks |
| dwarf_line | Special opcode decomposition, saturating signed line updates and checked advances of an address and VLIW slot |
| dwarf_write | Byte layout and lengths of unsigned 16/32/64-bit fields, contribution framing and a compilation header with caller-supplied entry bytes |

The Rust adapter in gimli/src is tested only. It orchestrates the checked record operations,
resolves abbreviations, tracks DFS depth, handles indirect forms, runs the line machine, and
constructs sections. No theorem relates this implementation to the Rust crate, certifies the
adapter or proves complete round trips. See [THIRD_PARTY.md](THIRD_PARTY.md).

## Working with the sections

Start with a gimli::Dwarf value containing info, abbrev, line, strings and line_strings. Use
unit(0) to read a tree, then unit(previous.end) for the next one. Entry offsets are relative
to their unit. Read attributes in wire order or use Entry::attr. Use Dwarf::string for inline
strings and direct .debug_str or .debug_line_str references. Dwarf::lines follows the root's
DW_AT_stmt_list. Program::lookup uses half-open address ranges.

gimli::write::unit accepts a preorder list of entries starting with DW_TAG_compile_unit.
It assigns a separate abbreviation to each entry. The caller chooses forms and final numeric
offsets and supplies linked sections. write::lines generates a version 4 or 5 line sequence.
Indexed values and references are raw numbers. Expressions and DW_FORM_data16 are raw bytes.
Unsupported or malformed records return None. This reader requires explicit abbreviation
terminators, a balanced single root, completed sequences and nondecreasing live addresses.
It rejects tombstone set-address instructions, segmented addresses and unsupported line table
forms. Table, DIE and row budgets are 262,144 records per collection, with attributes counted
against their parent table budget. The contribution writer caps payloads at 32 MiB. These
bounds do not make processing hostile inputs safe. No audit has been performed.
