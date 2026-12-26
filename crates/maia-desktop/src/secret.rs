//! Passwords on their way from the person to the program that asks for them.

use std::fmt;

/// A password or a passphrase. It is overwritten in memory when it goes, and is never shown,
/// stored or given to a program as an argument.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(Vec<u8>);

impl Secret {
    /// Takes `text` over, exactly as it was typed.
    pub fn new(text: String) -> Self {
        Self(text.into_bytes())
    }

    /// Whether nothing was typed.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The bytes, for the input of a program.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Secret")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_kept_as_typed_and_never_printed() {
        let secret = Secret::new(" pa ss\n".into());
        assert_eq!(secret.bytes(), b" pa ss\n");
        assert_eq!(format!("{secret:?}"), "Secret");
        assert!(!secret.is_empty() && Secret::default().is_empty());
    }
}
