// Adapted from Paron, MIT. See LICENSE-Paron.
use anyhow::{Result, bail, ensure};
use std::io::{self, Read};

/// Check all four NIBArchive tables before the linker publishes a package.
/// Never allocate a buffer based on an untrusted table count or field size.
pub fn validate(reader: &mut impl Read) -> Result<()> {
    fn var(input: &mut impl Read) -> Result<u32> {
        let mut result = 0;
        for shift in (0..35).step_by(7) {
            let mut byte = [0];
            input.read_exact(&mut byte)?;
            let payload = u32::from(byte[0] & 127);
            ensure!(shift != 28 || payload < 16, "NIB integer overflow");
            result |= payload << shift;
            if byte[0] & 128 != 0 {
                return Ok(result);
            }
        }
        bail!("Unterminated NIB integer")
    }
    fn skip(input: &mut impl Read, len: u64) -> Result<()> {
        ensure!(
            io::copy(&mut input.take(len), &mut io::sink())? == len,
            "Truncated NIB field"
        );
        Ok(())
    }
    let mut header = [0; 50];
    reader.read_exact(&mut header)?;
    let word = |i| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
    let [objects, keys, values, classes] = [18, 26, 34, 42].map(word);
    let offsets = [22, 30, 38, 46].map(word);
    ensure!(
        header.starts_with(b"NIBArchive")
            && word(10) == 1
            && offsets[0] == 50
            && offsets.windows(2).all(|pair| pair[0] < pair[1])
            && objects > 0
            && classes > 0,
        "Invalid NIB header"
    );
    let [a, b, c, d] = offsets;
    let mut table = reader.take(u64::from(b - a));
    for _ in 0..objects {
        ensure!(var(&mut table)? < classes, "Invalid NIB class index");
        let first = var(&mut table)?;
        let count = var(&mut table)?;
        ensure!(
            first <= values && count <= values - first,
            "Invalid NIB value range"
        );
    }
    ensure!(table.limit() == 0, "NIB object table length mismatch");
    let mut table = reader.take(u64::from(c - b));
    for _ in 0..keys {
        let len = var(&mut table)?;
        skip(&mut table, len.into())?;
    }
    ensure!(table.limit() == 0, "NIB key table length mismatch");
    let mut table = reader.take(u64::from(d - c));
    for _ in 0..values {
        ensure!(var(&mut table)? < keys, "Invalid NIB key index");
        let mut tag = [0];
        table.read_exact(&mut tag)?;
        let size = match tag[0] {
            0 => 1,
            1 => 2,
            2 | 6 => 4,
            3 | 7 => 8,
            4 | 5 | 9 => 0,
            8 => var(&mut table)?,
            10 => {
                let mut index = [0; 4];
                table.read_exact(&mut index)?;
                ensure!(
                    u32::from_le_bytes(index) < objects,
                    "Invalid NIB object reference"
                );
                continue;
            }
            other => bail!("Unknown NIB type {other}"),
        };
        if size != 0 {
            skip(&mut table, size.into())?;
        }
    }
    ensure!(table.limit() == 0, "NIB value table length mismatch");
    for _ in 0..classes {
        let length = var(reader)?;
        ensure!(length > 1, "Empty NIB class name");
        let parents = var(reader)?;
        for _ in 0..parents {
            let mut parent = [0; 4];
            reader.read_exact(&mut parent)?;
            ensure!(
                u32::from_le_bytes(parent) < classes,
                "Invalid NIB fallback class"
            );
        }
        skip(reader, u64::from(length - 1))?;
        let mut nul = [0];
        reader.read_exact(&mut nul)?;
        ensure!(nul[0] == 0, "Unterminated NIB class name");
    }
    Ok(())
}

/// One object: its class, and the run of values that describe it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Object {
    /// Index into [`Nib::classes`].
    pub class: u32,
    /// Index of the object's first value in [`Nib::values`].
    pub first_value: u32,
    /// How many values the object owns.
    pub value_count: u32,
}

/// An attribute of an object: the key it answers to, and its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    /// Index into [`Nib::keys`].
    pub key: u32,
    pub value: Value,
}

/// What a value holds. The type byte in the file says which of these it is.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// One byte holding a small number: an enumeration or a bit mask — a content
    /// mode, an autoresizing mask, a component count. Not an object index: an
    /// object is referred to by [`Value::Integer`].
    Small(u8),
    /// Two bytes read as an integer: a number too large for one byte, such as a
    /// constraint's priority.
    Short(i16),
    /// Four bytes read as an integer: a number too large for two bytes, such as
    /// the control event of a text field. Not an object index either.
    Long(i32),
    /// A boolean that is false.
    Flag,
    /// A boolean that is true.
    Empty,
    /// Four bytes read as a float — a colour component, an alpha.
    Number(f32),
    /// Four bytes read as an integer.
    Integer(i32),
    /// Eight bytes holding an integer: a font descriptor's options, or a negative
    /// number, which `ibtool` never writes any shorter.
    Eight([u8; 8]),
    /// Eight bytes read as a double — a font size, a coordinate.
    Double(f64),
    /// Length-prefixed bytes. Usually a string — an attribute name, a label's
    /// text — but not always: colour components and geometry arrive this way too,
    /// so the payload is kept as it is.
    Bytes(Vec<u8>),
    /// No object at all: an attribute that is present and nil.
    Nil,
}

/// A parsed nib.
#[derive(Debug, Clone, PartialEq)]
pub struct Nib {
    pub objects: Vec<Object>,
    /// Attribute names, in the file's own order.
    pub keys: Vec<String>,
    /// Every value, in the file's order: the sequence object runs index into.
    pub values: Vec<Attribute>,
    /// Classes, by the index objects use.
    pub classes: Vec<ClassEntry>,
    /// The unnamed integer the header carries: 10 in every file measured.
    pub header_constant: u32,
    /// Bytes that follow the class table — `LNE\0`, and `LSE\0` in a view nib.
    pub trailer: Vec<u8>,
}

/// A class an object can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassEntry {
    pub name: String,
    /// Four bytes `UIFont` and `UIColor` carry and the rest do not.
    pub extra: Option<[u8; 4]>,
}

impl Nib {
    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(
            50 + self.objects.len() * 4
                + self.values.len() * 6
                + self.keys.iter().map(|k| k.len() + 1).sum::<usize>(),
        );
        out.extend_from_slice(b"NIBArchive");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&self.header_constant.to_le_bytes());
        out.resize(50, 0);
        // Patch each table offset as we reach it. No intermediate table buffers.
        fn table(out: &mut [u8], at: usize, count: usize) {
            let offset = out.len() as u32;
            out[at..at + 4].copy_from_slice(&(count as u32).to_le_bytes());
            out[at + 4..at + 8].copy_from_slice(&offset.to_le_bytes());
        }
        table(&mut out, 18, self.objects.len());
        for object in &self.objects {
            write_varint(&mut out, object.class);
            write_varint(&mut out, object.first_value);
            write_varint(&mut out, object.value_count);
        }

        table(&mut out, 26, self.keys.len());
        for key in &self.keys {
            write_varint(&mut out, key.len() as u32);
            out.extend_from_slice(key.as_bytes());
        }

        table(&mut out, 34, self.values.len());
        for attribute in &self.values {
            write_attribute(&mut out, attribute);
        }

        table(&mut out, 42, self.classes.len());
        for class in &self.classes {
            write_varint(&mut out, class.name.len() as u32 + 1);
            match class.extra {
                Some(extra) => {
                    write_varint(&mut out, 1);
                    out.extend_from_slice(&extra);
                }
                None => write_varint(&mut out, 0),
            }
            out.extend_from_slice(class.name.as_bytes());
            out.push(0);
        }

        out.extend_from_slice(&self.trailer);
        out
    }
}

/// A variable-length integer, written the way the tables carry them: seven bits
/// a byte, least significant first, and the last byte has its high bit set.
fn write_varint(out: &mut Vec<u8>, value: u32) {
    let mut rest = value;
    while rest > 0x7f {
        out.push((rest & 0x7f) as u8);
        rest >>= 7;
    }
    out.push(rest as u8 | 0x80);
}

/// One value record.
fn write_attribute(out: &mut Vec<u8>, attribute: &Attribute) {
    write_varint(out, attribute.key);
    match &attribute.value {
        Value::Small(value) => {
            out.push(0x00);
            out.push(*value);
        }
        Value::Short(value) => {
            out.push(0x01);
            out.extend_from_slice(&value.to_le_bytes());
        }
        Value::Long(value) => {
            out.push(0x02);
            out.extend_from_slice(&value.to_le_bytes());
        }
        Value::Eight(bytes) => {
            out.push(0x03);
            out.extend_from_slice(bytes);
        }
        Value::Flag => out.push(0x04),
        Value::Empty => out.push(0x05),
        Value::Number(number) => {
            out.push(0x06);
            out.extend_from_slice(&number.to_le_bytes());
        }
        Value::Double(number) => {
            out.push(0x07);
            out.extend_from_slice(&number.to_le_bytes());
        }
        Value::Bytes(bytes) => {
            out.push(0x08);
            write_varint(out, bytes.len() as u32);
            out.extend_from_slice(bytes);
        }
        Value::Nil => out.push(0x09),
        Value::Integer(number) => {
            out.push(0x0a);
            out.extend_from_slice(&number.to_le_bytes());
        }
    }
}

/// NIB key tables grow after insertion. Storyboard dictionaries grow
/// usually grow before insertion at capacity. If the insertion fills
/// the last free bucket, it participates in the rehash instead.
pub(crate) fn key_order(keys: Vec<&str>, dictionary: bool) -> Vec<&str> {
    fn place<'a>(table: &mut [Option<&'a str>], key: &'a str) {
        let mut h = key.encode_utf16().count() as u64;
        let length = h;
        let mut units = key.encode_utf16();
        for _ in 0..length / 4 {
            h = h.wrapping_mul(67503105);
            for weight in [16974593, 66049, 257, 1] {
                h = h.wrapping_add(u64::from(units.next().unwrap()) * weight);
            }
        }
        for unit in units {
            h = h.wrapping_mul(257).wrapping_add(unit.into());
        }
        let mut i = h.wrapping_add(h << (length & 31)) as usize % table.len();
        while table[i].is_some() {
            i = (i + 1) % table.len();
        }
        table[i] = Some(key);
    }
    let mut table = vec![None; 3];
    let mut limit = 3;
    let mut sizes = [
        (7, 6),
        (13, 11),
        (23, 19),
        (41, 32),
        (71, 52),
        (127, 85),
        (191, 118),
        (251, 155),
        (383, 237),
        (631, 390),
        (1087, 672),
        (1723, 1065),
    ]
    .into_iter();
    for (i, key) in keys.into_iter().enumerate() {
        let insert_first = !dictionary || i + 1 == table.len();
        if insert_first {
            place(&mut table, key);
        }
        if (dictionary && i == limit) || (!dictionary && (i > limit || i + 1 == table.len())) {
            let (size, cap) = sizes.next().unwrap_or((table.len() * 2 + 1, table.len()));
            let mut next = vec![None; size];
            for k in table.into_iter().flatten() {
                place(&mut next, k);
            }
            table = next;
            limit = cap;
        }
        if !insert_first {
            place(&mut table, key);
        }
    }
    table.into_iter().flatten().collect()
}

impl Nib {
    // Visit attribute keys in the order UIKit encounters their objects.
    pub fn order_keys(&mut self) {
        let mut seen = vec![false; self.objects.len()];
        let mut used = vec![false; self.keys.len()];
        let mut keys = Vec::with_capacity(self.keys.len());
        let mut stack = vec![(0, 0)];
        seen[0] = true;
        while let Some((id, i)) = stack.pop() {
            let o = &self.objects[id];
            if i >= o.value_count {
                continue;
            }
            stack.push((id, i + 1));
            let a = &self.values[(o.first_value + i) as usize];
            if !std::mem::replace(&mut used[a.key as usize], true) {
                keys.push(self.keys[a.key as usize].as_str());
            }
            // The navigation item points back to its bar. Visit the bar's
            // keys when the owning navigation controller encodes it.
            if self.keys[a.key as usize] == "UINavigationBar"
                && self.classes[o.class as usize].name == "UINavigationItem"
            {
                continue;
            }
            if let Value::Integer(n) = a.value
                && !std::mem::replace(&mut seen[n as usize], true)
            {
                stack.push((n as usize, 0));
            }
        }
        // A standalone navigation item can be the only reference to its bar.
        keys.extend(
            self.keys
                .iter()
                .zip(used)
                .filter_map(|(key, used)| (!used).then_some(key.as_str())),
        );
        let order = key_order(keys, false);
        let map: std::collections::HashMap<_, _> = order
            .iter()
            .enumerate()
            .map(|(i, k)| (*k, i as u32))
            .collect();
        for a in &mut self.values {
            a.key = map[self.keys[a.key as usize].as_str()];
        }
        self.keys = order.into_iter().map(str::to_owned).collect();
    }
}
