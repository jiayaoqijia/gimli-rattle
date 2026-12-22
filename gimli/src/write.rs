// SPDX-License-Identifier: GPL-3.0-only
//! Bounded section writer. All offsets and addresses are concrete.
//! The caller owns any linked string, reference and range tables.
use crate::{Attribute, Encoding, Value};
use dwarf_write::{two, four, eight, compilation, contribution};

const LIMIT: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub struct Die<'a> {
    pub depth: usize,
    pub tag: u16,
    pub attributes: Vec<Attribute<'a>>,
}

#[derive(Debug)]
pub struct Sections {
    pub info: Vec<u8>,
    pub abbrev: Vec<u8>,
}

fn supported(enc: Encoding) -> bool {
    matches!(enc.offset_size,4|8) && matches!(enc.address_size,1|2|4|8) && matches!(enc.version,2..=5)
}

fn fixed(dst: &mut Vec<u8>, bits: u64, width: usize, big: bool) -> Option<()> {
    if width < 8 && bits >= (1u64 << (width * 8)) { return None; }
    match width {
        1 => dst.push(bits as u8),
        2 => two(dst,big,bits as u16),
        3 if big => dst.extend_from_slice(&bits.to_be_bytes()[5..]),
        3 => dst.extend_from_slice(&bits.to_le_bytes()[..3]),
        4 => four(dst,big,bits as u32),
        8 => eight(dst,big,bits),
        _ => return None,
    }
    Some(())
}

fn uleb(dst: &mut Vec<u8>, mut value: u64) {
    while value >= 128 {
        dst.push((value as u8) | 128);
        value >>= 7;
    }
    dst.push(value as u8);
}
fn sleb(dst: &mut Vec<u8>, mut value: i64) {
    loop {
        let b = (value as u8) & 127;
        value >>= 7;
        if (value == 0 && b < 64) || (value == -1 && b >= 64) {
            dst.push(b);
            return;
        }
        dst.push(b | 128);
    }
}

fn string(dst: &mut Vec<u8>, value: &[u8]) -> Option<()> {
    if value.len().checked_add(dst.len())? >= LIMIT || value.contains(&0) { return None; }
    dst.extend_from_slice(value);
    dst.push(0);
    Some(())
}

fn value(dst: &mut Vec<u8>, ab: &mut Vec<u8>, enc: Encoding, a: Attribute<'_>) -> Option<()> {
    let big = enc.big_endian;
    match (a.form,a.value) {
        (8,Value::String(v)) => string(dst,v)?,
        (12,Value::Flag(v)) => dst.push(v as u8),
        (25,Value::Flag(true)) => (),
        (13,Value::Signed(n)) => sleb(dst,n),
        (33,Value::Signed(n)) => sleb(ab,n),
        (15|21|26|27|34|35,Value::Unsigned(n)) => uleb(dst,n),
        (3|4|9|10|24|30,Value::Block(bytes)) => {
            if bytes.len().checked_add(dst.len())? > LIMIT { return None; }
            let n = bytes.len() as u64;
            match a.form {
                3 => fixed(dst,n,2,big)?,
                4 => fixed(dst,n,4,big)?,
                10 => fixed(dst,n,1,big)?,
                30 if n == 16 => (),
                9|24 => uleb(dst,n),
                _ => return None,
            }
            dst.extend_from_slice(bytes);
        }
        (f,Value::Unsigned(n)) if f != 12 => {
            let width = dwarf_form::width(f,enc.version,enc.offset_size,enc.address_size);
            fixed(dst,n,width,big)?;
        }
        _ => return None,
    }
    Some(())
}

/// Build a single .debug_info and .debug_abbrev pair from a preorder
/// list. Use one abbreviation per entry. Explicit forms control the layout.
/// References are final numeric offsets, never adjusted by this writer.
pub fn unit(enc: Encoding, entries: &[Die<'_>]) -> Option<Sections> {
    if !supported(enc) || entries.first()?.tag != 17 || entries.first()?.depth != 0 { return None; }
    let mut data = Vec::new();
    let mut abbrev = Vec::new();
    let mut budget = crate::MAX_RECORDS;
    let mut depth = 0usize;
    for (i,entry) in entries.iter().enumerate() {
        if entry.tag == 0 || entry.depth > depth || (i != 0 && entry.depth == 0) { return None; }
        // Account for the declaration and each of its attributes.
        budget = budget.checked_sub(1 + entry.attributes.len())?;
        while depth > entry.depth {
            data.push(0);
            depth -= 1;
        }
        let children = entries.get(i+1).is_some_and(|next| next.depth > depth);
        let code = (i+1) as u64;
        uleb(&mut data,code);
        uleb(&mut abbrev,code);
        uleb(&mut abbrev,entry.tag as u64);
        abbrev.push(children as u8);
        for &a in &entry.attributes {
            if a.name == 0 { return None; }
            uleb(&mut abbrev,a.name as u64);
            uleb(&mut abbrev,a.form as u64);
            value(&mut data,&mut abbrev,enc,a)?;
            if data.len() > LIMIT || abbrev.len() > LIMIT { return None; }
        }
        abbrev.extend([0,0]);
        if children { depth += 1; }
    }
    data.resize(data.len()+depth,0);
    abbrev.push(0);
    let info = compilation(enc.big_endian,enc.offset_size == 8,enc.version,
                           enc.address_size as u8,0,&data)?;
    Some(Sections { info,abbrev })
}

#[derive(Clone, Copy, Debug)]
pub struct Location {
    pub address: u64,
    pub line: u32,
    pub column: u32,
    pub is_stmt: bool,
}

/// A single-file, single-sequence .debug_line contribution at offset zero.
/// Lines can decrease. Addresses must not decrease. The final address
/// is exclusive and must be greater than the last row address.
pub fn lines(enc: Encoding, directory: &[u8], name: &[u8], rows: &[Location], end: u64)
    -> Option<Vec<u8>>
{
    if !supported(enc) || enc.version < 4 || rows.len() >= crate::MAX_RECORDS ||
        directory.is_empty() || name.is_empty() { return None; }
    let big = enc.big_endian;
    let addr = enc.address_size;
    let limit = u64::MAX >> (64 - 8*addr);
    let mut pc = rows.first()?.address;
    if pc >= limit-1 || end > limit || end <= rows.last()?.address { return None; }
    let mut h = vec![1,1,1,251,14,13,0,1,1,1,1,0,0,0,1,0,0,1];
    if enc.version == 5 {
        h.extend([1,1,8,1]);
        string(&mut h,directory)?;
        h.extend([2,1,8,2,15,1]);
        string(&mut h,name)?;
        h.push(0);
    } else {
        string(&mut h,directory)?;
        h.push(0);
        string(&mut h,name)?;
        h.extend([1,0,0,0]);
    }
    let mut b = Vec::new();
    two(&mut b,big,enc.version);
    if enc.version == 5 { b.extend([addr as u8,0]); }
    fixed(&mut b,h.len() as u64,enc.offset_size,big)?;
    b.extend_from_slice(&h);
    b.extend([0,1+addr as u8,2]);
    fixed(&mut b,pc,addr,big)?;
    if enc.version == 5 { b.extend([4,0]); }
    let mut line = 1i64;
    let mut stmt = true;
    for r in rows {
        if r.address != pc {
            b.push(2);
            uleb(&mut b,r.address.checked_sub(pc)?);
            pc = r.address;
        }
        b.push(3);
        sleb(&mut b,r.line as i64-line);
        line = r.line as i64;
        b.push(5);
        uleb(&mut b,r.column as u64);
        if stmt != r.is_stmt { b.push(6); stmt = r.is_stmt; }
        b.push(1);
        if b.len() > LIMIT { return None; }
    }
    b.push(2);
    uleb(&mut b,end-pc);
    b.extend([0,1,1]);
    contribution(big,enc.offset_size==8,&b)
}
