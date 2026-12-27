//! glibc's allocator, set for how Maia uses memory: workers decode pictures and read folders,
//! the frame keeps what they hand over and frees the rest.
//!
//! Left alone, glibc raises the size it serves from `mmap` once a large block is freed, up to
//! 32 MB. A decoded photo then comes from a worker's arena and stays in it: a few such arenas
//! held hundreds of megabytes nothing used. Here blocks of 256 KB and more always come from
//! `mmap`, and go straight back when freed. The arenas are left as many as glibc makes: with
//! fewer, the frame waited on busy workers.

/// Sets the allocator up. Call it once, before any thread starts.
pub fn tune() {
    #[cfg(target_env = "gnu")]
    // SAFETY: `mallopt` only changes the allocator's own settings and takes any value.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 * 1024);
    }
}
