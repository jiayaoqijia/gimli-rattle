// SPDX-License-Identifier: GPL-3.0-only
use gimli::{Dwarf, Value};

fn take<'a>(xs: &mut &'a [u8], n: usize) -> &'a [u8] {
    let (v, rest) = xs.split_at(n);
    *xs = rest;
    v
}
fn byte(xs: &mut &[u8]) -> u8 { take(xs, 1)[0] }
fn num(xs: &mut &[u8]) -> u64 { u64::from_le_bytes(take(xs, 8).try_into().unwrap()) }
fn blob<'a>(xs: &mut &'a [u8]) -> &'a [u8] {
    let len = num(xs) as usize;
    take(xs, len)
}
fn header(xs: &mut &[u8]) {
    let big = byte(xs) != 0;
    let i = byte(xs) as usize;
    let bytes = blob(xs);
    let expected = if byte(xs) == 1 {
        Some((num(xs) as usize, num(xs) as u16, num(xs) as u8, num(xs) as u8, num(xs),
              num(xs),num(xs),num(xs) as usize,num(xs) as usize))
    } else { None };
    assert_eq!(dwarf_unit::header(bytes,i,big),expected);
}

fn leb(xs: &mut &[u8]) {
    let signed = byte(xs) != 0;
    let bytes = blob(xs);
    let expected = if byte(xs) == 1 { Some((num(xs), num(xs) as usize)) } else { None };
    assert_eq!(dwarf_leb::number(bytes,0,signed),expected);
}

fn entries(xs: &mut &[u8]) {
    let big_endian = byte(xs) != 0;
    let info = blob(xs);
    let abbrev = blob(xs);
    let dwarf = Dwarf { info, abbrev, big_endian, ..Dwarf::default() };
    let unit = dwarf.unit(0).unwrap();
    assert_eq!(unit.end, info.len());
    for e in &unit.entries {
        assert_eq!(byte(xs),1);
        assert_eq!(e.offset,num(xs) as usize);
        assert_eq!(e.depth,num(xs) as usize);
        assert_eq!(e.tag,num(xs) as u16);
        assert_eq!(e.children,byte(xs) != 0);
        assert_eq!(e.attributes.len(), num(xs) as usize);
        assert_eq!(e.declared_forms.len(), e.attributes.len());
        for (a, &declared) in e.attributes.iter().zip(&e.declared_forms) {
            assert_eq!(a.name,num(xs) as u16);
            assert_eq!(declared,num(xs) as u16, "attribute {}",a.name);
            assert_eq!(a.form, if declared == 22 { 11 } else { declared });
            let expected = match byte(xs) {
                0 => Value::Unsigned(num(xs)),
                1 => Value::Signed(num(xs) as i64),
                2 => Value::Flag(byte(xs) != 0),
                3 => Value::String(blob(xs)),
                4 => Value::Block(blob(xs)),
                _ => panic!(),
            };
            assert_eq!(a.value,expected, "form {}",a.form);
        }
    }
    assert_eq!(byte(xs),0);
}

fn compare(mut xs: &[u8]) -> usize {
    let mut counts = [0usize;6];
    while !xs.is_empty() {
        let tag = byte(&mut xs);
        match tag {
            1 => header(&mut xs),
            2 => leb(&mut xs),
            3 => entries(&mut xs),
            4 => lines(&mut xs),
            _ => panic!("unknown record {tag}"),
        }
        counts[tag as usize] += 1;
    }
    assert!(counts[1] > 10000 && counts[2] == 5632 && counts[3] >= 64);
    println!("Compared {} headers, {} LEB128 fields, {} entry trees", counts[1], counts[2], counts[3]);
    assert_eq!(counts[4], 192);
    println!("Compared {} line matrices", counts[4]);
    counts.iter().sum()
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let xs = std::fs::read(&args[1]).unwrap();
    let n = compare(&xs);
    println!("{n} passed");
}

fn lines(xs: &mut &[u8]) {
    use gimli::line::Row;
    let big_endian = byte(xs) != 0;
    let addr = byte(xs) as usize;
    let line = blob(xs);
    let dwarf = Dwarf { line, big_endian, ..Dwarf::default() };
    let program = dwarf.program(0,addr).unwrap();
    assert_eq!(program.end,line.len());
    assert_eq!(program.directories,[b"src"]);
    assert_eq!(program.files[0].name,b"main.c");
    for r in &program.rows {
        assert_eq!(byte(xs),1);
        let expected = Row {
            address:num(xs), op_index:num(xs), file:num(xs), line:num(xs), column:num(xs),
            isa:num(xs), discriminator:num(xs), is_stmt:byte(xs)!=0, basic_block:byte(xs)!=0,
            end_sequence:byte(xs)!=0, prologue_end:byte(xs)!=0, epilogue_begin:byte(xs)!=0,
        };
        assert_eq!(*r,expected);
    }
    assert_eq!(byte(xs),0);
}
