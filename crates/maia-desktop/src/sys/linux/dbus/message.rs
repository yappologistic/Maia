//! Messages: a header that says who asks what of whom, then a body of values.

use super::value::{Reader, Value, pad};

/// The longest message read or sent. A request for a file dialog is a few kilobytes; the
/// specification's own limit of 128 MB would let any program on the bus fill our memory.
pub(super) const LONGEST: usize = 8 << 20;

/// What a message is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Asks for something.
    Call,
    /// Answers a call.
    Return,
    /// Says why a call failed.
    Error,
    /// Tells whoever listens.
    Signal,
}

/// One message.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Message {
    /// What it is for.
    pub kind: Kind,
    /// Its number, by which an answer names it.
    pub serial: u32,
    /// For an answer, the number of the call.
    pub reply_to: Option<u32>,
    /// The object it is about.
    pub path: String,
    /// The interface of the member; may be empty in a call.
    pub interface: String,
    /// The method or signal.
    pub member: String,
    /// The name of an error.
    pub error: String,
    /// The connection it is for; empty for a signal to everyone.
    pub destination: String,
    /// The connection it came from, as the bus says.
    pub sender: String,
    /// The types of the body.
    pub signature: String,
    /// The caller wants no answer.
    silent: bool,
    big_endian: bool,
    /// Its values could not all be written, so it is not sent.
    unwritable: bool,
    body: Vec<u8>,
}

/// What the bytes received so far hold.
pub(super) enum Parsed {
    /// The start of a message.
    Partly,
    /// Something that is no message: nothing after it can be understood either.
    Broken,
    /// A message, and how many bytes it took.
    Whole(Box<Message>, usize),
}

impl Message {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            serial: 0,
            reply_to: None,
            path: String::new(),
            interface: String::new(),
            member: String::new(),
            error: String::new(),
            destination: String::new(),
            sender: String::new(),
            signature: String::new(),
            silent: false,
            big_endian: false,
            unwritable: false,
            body: Vec::new(),
        }
    }

    /// A call of `member` on the object at `path`.
    pub(crate) fn call(destination: &str, path: &str, interface: &str, member: &str) -> Self {
        Self {
            path: path.into(),
            interface: interface.into(),
            member: member.into(),
            destination: destination.into(),
            ..Self::new(Kind::Call)
        }
    }

    /// The answer to `call`.
    pub(crate) fn answer(call: &Self) -> Self {
        Self {
            reply_to: Some(call.serial),
            destination: call.sender.clone(),
            ..Self::new(Kind::Return)
        }
    }

    /// The refusal of `call`, with the name of the error and words for a person.
    pub(crate) fn refusal(call: &Self, error: &str, words: &str) -> Self {
        let refusal = Self {
            kind: Kind::Error,
            error: error.into(),
            ..Self::answer(call)
        };
        refusal.with(&[Value::text(words)])
    }

    /// A signal from the object at `path`.
    #[cfg(test)]
    pub(crate) fn signal(path: &str, interface: &str, member: &str) -> Self {
        Self {
            path: path.into(),
            interface: interface.into(),
            member: member.into(),
            ..Self::new(Kind::Signal)
        }
    }

    /// The same with `values` as its body. A value that cannot be written leaves the message
    /// one that is not sent.
    #[must_use]
    pub(crate) fn with(mut self, values: &[Value]) -> Self {
        self.signature = values.iter().map(Value::signature).collect();
        self.body.clear();
        self.unwritable = !values.iter().all(|value| value.write(&mut self.body));
        self
    }

    /// The values of the body; `None` when it does not hold what its signature says.
    pub(crate) fn values(&self) -> Option<Vec<Value>> {
        Reader::new(&self.body, 0, self.big_endian).all(&self.signature)
    }

    /// Whether the caller waits for an answer.
    pub(crate) fn wants_answer(&self) -> bool {
        self.kind == Kind::Call && !self.silent
    }

    /// The bytes to send, under the number `serial`; `None` when it is too long or holds text
    /// that no message can.
    pub(super) fn bytes(&self, serial: u32) -> Option<Vec<u8>> {
        /// Lets the system ask the person for a password, which can take them a while.
        const MAY_ASK: u8 = 4;
        let kind = match self.kind {
            Kind::Call => 1,
            Kind::Return => 2,
            Kind::Error => 3,
            Kind::Signal => 4,
        };
        let flags = if self.kind == Kind::Call { MAY_ASK } else { 0 };
        let mut out = vec![b'l', kind, flags, 1];
        out.extend_from_slice(&u32::try_from(self.body.len()).ok()?.to_le_bytes());
        out.extend_from_slice(&serial.to_le_bytes());
        let texts = [
            (1, &self.path, true),
            (2, &self.interface, false),
            (3, &self.member, false),
            (4, &self.error, false),
            (6, &self.destination, false),
        ];
        let field = |code, value| Value::Struct(vec![Value::Byte(code), Value::variant(value)]);
        let mut fields: Vec<Value> = texts
            .into_iter()
            .filter(|(_, text, _)| !text.is_empty())
            .map(|(code, text, path)| {
                let value = if path {
                    Value::ObjectPath(text.clone())
                } else {
                    Value::Text(text.clone())
                };
                field(code, value)
            })
            .collect();
        fields.extend(self.reply_to.map(|to| field(5, Value::Uint32(to))));
        if !self.signature.is_empty() {
            fields.push(field(8, Value::Signature(self.signature.clone())));
        }
        if self.unwritable || !Value::Array("(yv)".into(), fields).write(&mut out) {
            return None;
        }
        pad(&mut out, 8);
        out.extend_from_slice(&self.body);
        (out.len() <= LONGEST).then_some(out)
    }

    /// Reads the message at the start of `bytes`.
    pub(super) fn parse(bytes: &[u8]) -> Parsed {
        let Some(head) = bytes.first_chunk::<16>() else {
            return Parsed::Partly;
        };
        let [order, _, _, version, sizes @ ..] = head;
        let big_endian = *order == b'B';
        if !(big_endian || *order == b'l') || *version != 1 {
            return Parsed::Broken;
        }
        let number = |at: usize| {
            let four = sizes.get(at..at + 4).and_then(|four| four.try_into().ok());
            let four = four.unwrap_or_default();
            if big_endian {
                u32::from_be_bytes(four) as usize
            } else {
                u32::from_le_bytes(four) as usize
            }
        };
        let (body, fields) = (number(0), number(8));
        if body > LONGEST || fields > LONGEST {
            return Parsed::Broken;
        }
        let body_at = (16 + fields).next_multiple_of(8);
        let whole = body_at + body;
        if whole > LONGEST {
            return Parsed::Broken;
        }
        let (Some(header), Some(body)) = (bytes.get(..body_at), bytes.get(body_at..whole)) else {
            return Parsed::Partly;
        };
        match Self::read(header, body, big_endian, number(4) as u32) {
            Some(message) => Parsed::Whole(Box::new(message), whole),
            None => Parsed::Broken,
        }
    }

    fn read(header: &[u8], body: &[u8], big_endian: bool, serial: u32) -> Option<Self> {
        let kind = match header.get(1)? {
            1 => Kind::Call,
            2 => Kind::Return,
            3 => Kind::Error,
            4 => Kind::Signal,
            _ => return None,
        };
        let mut message = Self {
            serial,
            big_endian,
            silent: header.get(2)? & 1 != 0,
            body: body.to_vec(),
            ..Self::new(kind)
        };
        // The array's length stands at 12, and offsets count from the message's start.
        let fields = Reader::new(header, 12, big_endian).value("a(yv)")?;
        for field in fields.items() {
            let [Value::Byte(code), value] = field.items() else {
                return None;
            };
            let value = value.inner();
            let text = || value.as_text().map(str::to_owned);
            match code {
                1 => message.path = text()?,
                2 => message.interface = text()?,
                3 => message.member = text()?,
                4 => message.error = text()?,
                5 => {
                    let Value::Uint32(to) = value else {
                        return None;
                    };
                    message.reply_to = Some(*to);
                }
                6 => message.destination = text()?,
                7 => message.sender = text()?,
                8 => message.signature = text()?,
                // Later versions may add more; what they mean does not matter here.
                _ => {}
            }
        }
        Some(message)
    }
}
