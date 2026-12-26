//! Values as D-Bus writes them: each at its own alignment, described by a signature.
//!
//! What comes in is checked as the specification asks (text is UTF-8 and ends in a nul,
//! padding is zero, lengths stay inside the message) and bounded in depth and number, so no
//! message can make the reader recurse or allocate without end.

/// The deepest nesting the specification allows, containers and variants together.
const DEEPEST: usize = 64;
/// The most values one message may hold. The longest real ones, file filters and paths, hold a
/// few thousand; each takes far more memory than its bytes on the wire.
const MOST_VALUES: usize = 1 << 18;
/// The longest array the specification allows.
const LONGEST_ARRAY: usize = 64 << 20;

/// A value with its type, under the names that D-Bus has for them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Byte(u8),
    Bool(bool),
    Int16(i16),
    Uint16(u16),
    Int32(i32),
    Uint32(u32),
    Int64(i64),
    Uint64(u64),
    Double(f64),
    Text(String),
    ObjectPath(String),
    Signature(String),
    /// The place of a descriptor among those sent along.
    Handle(u32),
    /// An array of bytes.
    Bytes(Vec<u8>),
    /// The signature of the elements, which an empty array has too, then the elements.
    Array(String, Vec<Value>),
    Struct(Vec<Value>),
    /// A key and its value; only ever in an array.
    Entry(Box<(Value, Value)>),
    Variant(Box<Value>),
}

impl Value {
    /// Text.
    pub(crate) fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    /// An array of texts.
    pub(crate) fn texts<T: Into<String>>(texts: impl IntoIterator<Item = T>) -> Self {
        Self::Array("s".into(), texts.into_iter().map(Self::text).collect())
    }

    /// A value inside a variant.
    pub(crate) fn variant(value: Self) -> Self {
        Self::Variant(Box::new(value))
    }

    /// Named options (`a{sv}`).
    pub(crate) fn options<'a>(entries: impl IntoIterator<Item = (&'a str, Self)>) -> Self {
        let entry = |(name, value)| Self::Entry(Box::new((Self::text(name), Self::variant(value))));
        Self::Array("{sv}".into(), entries.into_iter().map(entry).collect())
    }

    /// The value with the variants around it taken off.
    pub(crate) fn inner(&self) -> &Self {
        let mut value = self;
        while let Self::Variant(inside) = value {
            value = inside;
        }
        value
    }

    /// The text of a text, path or signature.
    pub(crate) fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) | Self::ObjectPath(text) | Self::Signature(text) => Some(text),
            _ => None,
        }
    }

    /// The elements of an array or the fields of a struct.
    pub(crate) fn items(&self) -> &[Self] {
        match self {
            Self::Array(_, items) | Self::Struct(items) => items,
            _ => &[],
        }
    }

    /// Named options (`a{sv}`) by name, their variants taken off.
    pub(crate) fn named(&self) -> impl Iterator<Item = (&str, &Self)> {
        self.items().iter().filter_map(|item| match item {
            Self::Entry(entry) => Some((entry.0.as_text()?, entry.1.inner())),
            _ => None,
        })
    }

    /// Its type, as D-Bus writes types.
    pub(crate) fn signature(&self) -> String {
        let mut out = String::new();
        self.sign(&mut out);
        out
    }

    fn sign(&self, out: &mut String) {
        let one = match self {
            Self::Byte(_) => 'y',
            Self::Bool(_) => 'b',
            Self::Int16(_) => 'n',
            Self::Uint16(_) => 'q',
            Self::Int32(_) => 'i',
            Self::Uint32(_) => 'u',
            Self::Int64(_) => 'x',
            Self::Uint64(_) => 't',
            Self::Double(_) => 'd',
            Self::Text(_) => 's',
            Self::ObjectPath(_) => 'o',
            Self::Signature(_) => 'g',
            Self::Handle(_) => 'h',
            Self::Variant(_) => 'v',
            Self::Bytes(_) => return out.push_str("ay"),
            Self::Array(element, _) => {
                out.push('a');
                return out.push_str(element);
            }
            Self::Struct(fields) => {
                out.push('(');
                for field in fields {
                    field.sign(out);
                }
                ')'
            }
            Self::Entry(entry) => {
                out.push('{');
                entry.0.sign(out);
                entry.1.sign(out);
                '}'
            }
        };
        out.push(one);
    }

    /// Appends the value to `out`, whose start is aligned to 8 in the message. False when it
    /// cannot be sent: text with a nul in it, an element of another type than its array's, or
    /// a length no message can have.
    pub(super) fn write(&self, out: &mut Vec<u8>) -> bool {
        match self {
            Self::Byte(n) => out.push(*n),
            Self::Bool(yes) => put(out, &u32::from(*yes).to_le_bytes()),
            Self::Int16(n) => put(out, &n.to_le_bytes()),
            Self::Uint16(n) => put(out, &n.to_le_bytes()),
            Self::Int32(n) => put(out, &n.to_le_bytes()),
            Self::Uint32(n) | Self::Handle(n) => put(out, &n.to_le_bytes()),
            Self::Int64(n) => put(out, &n.to_le_bytes()),
            Self::Uint64(n) => put(out, &n.to_le_bytes()),
            Self::Double(n) => put(out, &n.to_le_bytes()),
            Self::Text(text) | Self::ObjectPath(text) => {
                let Ok(length) = u32::try_from(text.len()) else {
                    return false;
                };
                put(out, &length.to_le_bytes());
                return end_text(text, out);
            }
            Self::Signature(text) => {
                let Ok(length) = u8::try_from(text.len()) else {
                    return false;
                };
                out.push(length);
                return end_text(text, out);
            }
            Self::Variant(value) => {
                return Self::Signature(value.signature()).write(out) && value.write(out);
            }
            Self::Struct(fields) => {
                pad(out, 8);
                return !fields.is_empty() && fields.iter().all(|field| field.write(out));
            }
            Self::Entry(entry) => {
                pad(out, 8);
                return entry.0.write(out) && entry.1.write(out);
            }
            Self::Bytes(bytes) => {
                return write_array(out, 1, |out| {
                    out.extend_from_slice(bytes);
                    true
                });
            }
            Self::Array(element, items) => {
                let align = element.bytes().next().map_or(1, alignment);
                return write_array(out, align, |out| {
                    items
                        .iter()
                        .all(|item| item.signature() == *element && item.write(out))
                });
            }
        }
        true
    }
}

fn write_array(out: &mut Vec<u8>, align: usize, items: impl FnOnce(&mut Vec<u8>) -> bool) -> bool {
    pad(out, 4);
    let length_at = out.len();
    out.extend_from_slice(&[0; 4]);
    pad(out, align);
    let start = out.len();
    let written = items(out);
    let length = out.len() - start;
    let Some(length) = u32::try_from(length)
        .ok()
        .filter(|_| length <= LONGEST_ARRAY)
    else {
        return false;
    };
    if let Some(place) = out.get_mut(length_at..length_at + 4) {
        place.copy_from_slice(&length.to_le_bytes());
    }
    written
}

/// The text itself and the nul after it.
fn end_text(text: &str, out: &mut Vec<u8>) -> bool {
    out.extend_from_slice(text.as_bytes());
    out.push(0);
    !text.contains('\0')
}

/// A number, at the alignment of its size.
fn put(out: &mut Vec<u8>, bytes: &[u8]) {
    pad(out, bytes.len());
    out.extend_from_slice(bytes);
}

pub(super) fn pad(out: &mut Vec<u8>, to: usize) {
    out.resize(out.len().next_multiple_of(to), 0);
}

fn alignment(kind: u8) -> usize {
    match kind {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

/// The first complete type of `signature` and what is after it; `None` when it is none.
fn split_type(signature: &str) -> Option<(&str, &str)> {
    signature.split_at_checked(type_length(signature.as_bytes(), 0)?)
}

fn type_length(signature: &[u8], depth: usize) -> Option<usize> {
    if depth > DEEPEST {
        return None;
    }
    let rest = signature.get(1..)?;
    match signature.first()? {
        b'y' | b'b' | b'n' | b'q' | b'i' | b'u' | b'x' | b't' | b'd' | b's' | b'o' | b'g'
        | b'h' | b'v' => Some(1),
        b'a' if rest.first() == Some(&b'{') => {
            let key = rest.get(1)?;
            if matches!(key, b'a' | b'(' | b'{' | b'v') {
                return None;
            }
            let value = type_length(rest.get(2..)?, depth + 1)?;
            type_length(rest.get(1..2)?, depth + 1)?;
            (rest.get(2 + value) == Some(&b'}')).then_some(value + 4)
        }
        b'a' => Some(1 + type_length(rest, depth + 1)?),
        b'(' => {
            let mut length = 0;
            while rest.get(length)? != &b')' {
                length += type_length(rest.get(length..)?, depth + 1)?;
            }
            (length > 0).then_some(length + 2)
        }
        _ => None,
    }
}

/// Reads values from bytes whose start is aligned to 8 in the message.
pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    pub(super) at: usize,
    big_endian: bool,
    depth: usize,
    left: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8], at: usize, big_endian: bool) -> Self {
        Self {
            bytes,
            at,
            big_endian,
            depth: 0,
            left: MOST_VALUES,
        }
    }

    /// Every value of `signature`. `None` when the bytes are not that, whole.
    pub(super) fn all(mut self, mut signature: &str) -> Option<Vec<Value>> {
        let mut values = Vec::new();
        while !signature.is_empty() {
            let (one, rest) = split_type(signature)?;
            values.push(self.value(one)?);
            signature = rest;
        }
        (self.at == self.bytes.len()).then_some(values)
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(length)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }

    fn align(&mut self, to: usize) -> Option<()> {
        let padding = self.at.next_multiple_of(to) - self.at;
        self.take(padding)?
            .iter()
            .all(|&byte| byte == 0)
            .then_some(())
    }

    fn number<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.align(N)?;
        let mut bytes: [u8; N] = self.take(N)?.try_into().ok()?;
        if self.big_endian {
            bytes.reverse();
        }
        Some(bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.number().map(u32::from_le_bytes)
    }

    fn text(&mut self, length: usize) -> Option<String> {
        let text = std::str::from_utf8(self.take(length)?).ok()?;
        (self.take(1)? == [0] && !text.contains('\0')).then(|| text.to_owned())
    }

    fn signature(&mut self) -> Option<String> {
        let length = *self.take(1)?.first()?;
        self.text(length.into())
    }

    /// One value of the complete type `signature`.
    pub(super) fn value(&mut self, signature: &str) -> Option<Value> {
        self.left = self.left.checked_sub(1)?;
        self.depth += 1;
        if self.depth > DEEPEST {
            return None;
        }
        let value = self.value_inside(signature)?;
        self.depth -= 1;
        Some(value)
    }

    fn value_inside(&mut self, signature: &str) -> Option<Value> {
        Some(match signature.bytes().next()? {
            b'y' => Value::Byte(*self.take(1)?.first()?),
            b'b' => Value::Bool(match self.u32()? {
                0 => false,
                1 => true,
                _ => return None,
            }),
            b'n' => Value::Int16(i16::from_le_bytes(self.number()?)),
            b'q' => Value::Uint16(u16::from_le_bytes(self.number()?)),
            b'i' => Value::Int32(i32::from_le_bytes(self.number()?)),
            b'u' => Value::Uint32(self.u32()?),
            b'h' => Value::Handle(self.u32()?),
            b'x' => Value::Int64(i64::from_le_bytes(self.number()?)),
            b't' => Value::Uint64(u64::from_le_bytes(self.number()?)),
            b'd' => Value::Double(f64::from_le_bytes(self.number()?)),
            kind @ (b's' | b'o') => {
                let length = self.u32()?.try_into().ok()?;
                let text = self.text(length)?;
                if kind == b's' {
                    Value::Text(text)
                } else {
                    Value::ObjectPath(text)
                }
            }
            b'g' => Value::Signature(self.signature()?),
            b'v' => {
                let inside = self.signature()?;
                let (one, rest) = split_type(&inside)?;
                if !rest.is_empty() {
                    return None;
                }
                Value::variant(self.value(one)?)
            }
            b'a' => self.array(signature.get(1..)?)?,
            b'(' => {
                self.align(8)?;
                let mut inside = signature.get(1..signature.len().checked_sub(1)?)?;
                let mut fields = Vec::new();
                while !inside.is_empty() {
                    let (one, rest) = split_type(inside)?;
                    fields.push(self.value(one)?);
                    inside = rest;
                }
                Value::Struct(fields)
            }
            b'{' => {
                self.align(8)?;
                let key = self.value(signature.get(1..2)?)?;
                let value = self.value(signature.get(2..signature.len().checked_sub(1)?)?)?;
                Value::Entry(Box::new((key, value)))
            }
            _ => return None,
        })
    }

    fn array(&mut self, element: &str) -> Option<Value> {
        let length = usize::try_from(self.u32()?).ok()?;
        self.align(alignment(element.bytes().next()?))?;
        if length > LONGEST_ARRAY {
            return None;
        }
        let end = self.at.checked_add(length)?;
        if end > self.bytes.len() {
            return None;
        }
        if element == "y" {
            return Some(Value::Bytes(self.take(length)?.to_vec()));
        }
        let mut items = Vec::new();
        while self.at < end {
            items.push(self.value(element)?);
        }
        (self.at == end).then(|| Value::Array(element.to_owned(), items))
    }
}
