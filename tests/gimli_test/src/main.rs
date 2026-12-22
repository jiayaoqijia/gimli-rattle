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
    regressions();
    writer(&args[2]);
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

fn writer(path: &str) {
    use gimli::{Attribute, Encoding, write::{self,Die,Location}};
    let mut out = Vec::new();
    let mut n = 0;
    for big_endian in [true,false] {
        for offset_size in [4,8] {
            for version in 2..=5 {
                for address_size in [1,2,4,8] {
                    let enc = Encoding { big_endian,offset_size,version,address_size };
                    let mut root = vec![
                        Attribute { name:3, form:8, value:Value::String(b"main.c") },
                        Attribute { name:17, form:1, value:Value::Unsigned(42) },
                    ];
                    let mut line = vec![];
                    if version >= 4 {
                        root.push(Attribute { name:16, form:23, value:Value::Unsigned(0) });
                        line = write::lines(enc,b"src",b"main.c",&[
                            Location { address:42,line:27,column:11,is_stmt:true },
                            Location { address:52,line:3,column:200,is_stmt:false },
                            Location { address:68,line:300,column:0,is_stmt:true },
                        ],79).unwrap();
                    }
                    let entries = vec![
                        Die { depth:0,tag:17,attributes:root },
                        Die { depth:1,tag:46,attributes:vec![
                            Attribute { name:3,form:8,value:Value::String(b"example") },
                            Attribute { name:17,form:1,value:Value::Unsigned(42) },
                            Attribute { name:18,form:1,value:Value::Unsigned(79) },
                        ] },
                        Die { depth:2,tag:52,attributes:vec![
                            Attribute { name:3,form:8,value:Value::String(b"n") },
                            Attribute { name:28,form:13,value:Value::Signed(i64::MIN) },
                        ] },
                        Die { depth:1,tag:52,attributes:vec![
                            Attribute { name:28,form:15,value:Value::Unsigned(u64::MAX) },
                        ] },
                    ];
                    let sections = write::unit(enc,&entries).unwrap();
                    let dwarf = Dwarf { info:&sections.info,abbrev:&sections.abbrev,line:&line,big_endian,..Dwarf::default() };
                    let unit = dwarf.unit(0).unwrap();
                    assert_eq!(unit.encoding,enc);
                    let mut pair = vec![31,48,70];
                    pair.extend(&sections.info);
                    pair.extend(&sections.info);
                    let joined = Dwarf { info:&pair,..dwarf };
                    let first = joined.unit(3).unwrap();
                    let second = joined.unit(first.end).unwrap();
                    assert_eq!(first.offset,3);
                    assert_eq!(first.end,3+sections.info.len());
                    assert_eq!(second.end,pair.len());
                    assert_eq!(first.entries[1].offset,second.entries[1].offset);
                    assert!(joined.unit(second.end).is_none());
                    assert_eq!(unit.entries.len(),entries.len());
                    for (a,b) in unit.entries.iter().zip(entries) {
                        assert_eq!((a.depth,a.tag), (b.depth,b.tag));
                        assert_eq!(a.attributes,b.attributes);
                    }
                    if version >= 4 {
                        let program = dwarf.lines(&unit).unwrap();
                        assert!(program.lookup(41).is_none());
                        assert_eq!(program.lookup(42).unwrap().line,27);
                        assert_eq!(program.lookup(51).unwrap().line,27);
                        assert_eq!(program.lookup(52).unwrap().line,3);
                        assert_eq!(program.lookup(78).unwrap().line,300);
                        assert!(program.lookup(79).is_none());
                    }
                    out.extend([big_endian as u8,offset_size as u8,version as u8,address_size as u8]);
                    for data in [&sections.info,&sections.abbrev,&line] {
                        out.extend((data.len() as u64).to_le_bytes());
                        out.extend_from_slice(data);
                    }
                    n+=1;
                }
            }
        }
    }
    std::fs::write(path,out).unwrap();
    println!("{n} writer self-readbacks");
}

fn regressions() {
    use gimli::{Attribute, Encoding, write::{self, Die, Location}};
    let enc = Encoding { version:5,offset_size:4,address_size:4,big_endian:false };
    let root = |depth| Die { depth, tag:17,attributes:vec![] };
    assert!(write::unit(enc,&[root(0),root(0)]).is_none());
    assert!(write::unit(enc,&[root(0),root(2)]).is_none());
    let bad = |form, value| Die { depth:0, tag:17,attributes:vec![Attribute { name:3,form,value }] };
    assert!(write::unit(enc,&[bad(8,Value::String(b"a\0b"))]).is_none());
    assert!(write::unit(enc,&[bad(11,Value::Unsigned(256))]).is_none());
    assert!(write::unit(enc,&[bad(30,Value::Block(&[0;15]))]).is_none());
    assert!(write::unit(enc,&[bad(25,Value::Flag(false))]).is_none());
    assert!(write::unit(enc,&[bad(1,Value::Unsigned(1<<32))]).is_none());
    assert!(dwarf_write::compilation(false,false,5,4,1<<32,b"").is_none());
    assert!(dwarf_write::compilation(false,false,5,3,0,b"").is_none());
    assert!(dwarf_abbrev::small(&[128,128,128,0],0).is_none());
    assert_eq!(dwarf_abbrev::small(&[255,255,3],0),Some((65535,3)));
    assert!(dwarf_abbrev::small(&[128,128,4],0).is_none());
    for bytes in [&[1,0,0,0,0,0][..], &[1,1,2,0,0,0], &[1,1,0,0,0],
                  &[1,1,0,1,0,0], &[1,1,0,0,1,0], &[1,1,0,0,0,1,1,0,0,0,0]] {
        assert!(gimli::abbreviations(bytes,0).is_none());
    }
    assert!(gimli::read_attribute(&[33],0,enc,(3,22,0)).is_none());
    assert!(dwarf_form::block(&[255;10],0,9,false).is_none());
    assert!(dwarf_form::block(&[5,1,2,3,4],0,10,false).is_none());
    assert!(dwarf_form::cstring(b"foo",0).is_none());
    let ab = &[1,17,1,0,0,2,46,0,0,0,0];
    for bytes in [&[1,2][..], &[1,0,0], &[1,3,0], &[2,2], &[], &[0]] {
        let info = dwarf_write::compilation(false,false,5,4,0,bytes).unwrap();
        assert!(Dwarf { info:&info,abbrev:ab,..Dwarf::default() }.unit(0).is_none());
    }
    let strings = Dwarf { strings:b"part\0name\0",line_strings:b"line\0",..Dwarf::default() };
    let strp = |form,offset| Attribute { name:3,form,value:Value::Unsigned(offset) };
    assert_eq!(strings.string(strp(14,5)).unwrap(),b"name");
    assert_eq!(strings.string(strp(31,0)).unwrap(),b"line");
    assert!(strings.string(strp(14,10)).is_none());
    assert!(strings.string(strp(26,1)).is_none());
    assert!(dwarf_line::advance(u64::MAX,0,1,1,1,u64::MAX).is_none());
    assert!(dwarf_line::advance(0,0,u64::MAX,2,1,u64::MAX).is_none());
    assert!(dwarf_line::advance(0,1,u64::MAX,1,2,u64::MAX).is_none());
    assert!(dwarf_line::advance(255,0,1,1,1,255).is_none());
    assert_eq!(dwarf_line::advance(40,2,2,4,3,255),Some((44,1)));
    assert_eq!(dwarf_line::increment(1,i64::MIN as u64),0);
    assert_eq!(dwarf_line::increment(u64::MAX,1),u64::MAX);
    let row = Location { address:40,line:1,column:0,is_stmt:true };
    assert!(write::lines(enc,b"src",b"main",&[row],40).is_none());
    let mut line = write::lines(enc,b"src",b"main",&[row],41).unwrap();
    let dwarf = Dwarf { line:&line,..Dwarf::default() };
    assert!(dwarf.program(0,4).unwrap().lookup(41).is_none());
    for cut in 0..line.len() {
        assert!(Dwarf { line:&line[..cut],..Dwarf::default() }.program(0,4).is_none());
    }
    let i = line.windows(7).position(|w| w==[0,5,2,40,0,0,0]).unwrap();
    line[i+3..i+7].fill(255);
    assert!(Dwarf { line:&line,..Dwarf::default() }.program(0,4).is_none());
    println!("Checked tree and form errors, framing, string lookup, overflow, truncated lines and tombstones");
}
