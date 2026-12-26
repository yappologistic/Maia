//! What tools downloaded and fetch again when they need it. A folder is here only when its tool
//! says that it may be deleted.

use crate::free_up::Above;

/// Each with the folder it is below and what it is called.
pub(crate) const OF_TOOLS: &[(Above, &str, &str)] = &[
    (Above::Cache, "pip", "pip downloads"),
    (Above::Cache, "yarn", "Yarn downloads"),
    (Above::Cache, "go-build", "Go build cache"),
    (Above::Cache, "paru/clone", "paru builds"),
    (Above::Cache, "yay", "yay builds"),
    (Above::Home, ".npm/_cacache", "npm downloads"),
    (Above::Home, ".cargo/registry/cache", "Cargo downloads"),
    (Above::Home, ".gradle/caches", "Gradle downloads"),
];

/// The folder for small pictures of files that all programs share, below the cache folder.
pub(crate) const THUMBNAILS: Option<&str> = Some("thumbnails");
