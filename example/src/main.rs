// SPDX-License-Identifier: GPL-3.0-only
use gimli::{Attribute, Dwarf, Encoding, Value, write::{self, Die, Location}};

fn main() {
    let enc = Encoding { version: 5, address_size: 8, offset_size: 4, big_endian: false };
    let root = Die {
        depth: 0,
        tag: 17, // DW_TAG_compile_unit
        attributes: vec![
            Attribute { name: 3, form: 8, value: Value::String(b"main.c") },
            // DW_AT_stmt_list points at the first byte of .debug_line.
            Attribute { name: 16, form: 23, value: Value::Unsigned(0) },
        ],
    };
    let sections = write::unit(enc, &[root]).unwrap();
    let line = write::lines(enc, b"src", b"main.c", &[
        Location { address: 0x1200, line: 7, column: 1, is_stmt: true },
        Location { address: 0x1210, line: 9, column: 8, is_stmt: true },
    ], 0x1220).unwrap();
    let dwarf = Dwarf { info: &sections.info, abbrev: &sections.abbrev, line: &line, ..Dwarf::default() };
    let unit = dwarf.unit(0).unwrap();
    let program = dwarf.lines(&unit).unwrap();
    let pc = 0x1214;
    let row = program.lookup(pc).unwrap();
    assert_eq!(program.file(row.file).unwrap().name, b"main.c");
    assert_eq!((row.line, row.column), (9, 8));
    assert!(program.lookup(0x1220).is_none());
    println!("0x{pc:x} maps to main.c line {} column {}", row.line, row.column);
}
