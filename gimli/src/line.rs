// SPDX-License-Identifier: GPL-3.0-only
//! Source line matrix for non-segmented DWARF 2–5.
use crate::{Dwarf, Encoding, Unit, Value, read_attribute, MAX_RECORDS};
use dwarf_line::{advance, increment, special};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File<'a> {
    pub name: &'a [u8],
    pub directory: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub address: u64,
    pub op_index: u64,
    pub file: u64,
    pub line: u64,
    pub column: u64,
    pub is_stmt: bool,
    pub basic_block: bool,
    pub end_sequence: bool,
    pub prologue_end: bool,
    pub epilogue_begin: bool,
    pub isa: u64,
    pub discriminator: u64,
}

impl Row {
    fn start(stmt: bool) -> Self {
        Row { address: 0, op_index: 0, file: 1, line: 1, column: 0,
              is_stmt: stmt, basic_block: false, end_sequence: false,
              prologue_end: false, epilogue_begin: false, isa: 0, discriminator: 0 }
    }
}

#[derive(Debug)]
pub struct Program<'a> {
    pub version: u16,
    pub directories: Vec<&'a [u8]>,
    pub files: Vec<File<'a>>,
    pub rows: Vec<Row>,
    pub end: usize,
}

impl<'a> Program<'a> {
    pub fn file(&self, index: u64) -> Option<&File<'a>> {
        self.files.get(index.checked_sub(if self.version < 5 { 1 } else { 0 })? as usize)
    }

    /// Return the last row before the address advances. Ignore empty
    /// intervals and gaps between sequences. Operation slots share a PC.
    pub fn lookup(&self, pc: u64) -> Option<&Row> {
        self.rows.windows(2).find_map(|pair| {
            let a = &pair[0];
            (!a.end_sequence && a.address <= pc && pc < pair[1].address).then_some(a)
        })
    }
}

struct Reader<'a> {
    xs: &'a [u8],
    big: bool,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let out = self.xs.get(..n)?;
        self.xs = self.xs.get(n..)?;
        Some(out)
    }
    fn fixed(&mut self, n: usize) -> Option<u64> {
        dwarf_bytes::read(self.take(n)?, 0, n, self.big)
    }
    fn byte(&mut self) -> Option<u8> { Some(self.fixed(1)? as u8) }
    fn leb(&mut self, signed: bool) -> Option<u64> {
        let (v, end) = dwarf_leb::number(self.xs, 0, signed)?;
        self.take(end)?;
        Some(v)
    }
    fn string(&mut self) -> Option<&'a [u8]> {
        let (_, len, end) = dwarf_form::cstring(self.xs, 0)?;
        self.take(end)?.get(..len)
    }
    fn legacy_file(&mut self, name: &'a [u8]) -> Option<File<'a>> {
        let directory = self.leb(false)?;
        self.leb(false)?;
        self.leb(false)?;
        Some(File { name, directory })
    }
    fn table(&mut self, dwarf: &Dwarf<'a>, enc: Encoding) -> Option<Vec<File<'a>>> {
        let mut descriptors = Vec::new();
        for _ in 0..self.byte()? {
            let kind = u16::try_from(self.leb(false)?).ok()?;
            let form = u16::try_from(self.leb(false)?).ok()?;
            // Path, directory index, timestamp, size, MD5, vendor source.
            if !matches!(form, 5|6|7|8|11|14|15|30|31) { return None; }
            descriptors.push((kind, form));
        }
        if descriptors.iter().filter(|x| x.0 == 1).count() != 1 { return None; }
        let count = self.leb(false)? as usize;
        if count.checked_mul(descriptors.len())? > MAX_RECORDS { return None; }
        let mut files = Vec::new();
        for _ in 0..count {
            let mut directory = 0;
            let mut path = None;
            for &(kind, form) in &descriptors {
                let (attr, end) = read_attribute(self.xs, 0, enc, (kind, form, 0))?;
                self.take(end)?;
                if kind == 1 { path = Some(dwarf.string(attr)?); }
                if kind == 2 {
                    if let Value::Unsigned(k) = attr.value { directory = k; } else { return None; }
                }
            }
            files.push(File { name: path?, directory });
        }
        Some(files)
    }
}

impl<'a> Dwarf<'a> {
    /// Follow the root DIE's DW_AT_stmt_list to an independent line program.
    pub fn lines(&self, unit: &Unit<'a>) -> Option<Program<'a>> {
        let attr = unit.entries.first()?.attr(0x10)?;
        if !matches!(attr.form, 6|7|23) { return None; }
        if let Value::Unsigned(off) = attr.value {
            self.program(off as usize, unit.encoding.address_size)
        } else { None }
    }

    pub fn program(&self, offset: usize, mut addr: usize) -> Option<Program<'a>> {
        let big = self.big_endian;
        let (width, start, end) = dwarf_unit::extent(self.line, offset, big)?;
        let mut code = Reader { xs: self.line.get(start..end)?, big };
        let version = code.fixed(2)? as u16;
        if !(2..=5).contains(&version) { return None; }
        if version == 5 {
            addr = code.byte()? as usize;
            if code.byte()? != 0 { return None; }
        }
        let limit = match addr { 1 => 255, 2 => 65535, 4 => u32::MAX as u64, 8 => u64::MAX, _ => return None };
        let header_size = code.fixed(width)? as usize;
        let mut h = Reader { xs: code.take(header_size)?, big };
        let stride = h.byte()?;
        let ops = if version >= 4 { h.byte()? } else { 1 };
        let stmt = h.byte()? != 0;
        let base = h.byte()?;
        let range = h.byte()?;
        let first = h.byte()?;
        if stride == 0 || ops == 0 || range == 0 || first == 0 { return None; }
        let lengths = h.take(first as usize - 1)?;
        let mut directories = Vec::new();
        let mut files = Vec::new();
        if version < 5 {
            loop {
                let name = h.string()?;
                if name.is_empty() { break; }
                if directories.len() == MAX_RECORDS { return None; }
                directories.push(name);
            }
            loop {
                let name = h.string()?;
                if name.is_empty() { break; }
                if files.len() == MAX_RECORDS { return None; }
                files.push(h.legacy_file(name)?);
            }
        } else {
            let enc = Encoding { version, offset_size: width, address_size: addr, big_endian: big };
            for dir in h.table(self, enc)? { directories.push(dir.name); }
            files = h.table(self, enc)?;
        }
        if !h.xs.is_empty() { return None; }
        let mut row = Row::start(stmt);
        let mut rows = Vec::new();
        let mut open = false;
        while !code.xs.is_empty() {
            open = true;
            let opcode = code.byte()?;
            let mut emit = false;
            let mut count = None;
            match opcode {
                0 => {
                    let len = code.leb(false)? as usize;
                    let mut sub = Reader { xs: code.take(len)?, big };
                    match sub.byte()? {
                        1 => { row.end_sequence = true; emit = true; }
                        2 => {
                            let dest = sub.fixed(addr)?;
                            if dest < row.address || dest >= limit - 1 { return None; }
                            row.address = dest;
                            row.op_index = 0;
                        }
                        3 if version <= 4 => {
                            if files.len() == MAX_RECORDS { return None; }
                            let name = sub.string()?;
                            files.push(sub.legacy_file(name)?);
                        }
                        4 => row.discriminator = sub.leb(false)?,
                        _ => continue,
                    }
                    if !sub.xs.is_empty() { return None; }
                }
                n if n >= first => {
                    let (delta, bits) = special(opcode, first, base, range)?;
                    row.line = increment(row.line, bits);
                    count = Some(delta);
                    emit = true;
                }
                1 => emit = true,
                2 => count = Some(code.leb(false)?),
                3 => row.line = increment(row.line, code.leb(true)?),
                4 => row.file = code.leb(false)?,
                5 => row.column = code.leb(false)?,
                6 => row.is_stmt = !row.is_stmt,
                7 => row.basic_block = true,
                8 => count = Some(special(255, first, base, range)?.0),
                9 => {
                    row.address = advance(row.address, 0, code.fixed(2)?, 1, 1, limit)?.0;
                    row.op_index = 0;
                }
                10 => row.prologue_end = true,
                11 => row.epilogue_begin = true,
                12 => row.isa = code.leb(false)?,
                _ => for _ in 0..*lengths.get(opcode as usize - 1)? { code.leb(false)?; },
            }
            if let Some(n) = count {
                (row.address, row.op_index) = advance(row.address, row.op_index, n, stride, ops, limit)?;
            }
            if emit {
                if rows.len() == MAX_RECORDS { return None; }
                rows.push(row);
                if row.end_sequence {
                    row = Row::start(stmt);
                    open = false;
                } else {
                    row.discriminator = 0;
                    row.basic_block = false;
                    row.prologue_end = false;
                    row.epilogue_begin = false;
                }
            }
        }
        if open { return None; }
        Some(Program { version, directories, files, rows, end })
    }
}
