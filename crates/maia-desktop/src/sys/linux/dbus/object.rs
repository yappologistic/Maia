use std::io;

use super::bus::Voice;
use super::message::{Kind, Message};
use super::value::Value;

const INTROSPECTABLE: &str = "org.freedesktop.DBus.Introspectable";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const PEER: &str = "org.freedesktop.DBus.Peer";

/// What a call gets back.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Answer {
    /// These values.
    Values(Vec<Value>),
    /// The name of an error, and words for a person.
    Refusal(&'static str, String),
}

impl Answer {
    /// The call asks for a method there is not.
    pub(crate) fn no_such_method() -> Self {
        Self::Refusal(
            "org.freedesktop.DBus.Error.UnknownMethod",
            "No such method".into(),
        )
    }

    /// The call's values are not what the method takes.
    pub(crate) fn bad_arguments(words: &str) -> Self {
        Self::Refusal("org.freedesktop.DBus.Error.InvalidArgs", words.into())
    }

    /// Sends it as the answer to `call`, when the caller waits for one.
    pub(crate) fn send(&self, voice: &Voice, call: &Message) -> io::Result<()> {
        if !call.wants_answer() {
            return Ok(());
        }
        let message = match self {
            Self::Values(values) => Message::answer(call).with(values),
            Self::Refusal(name, words) => Message::refusal(call, name, words),
        };
        voice.send(&message).map(|_| ())
    }
}

/// An object of ours on the bus, as far as every object is the same.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Object {
    /// Its interfaces as introspection describes them, in XML, without the common ones.
    pub interfaces: &'static str,
}

impl Object {
    /// The answer to what any object may be asked: to describe itself, for its properties (it
    /// has none), whether it is there. `None` when `call` is for the object itself.
    pub(crate) fn common(self, call: &Message) -> Option<Answer> {
        if call.kind != Kind::Call {
            return None;
        }
        Some(match (call.interface.as_str(), call.member.as_str()) {
            (INTROSPECTABLE, "Introspect") => Answer::Values(vec![Value::Text(self.description())]),
            (PEER, "Ping") => Answer::Values(vec![]),
            // Docks and the portal's own proxy ask for this as they start.
            (PROPERTIES, "GetAll") => Answer::Values(vec![Value::options([])]),
            (PROPERTIES, _) => Answer::Refusal(
                "org.freedesktop.DBus.Error.UnknownProperty",
                "No such property".into(),
            ),
            (INTROSPECTABLE | PEER, _) => Answer::no_such_method(),
            _ => return None,
        })
    }

    fn description(self) -> String {
        format!(
            r#"<!DOCTYPE node PUBLIC "-//freedesktop//DTD D-BUS Object Introspection 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd">
<node>
{}
 <interface name="{INTROSPECTABLE}"><method name="Introspect"><arg type="s" name="xml" direction="out"/></method></interface>
 <interface name="{PROPERTIES}"><method name="GetAll"><arg type="s" name="interface" direction="in"/><arg type="a{{sv}}" name="properties" direction="out"/></method></interface>
 <interface name="{PEER}"><method name="Ping"/></interface>
</node>"#,
            self.interfaces
        )
    }
}
