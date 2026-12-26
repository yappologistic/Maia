use maia_base::tool::Tools;

/// The system asks the person itself as soon as something listens, so there is no command to give.
pub(crate) fn in_the_way(_: &Tools, _: u16) -> Option<String> {
    None
}
