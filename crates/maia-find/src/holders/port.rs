use std::net::IpAddr;

/// A port that something listens on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// TCP, not UDP.
    pub tcp: bool,
    /// The address it listens at; the unspecified one is every address.
    pub address: IpAddr,
    /// Its number.
    pub number: u16,
    /// Whose program listens, where the system tells it without the program.
    pub owner: Option<String>,
}

impl Port {
    /// "TCP · 127.0.0.1", "UDP · any address".
    pub fn text(&self) -> String {
        let kind = if self.tcp { "TCP" } else { "UDP" };
        if self.address.is_unspecified() {
            format!("{kind} · any address")
        } else {
            format!("{kind} · {}", self.address)
        }
    }
}
