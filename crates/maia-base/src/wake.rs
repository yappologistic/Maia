use std::fmt;
use std::sync::Arc;

/// Tells whoever is showing the result of background work that there is something new.
///
/// Cloning is cheap and calling it is free of locks held by the caller. It may be called from
/// any thread, any number of times: several calls before the listener looks count as one.
#[derive(Clone)]
pub struct Wake(Arc<dyn Fn() + Send + Sync>);

impl Wake {
    /// A wake that calls `f`.
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }

    /// A wake nobody listens to, for work whose result is waited for.
    pub fn none() -> Self {
        Self::new(|| {})
    }

    /// Something is new.
    pub fn wake(&self) {
        (self.0)();
    }
}

impl fmt::Debug for Wake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Wake")
    }
}
