// SPDX-License-Identifier: GPL-3.0-only
//! Section-backed DWARF reader. The record decoders are proved in Rattle.
//! This Rust adapter is covered by differential tests.
use std::collections::BTreeMap;
use dwarf_abbrev::{attribute, declaration, small};
use dwarf_form::{block, cstring, integer};
use dwarf_leb::number;
pub use dwarf_unit::{header, Header};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoding {
    pub version: u16,
    pub offset_size: usize,
    pub address_size: usize,
    pub big_endian: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    Unsigned(u64),
    Signed(i64),
    Flag(bool),
    String(&'a [u8]),
    Block(&'a [u8]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attribute<'a> {
    pub name: u16,
    /// Effective form after any DW_FORM_indirect chain.
    pub form: u16,
    pub value: Value<'a>,
}

#[derive(Clone, Debug)]
pub struct Entry<'a> {
    /// Offset from the start of this unit, including its initial length.
    pub offset: usize,
    pub depth: usize,
    pub tag: u16,
    pub code: u64,
    pub children: bool,
    /// Original abbreviation forms in wire order, including DW_FORM_indirect.
    pub declared_forms: Vec<u16>,
    pub attributes: Vec<Attribute<'a>>,
}

impl<'a> Entry<'a> {
    pub fn attr(&self, name: u16) -> Option<Attribute<'a>> {
        self.attributes.iter().find(|a| a.name == name).copied()
    }
}

#[derive(Debug)]
pub struct Unit<'a> {
    pub encoding: Encoding,
    pub kind: u8,
    pub offset: usize,
    pub end: usize,
    pub abbrev_offset: usize,
    pub entries: Vec<Entry<'a>>,
}

#[derive(Clone, Debug)]
pub struct Abbreviation {
    pub tag: u16,
    pub children: bool,
    pub attributes: Vec<(u16, u16, u64)>,
}

const MAX_RECORDS: usize = 262144;

/// Parse one complete, zero-terminated abbreviation table. Require a
/// terminator even when the table ends at the section boundary.
pub fn abbreviations(xs: &[u8], mut pos: usize) -> Option<BTreeMap<u64, Abbreviation>> {
    let mut out = BTreeMap::new();
    let mut budget = MAX_RECORDS;
    loop {
        let (code, tag, children, next) = declaration(xs, pos)?;
        if code == 0 { return Some(out); }
        budget = budget.checked_sub(1)?;
        pos = next;
        let mut attrs = Vec::new();
        loop {
            let (name, form, implicit, next) = attribute(xs, pos)?;
            pos = next;
            if name == 0 { break; }
            budget = budget.checked_sub(1)?;
            attrs.push((name, form, implicit));
        }
        let ab = Abbreviation { tag, children, attributes: attrs };
        if out.insert(code, ab).is_some() { return None; }
    }
}

/// Decode a single attribute, following DW_FORM_indirect. Give the reader
/// only the bytes inside the enclosing unit. No linked sections are followed.
pub fn read_attribute(xs: &[u8], mut pos: usize, enc: Encoding, spec: (u16, u16, u64))
    -> Option<(Attribute<'_>, usize)>
{
    let (name, mut form, implicit) = spec;
    if !matches!(enc.version, 2..=5) || !matches!(enc.offset_size, 4|8)
        || !matches!(enc.address_size, 1|2|4|8) || name == 0 { return None; }
    if form == 22 {
        while form == 22 {
            (form, pos) = small(xs, pos)?;
        }
        // No implicit value was provided by this abbreviation.
        if form == 33 { return None; }
    }
    let big = enc.big_endian;
    let (value, end) = if matches!(form, 3|4|8|9|10|24|30) {
        let (start, stop, end) = block(xs, pos, form, big)?;
        let bytes = xs.get(start..stop)?;
        (if form == 8 { Value::String(bytes) } else { Value::Block(bytes) }, end)
    } else {
        let (bits, end) = integer(xs, pos, form, enc.version, enc.offset_size, enc.address_size, implicit, big)?;
        let val = match form {
            12|25 => Value::Flag(bits != 0),
            13|33 => Value::Signed(bits as i64),
            _ => Value::Unsigned(bits),
        };
        (val, end)
    };
    Some((Attribute { name, form, value }, end))
}

/// The caller supplies decompressed and already relocated sections.
#[derive(Clone, Copy, Debug, Default)]
pub struct Dwarf<'a> {
    pub info: &'a [u8],
    pub abbrev: &'a [u8],
    pub strings: &'a [u8],
    pub line_strings: &'a [u8],
    pub line: &'a [u8],
    pub big_endian: bool,
}

impl<'a> Dwarf<'a> {
    /// Read one complete, balanced tree at a section-relative unit offset.
    pub fn unit(&self, offset: usize) -> Option<Unit<'a>> {
        let (width, version, kind, addr, abbrev, _, _, mut pos, end) =
            header(self.info, offset, self.big_endian)?;
        let encoding = Encoding { version, offset_size: width, address_size: addr as usize,
                                  big_endian: self.big_endian };
        let abbrev_offset = abbrev as usize;
        let table = abbreviations(self.abbrev, abbrev_offset)?;
        let xs = self.info.get(..end)?;
        let mut entries = Vec::new();
        let mut depth = 0usize;
        let mut budget = MAX_RECORDS;
        while pos < end {
            let at = pos.checked_sub(offset)?;
            let (code, next) = number(xs, pos, false)?;
            pos = next;
            if code == 0 {
                depth = depth.checked_sub(1)?;
                continue;
            }
            if depth == 0 && !entries.is_empty() { return None; }
            let ab = table.get(&code)?;
            budget = budget.checked_sub(1 + ab.attributes.len())?;
            let mut attrs = Vec::with_capacity(ab.attributes.len());
            for &spec in &ab.attributes {
                let (attr, end) = read_attribute(xs, pos, encoding, spec)?;
                attrs.push(attr);
                pos = end;
            }
            entries.push(Entry { offset: at, depth, tag: ab.tag, code,
                                 children: ab.children, declared_forms: ab.attributes.iter().map(|a| a.1).collect(),
                                 attributes: attrs });
            if ab.children { depth += 1; }
        }
        if depth != 0 || entries.is_empty() { return None; }
        Some(Unit { encoding, kind, offset, end, abbrev_offset, entries })
    }

    /// Resolve inline, .debug_str, or .debug_line_str strings. Indexed
    /// and supplementary references are left for the caller.
    pub fn string(&self, attr: Attribute<'a>) -> Option<&'a [u8]> {
        let (xs, offset) = match (attr.form, attr.value) {
            (8, Value::String(bytes)) => return Some(bytes),
            (14, Value::Unsigned(n)) => (self.strings, n as usize),
            (31, Value::Unsigned(n)) => (self.line_strings, n as usize),
            _ => return None,
        };
        let (start, end, _) = cstring(xs, offset)?;
        xs.get(start..end)
    }
}

pub mod line;
pub mod write;
