//! What macOS and Windows share.

pub(crate) mod snapshots;

use crate::holders::Row;

/// The ports of `rows` by number, each once: the workers of a server share its socket, and the
/// first of them started the others.
pub(super) fn each_port_once(mut rows: Vec<Row>) -> Vec<Row> {
    rows.sort_by_cached_key(|row| {
        let port = row.port.as_ref();
        let port = port.map(|port| (port.number, !port.tcp, port.address.is_ipv6(), port.address));
        (port, row.process.as_ref().map(|process| process.start))
    });
    rows.dedup_by(|next, kept| next.port == kept.port);
    rows
}
