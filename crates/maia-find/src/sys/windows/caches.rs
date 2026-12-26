//! What tools downloaded and fetch again when they need it. A folder is here only when its tool
//! says that it may be deleted.

use crate::free_up::Above;

/// Each with the folder it is below and what it is called.
pub(crate) const OF_TOOLS: &[(Above, &str, &str)] = &[
    (Above::Cache, r"pip\Cache", "pip downloads"),
    (Above::Cache, r"Yarn\Cache", "Yarn downloads"),
    (Above::Cache, r"go-build", "Go build cache"),
    (Above::Cache, r"npm-cache\_cacache", "npm downloads"),
    (Above::Home, r".cargo\registry\cache", "Cargo downloads"),
    (Above::Home, r".gradle\caches", "Gradle downloads"),
];

/// The system keeps small pictures of files in files of its own.
pub(crate) const THUMBNAILS: Option<&str> = None;
