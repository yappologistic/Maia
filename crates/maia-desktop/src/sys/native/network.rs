use maia_base::tool::Tools;

use crate::network::{Ask, Failure, Login, Opened, Place};
use crate::place::{Folders, Kernel};

/// The shares, phones and cameras that Maia opens itself: none. The system does, and then they are
/// among the drives.
#[derive(Clone, Debug)]
pub struct Network;

impl Network {
    /// One that lists nothing.
    pub fn new(_: Tools, _: &Folders, _: &Kernel) -> Self {
        Self
    }

    /// Nothing.
    pub fn list(&self) -> Vec<Place> {
        Vec::new()
    }

    /// Never asked for: no address is one here, see [`is_address`](crate::network::is_address).
    pub fn open(&self, _: &str, _: &Login, _: Ask<'_>) -> Result<Opened, Failure> {
        Err("Maia opens no shares here".into())
    }

    /// Never asked for either.
    pub fn close(&self, _: &Place) -> Result<(), String> {
        Err("Maia opens no shares here".into())
    }
}
