// SPDX-License-Identifier: GPL-3.0-only
//! Independent synthetic sections and the pinned upstream DWARF reader.
use gimli::{DebugInfo, DebugInfoOffset, DebugAbbrev, DebugLine, DebugLineOffset, EndianSlice,
            Reader, RunTimeEndian, UnitType, AttributeValue as A};
use std::{env, fs};

fn byte_order(big: bool) -> RunTimeEndian {
    if big { RunTimeEndian::Big } else { RunTimeEndian::Little }
}
fn num(out: &mut Vec<u8>, v: u64) { out.extend(v.to_le_bytes()); }
fn blob(out: &mut Vec<u8>, bytes: &[u8]) {
    num(out, bytes.len() as u64);
    out.extend(bytes);
}
fn fixed(dst: &mut Vec<u8>, v: u64, n: usize, big: bool) {
    if big { dst.extend(&v.to_be_bytes()[8 - n..]); } else { dst.extend(&v.to_le_bytes()[..n]); }
}

fn header(out: &mut Vec<u8>, xs: &[u8], at: usize, big: bool) {
    out.extend([1, big as u8, at as u8]);
    blob(out, xs);
    let info = DebugInfo::new(xs, byte_order(big));
    let Ok(h) = info.header_from_offset(DebugInfoOffset(at)) else { out.push(0); return; };
    let (kind, id, off) = match h.type_() {
        UnitType::Compilation => (1, 0, 0),
        UnitType::Type { type_signature, type_offset } => (2, type_signature.0, type_offset.0),
        UnitType::Partial => (3, 0, 0),
        UnitType::Skeleton(dwo) => (4, dwo.0, 0),
        UnitType::SplitCompilation(dwo) => (5, dwo.0, 0),
        UnitType::SplitType { type_signature, type_offset } => (6, type_signature.0, type_offset.0),
    };
    out.push(1);
    for n in [h.format().word_size() as u64, h.version() as u64, kind, h.address_size() as u64,
              h.debug_abbrev_offset().0 as u64, id, off as u64, (at + h.header_size()) as u64,
              (at + h.length_including_self()) as u64] { num(out, n); }
}

fn frame(body: &[u8], width: usize, big: bool) -> Vec<u8> {
    let mut xs = vec![];
    if width == 8 { xs.extend([255;4]); }
    fixed(&mut xs, body.len() as u64, width, big);
    xs.extend(body);
    xs
}

fn unit(v: u16, width: usize, addr: u8, kind: u8, big: bool, off: u64, tail: &[u8]) -> Vec<u8> {
    let mut b = vec![];
    fixed(&mut b, v as u64, 2, big);
    if v == 5 { b.extend([kind,addr]); }
    fixed(&mut b, off, width, big);
    if v != 5 { b.push(addr); }
    if v == 5 && matches!(kind, 2|4|5|6) { fixed(&mut b, 0xef0123456789abcd, 8, big); }
    if v == 5 && matches!(kind, 2|6) { fixed(&mut b, 0x5789aabbccddee11, width, big); }
    b.extend(tail);
    frame(&b, width, big)
}

fn headers(out: &mut Vec<u8>) {
    for big in [false, true] {
        for n in 0xffff_ffef..=0xffff_ffffu64 {
            let mut xs = vec![];
            fixed(&mut xs, n, 4, big);
            fixed(&mut xs, u64::MAX, 8, big);
            header(out, &xs, 0, big);
        }
        for width in [4,8] {
            for version in [0,1,2,3,4,5,6,65535] {
                for kind in 0..=7 {
                    if version != 5 && kind != 1 { continue; }
                    for addr in [0,1,2,3,4,5,8,16,255] {
                        let mut bytes = vec![6,7,8];
                        let u = unit(version, width, addr, kind, big, 0x12345678abcdef00, &[88,1,2]);
                        bytes.extend(&u);
                        for i in 0..=bytes.len() { header(out, &bytes[..i], 3, big); }
                        bytes.extend(&u);
                        let len = if width == 4 { 4 } else { 12 };
                        for n in 0..=u.len()-len {
                            let mut field = vec![];
                            fixed(&mut field, n as u64, width, big);
                            bytes[3+len-width..3+len].copy_from_slice(&field);
                            header(out, &bytes, 3, big);
                        }
                    }
                }
            }
        }
    }
}

fn lebs(out: &mut Vec<u8>) {
    for signed in [false, true] {
        for len in 0..=10 {
            for byte in 0..=255 {
                let mut bytes = vec![0xa5;len];
                bytes.push(byte);
                let mut reader = EndianSlice::new(&bytes, gimli::LittleEndian);
                let value = if signed { reader.read_sleb128().map(|v| v as u64) } else { reader.read_uleb128() };
                out.extend([2, signed as u8]);
                blob(out, &bytes);
                if let Ok(bits) = value {
                    out.push(1); num(out, bits); num(out, (bytes.len()-reader.len()) as u64);
                } else { out.push(0); }
            }
        }
    }
}

type Slice<'a> = EndianSlice<'a, RunTimeEndian>;
fn attr(out: &mut Vec<u8>, a: &gimli::Attribute<Slice<'_>>, big: bool) {
    num(out, a.name().0 as u64); num(out, a.form().0 as u64);
    let n = match a.raw_value() {
        A::Addr(n) | A::Udata(n) | A::Data8(n) => n,
        A::Data1(n) => n as u64, A::Data2(n) => n as u64, A::Data4(n) => n as u64,
        A::Data16(n) => {
            out.push(4);
            let bytes = if big { n.to_be_bytes() } else { n.to_le_bytes() };
            blob(out, &bytes); return;
        }
        A::Sdata(n) => { out.push(1); num(out,n as u64); return; }
        A::Flag(n) => { out.extend([2,n as u8]); return; }
        A::String(s) => { out.push(3); blob(out,s.slice()); return; }
        A::Block(s) => { out.push(4); blob(out,s.slice()); return; }
        A::Exprloc(expr) => { out.push(4); blob(out,expr.0.slice()); return; }
        A::SecOffset(n) => n as u64,
        A::DebugInfoRef(n) => n.0 as u64,
        A::DebugInfoRefSup(n) => n.0 as u64,
        A::UnitRef(n) => n.0 as u64,
        A::DebugTypesRef(n) => n.0,
        A::DebugAddrIndex(n) => n.0 as u64,
        A::DebugStrRef(n) => n.0 as u64,
        A::DebugStrRefSup(n) => n.0 as u64,
        A::DebugStrOffsetsIndex(n) => n.0 as u64,
        A::DebugLineStrRef(n) => n.0 as u64,
        A::DebugLocListsIndex(n) => n.0 as u64,
        A::DebugRngListsIndex(n) => n.0 as u64,
        other => panic!("unexpected raw field {other:?}"),
    };
    out.push(0); num(out,n);
}

fn entries(out: &mut Vec<u8>, bytes: &[u8], table: &[u8], big: bool) {
    out.extend([3,big as u8]); blob(out,bytes); blob(out,table);
    let info = DebugInfo::new(bytes,byte_order(big));
    let h = info.units().next().unwrap().unwrap();
    let ab = h.abbreviations(&DebugAbbrev::new(table,byte_order(big))).unwrap();
    let mut cursor = h.entries(&ab);
    while let Some(die) = cursor.next_dfs().unwrap() {
        out.push(1);
        num(out,die.offset().0 as u64);
        num(out,die.depth() as u64);
        num(out,die.tag().0 as u64);
        out.push(die.has_children() as u8);
        num(out,die.attrs().len() as u64);
        for a in die.attrs() { attr(out,a,big); }
    }
    out.push(0);
}

fn forms(out: &mut Vec<u8>) {
    for big in [false,true] {
        for width in [4,8] {
            for addr in [1,2,4,8] {
                for v in 2..=5 {
                    let mut ab = vec![55,66,1,17,1,3,8,0,0,2,46,1];
                    let mut data = b"\x01main.c\0\x02".to_vec();
                    // Wire stress. Form and width combinations exercise raw reads,
                    // without assigning attribute classes to a source language.
                    for f in 1u8..=44 {
                        if f == 2 { continue; }
                        ab.extend([f+32,f]);
                        let n = match f {
                            1 => addr as usize,
                            3|4|9|10|24 => {
                                fixed(&mut data, 3, if f==3 {2} else if f==4 {4} else {1}, big);
                                data.extend(b"abc"); continue;
                            }
                            5|18|38|42 => 2,
                            6|19|28|40|44 => 4,
                            7|20|32|36 => 8,
                            8 => { data.extend(b"entry\0"); continue; }
                            11|12|17|37|41 => 1,
                            13|15|21|26|27|34|35 => { data.extend([0xc8,0x7e]); continue; }
                            16 if v==2 => addr as usize,
                            14|16|23|29|31 => width,
                            22 => { data.extend([22,11,82]); continue; }
                            25 => continue,
                            30 => { data.extend(1..=16); continue; }
                            33 => { ab.extend([0xc8,0x7e]); continue; }
                            39|43 => 3,
                            _ => unreachable!(),
                        };
                        fixed(&mut data,0xf123456789abcdef,n,big);
                    }
                    ab.extend([0,0,3,52,0,3,8,0,0,0]);
                    data.extend(b"\x03local\0\0\x03global\0\0");
                    entries(out,&unit(v,width,addr,1,big,2,&data),&ab,big);
                }
            }
        }
    }
}

fn main() {
    let path = env::args().nth(1).unwrap();
    if path == "--readback" { return readback(&fs::read(env::args().nth(2).unwrap()).unwrap()); }
    let mut out = Vec::new();
    headers(&mut out);
    lebs(&mut out);
    forms(&mut out);
    lines(&mut out);
    fs::write(path,out).unwrap();
}

fn line_record(out: &mut Vec<u8>, bytes: &[u8], addr: u8, big: bool) {
    let program = DebugLine::new(bytes,byte_order(big)).program(DebugLineOffset(0),addr,None,None).unwrap();
    out.extend([4,big as u8,addr]);
    blob(out,bytes);
    let mut rows = program.rows();
    while let Some((_,r)) = rows.next_row().unwrap() {
        let column = match r.column() { gimli::ColumnType::LeftEdge => 0, gimli::ColumnType::Column(n) => n.get() };
        out.push(1);
        for n in [r.address(),r.op_index(),r.file_index(),r.line().map_or(0,|v|v.get()),column,
                   r.isa(),r.discriminator()] { num(out,n); }
        out.extend([r.is_stmt() as u8,r.basic_block() as u8,r.end_sequence() as u8,
                    r.prologue_end() as u8,r.epilogue_begin() as u8]);
    }
    out.push(0);
}

fn lines(out: &mut Vec<u8>) {
    for big in [true,false] {
        for width in [4,8] {
            for v in 2..=5 {
                for addr in [4,8] {
                    for ops in [1,3] {
                        if v<4 && ops!=1 { continue; }
                        for &(base,range) in &[(251,14),(127,255),(128,1),(0,128)] {
                            let mut h = vec![3];
                            if v>=4 { h.push(ops); }
                            h.extend([1,base,range,13,0,1,1,1,1,0,0,0,1,0,0,1]);
                            if v<5 {
                                h.extend(b"src\0\0main.c\0\x01\0\0\0");
                            } else {
                                h.extend(b"\x01\x01\x08\x01src\0");
                                h.extend(b"\x02\x01\x08\x02\x0f\x01main.c\0\0");
                            }
                            let mut b = vec![];
                            fixed(&mut b,v,2,big);
                            if v==5 { b.extend([addr,0]); }
                            fixed(&mut b,h.len() as u64,width,big);
                            b.extend(h);
                            b.extend([0,addr+1,2]);
                            fixed(&mut b,0x1234,addr as usize,big);
                            b.extend([4,if v==5 {0}else{1},5,13,6,7,10,12,4,0,2,4,6,1,11,2,0x81,1,3,0x7e,1,8,9]);
                            fixed(&mut b,0x0102,2,big);
                            // Equal-address copies followed by a slot carry for VLIW.
                            b.extend([1,2,1,1,2,2,1]);
                            b.extend(13..=255);
                            b.extend([0,1,1,1,2,41,0,1,1]);
                            line_record(out,&frame(&b,width,big),addr,big);
                        }
                    }
                }
            }
        }
    }
}

fn readback(mut bytes: &[u8]) {
    fn take<'a>(xs: &mut &'a [u8], n: usize) -> &'a [u8] {
        let (result, rest) = xs.split_at(n);
        *xs = rest;
        result
    }
    fn section<'a>(xs: &mut &'a [u8]) -> &'a [u8] {
        let n = u64::from_le_bytes(take(xs,8).try_into().unwrap());
        take(xs,n as usize)
    }
    let mut count = 0;
    while !bytes.is_empty() {
        let meta = take(&mut bytes,4);
        let order = byte_order(meta[0] != 0);
        let info = DebugInfo::new(section(&mut bytes),order);
        let ab = DebugAbbrev::new(section(&mut bytes),order);
        let line = section(&mut bytes);
        let mut units = info.units();
        let h = units.next().unwrap().unwrap();
        assert!(units.next().unwrap().is_none());
        assert_eq!(h.format().word_size(),meta[1]);
        assert_eq!(h.version(),meta[2] as u16);
        assert_eq!(h.address_size(),meta[3]);
        let table = h.abbreviations(&ab).unwrap();
        let mut cursor = h.entries(&table);
        let root = cursor.next_dfs().unwrap().unwrap();
        assert_eq!(root.tag(),gimli::DW_TAG_compile_unit);
        assert_eq!(root.attr_value_raw(gimli::DW_AT_name),Some(A::String(EndianSlice::new(b"main.c",order))));
        assert_eq!(root.attr_value_raw(gimli::DW_AT_low_pc),Some(A::Addr(42)));
        if meta[2] >= 4 {
            assert_eq!(root.attr_value(gimli::DW_AT_stmt_list),Some(A::DebugLineRef(DebugLineOffset(0))));
            let mut rows = DebugLine::new(line,order).program(DebugLineOffset(0),meta[3],None,None).unwrap().rows();
            for (pc,num,col,stmt) in [(42,27,11,true),(52,3,200,false),(68,300,0,true)] {
                let (header,row) = rows.next_row().unwrap().unwrap();
                assert_eq!(row.address(),pc);
                assert_eq!(row.line().unwrap().get(),num);
                assert_eq!(row.is_stmt(),stmt);
                assert_eq!(row.column(),match std::num::NonZeroU64::new(col) {
                    Some(n) => gimli::ColumnType::Column(n),
                    None => gimli::ColumnType::LeftEdge
                });
                assert_eq!(row.file(header).unwrap().path_name(),A::String(EndianSlice::new(b"main.c",order)));
            }
            let row = rows.next_row().unwrap().unwrap().1;
            assert!(row.end_sequence());
            assert_eq!(row.address(),79);
            assert!(rows.next_row().unwrap().is_none());
        } else {
            assert!(line.is_empty());
        }
        let child = cursor.next_dfs().unwrap().unwrap();
        assert_eq!(child.depth(),1);
        assert_eq!(child.tag(),gimli::DW_TAG_subprogram);
        assert_eq!(child.attr_value_raw(gimli::DW_AT_high_pc),Some(A::Addr(79)));
        let local = cursor.next_dfs().unwrap().unwrap();
        assert_eq!(local.depth(),2);
        assert_eq!(local.attr_value_raw(gimli::DW_AT_const_value),Some(A::Sdata(i64::MIN)));
        let global = cursor.next_dfs().unwrap().unwrap();
        assert_eq!(global.depth(),1);
        assert_eq!(global.attr_value_raw(gimli::DW_AT_const_value),Some(A::Udata(u64::MAX)));
        assert!(cursor.next_dfs().unwrap().is_none());
        count += 1;
    }
    assert_eq!(count,64);
    println!("Upstream gimli accepted and checked {count} emitted trees and 32 line programs");
}
