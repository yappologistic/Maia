//! What tools downloaded and fetch again when they need it. A folder is here only when its tool
//! says that it may be deleted.

use crate::free_up::Above;

/// Each with the folder it is below and what it is called.
pub(crate) const OF_TOOLS: &[(Above, &str, &str)] = &[
    (Above::Cache, "pip", "pip downloads"),
    (Above::Cache, "Yarn", "Yarn downloads"),
    (Above::Cache, "go-build", "Go build cache"),
    (Above::Cache, "Homebrew", "Homebrew downloads"),
    (Above::Home, ".npm/_cacache", "npm downloads"),
    (Above::Home, ".cargo/registry/cache", "Cargo downloads"),
    (Above::Home, ".gradle/caches", "Gradle downloads"),
];

/// The system keeps small pictures of files where only it goes.
pub(crate) const THUMBNAILS: Option<&str> = None;
