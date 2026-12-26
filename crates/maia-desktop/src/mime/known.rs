//! Types that Maia knows by itself, for a computer without the shared database: Windows and macOS
//! have none, and a small Linux may lack it.
//!
//! The names of the types are those registered with IANA, or the ones everybody uses.

/// A type, what it is called, the endings of its files, and what it is a kind of.
pub(super) type Known = (&'static str, &'static str, &'static str, &'static str);

const TEXT: &str = "text/plain";
const XML: &str = "application/xml";
const ZIP: &str = "application/zip";

#[rustfmt::skip]
pub(super) const TYPES: &[Known] = &[
    // Text
    (TEXT, "Text", "txt text log asc", ""),
    ("text/markdown", "Markdown document", "md markdown mkd mdown", TEXT),
    ("text/csv", "CSV document", "csv", TEXT),
    ("text/tab-separated-values", "TSV document", "tsv", TEXT),
    ("text/html", "HTML document", "html htm", TEXT),
    ("application/xhtml+xml", "XHTML page", "xhtml", XML),
    ("text/css", "CSS stylesheet", "css", TEXT),
    ("text/x-scss", "SCSS stylesheet", "scss sass", TEXT),
    ("text/x-tex", "TeX document", "tex sty cls ltx", TEXT),
    ("text/x-rst", "reStructuredText document", "rst", TEXT),
    ("text/x-patch", "Differences between files", "patch diff", TEXT),
    ("text/calendar", "Calendar", "ics ical", TEXT),
    ("text/vcard", "Contact card", "vcf vcard", TEXT),
    ("application/x-subrip", "SubRip subtitles", "srt", TEXT),
    ("text/vtt", "WebVTT subtitles", "vtt", TEXT),
    ("application/xml", "XML document", "xml xsd xsl xslt plist", TEXT),
    ("application/json", "JSON document", "json jsonc geojson webmanifest", TEXT),
    ("application/x-ndjson", "JSON lines", "jsonl ndjson", TEXT),
    ("application/yaml", "YAML document", "yaml yml", TEXT),
    ("application/toml", "TOML document", "toml", TEXT),
    ("text/x-ini", "Configuration", "ini cfg conf properties inf reg", TEXT),
    ("text/x-makefile", "Makefile", "mk mak", TEXT),
    ("text/x-cmake", "CMake source code", "cmake", TEXT),
    // Programs in source
    ("text/rust", "Rust source code", "rs", TEXT),
    ("text/x-csrc", "C source code", "c", TEXT),
    ("text/x-chdr", "C header", "h", TEXT),
    ("text/x-c++src", "C++ source code", "cpp cc cxx c++", TEXT),
    ("text/x-c++hdr", "C++ header", "hpp hh hxx h++", TEXT),
    ("text/x-csharp", "C# source code", "cs", TEXT),
    ("text/x-go", "Go source code", "go", TEXT),
    ("text/x-java", "Java source code", "java", TEXT),
    ("text/x-kotlin", "Kotlin source code", "kt kts", TEXT),
    ("text/x-swift", "Swift source code", "swift", TEXT),
    ("text/x-objcsrc", "Objective-C source code", "m mm", TEXT),
    ("text/x-python", "Python script", "py pyw pyi", TEXT),
    ("application/x-ruby", "Ruby script", "rb", TEXT),
    ("application/x-php", "PHP script", "php", TEXT),
    ("application/x-perl", "Perl script", "pl pm", TEXT),
    ("text/x-lua", "Lua script", "lua", TEXT),
    ("text/x-r", "R script", "r", TEXT),
    ("text/x-scala", "Scala source code", "scala", TEXT),
    ("text/x-haskell", "Haskell source code", "hs", TEXT),
    ("text/x-dart", "Dart source code", "dart", TEXT),
    ("text/x-zig", "Zig source code", "zig", TEXT),
    ("text/x-nix", "Nix expression", "nix", TEXT),
    ("application/sql", "SQL script", "sql", TEXT),
    ("text/javascript", "JavaScript program", "js mjs cjs jsx", TEXT),
    ("text/x-typescript", "TypeScript program", "ts mts cts tsx", TEXT),
    ("text/x-vue", "Vue component", "vue", TEXT),
    ("text/x-svelte", "Svelte component", "svelte", TEXT),
    ("application/x-shellscript", "Shell script", "sh bash zsh fish command", TEXT),
    ("application/x-powershell", "PowerShell script", "ps1 psm1 psd1", TEXT),
    ("application/x-bat", "Batch file", "bat cmd", TEXT),
    ("text/vbscript", "VBScript program", "vbs", TEXT),
    // Documents
    ("application/pdf", "PDF document", "pdf", ""),
    ("application/postscript", "PostScript document", "ps eps", ""),
    ("application/rtf", "Rich Text document", "rtf", TEXT),
    ("application/epub+zip", "Electronic book", "epub", ZIP),
    ("application/x-mobipocket-ebook", "Mobipocket book", "mobi azw azw3", ""),
    ("application/msword", "Word document", "doc dot", ""),
    ("application/vnd.openxmlformats-officedocument.wordprocessingml.document", "Word document", "docx docm dotx", ZIP),
    ("application/vnd.ms-excel", "Excel spreadsheet", "xls xlt", ""),
    ("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "Excel spreadsheet", "xlsx xlsm xltx", ZIP),
    ("application/vnd.ms-powerpoint", "PowerPoint presentation", "ppt pps", ""),
    ("application/vnd.openxmlformats-officedocument.presentationml.presentation", "PowerPoint presentation", "pptx pptm ppsx", ZIP),
    ("application/vnd.oasis.opendocument.text", "OpenDocument text", "odt ott", ZIP),
    ("application/vnd.oasis.opendocument.spreadsheet", "OpenDocument spreadsheet", "ods ots", ZIP),
    ("application/vnd.oasis.opendocument.presentation", "OpenDocument presentation", "odp otp", ZIP),
    ("application/vnd.oasis.opendocument.graphics", "OpenDocument drawing", "odg", ZIP),
    ("application/vnd.apple.pages", "Pages document", "pages", ""),
    ("application/vnd.apple.numbers", "Numbers spreadsheet", "numbers", ""),
    ("application/vnd.apple.keynote", "Keynote presentation", "key", ""),
    // Pictures
    ("image/png", "PNG image", "png apng", ""),
    ("image/jpeg", "JPEG image", "jpg jpeg jpe jfif", ""),
    ("image/gif", "GIF image", "gif", ""),
    ("image/webp", "WebP image", "webp", ""),
    ("image/avif", "AVIF image", "avif", ""),
    ("image/heif", "HEIF image", "heic heif", ""),
    ("image/jxl", "JPEG XL image", "jxl", ""),
    ("image/jp2", "JPEG 2000 image", "jp2 j2k jpf", ""),
    ("image/tiff", "TIFF image", "tif tiff", ""),
    ("image/bmp", "BMP image", "bmp dib", ""),
    ("image/vnd.microsoft.icon", "Icon", "ico cur", ""),
    ("image/icns", "Icon of macOS", "icns", ""),
    ("image/svg+xml", "SVG image", "svg", XML),
    ("image/x-portable-pixmap", "PPM image", "ppm pnm", ""),
    ("image/x-tga", "TGA image", "tga", ""),
    ("image/vnd.adobe.photoshop", "Photoshop image", "psd psb", ""),
    ("image/x-xcf", "GIMP image", "xcf", ""),
    ("image/x-dcraw", "Raw picture of a camera", "raw cr2 cr3 nef arw dng orf rw2 raf pef srw", ""),
    // Sound
    ("audio/mpeg", "MP3 audio", "mp3", ""),
    ("audio/flac", "FLAC audio", "flac", ""),
    ("audio/ogg", "Ogg audio", "ogg oga", ""),
    ("audio/opus", "Opus audio", "opus", "audio/ogg"),
    ("audio/mp4", "MPEG-4 audio", "m4a m4b", ""),
    ("audio/aac", "AAC audio", "aac", ""),
    ("audio/x-wav", "WAV audio", "wav", ""),
    ("audio/x-aiff", "AIFF audio", "aif aiff", ""),
    ("audio/x-ms-wma", "Windows Media audio", "wma", ""),
    ("audio/midi", "MIDI audio", "mid midi", ""),
    ("audio/x-mpegurl", "Playlist", "m3u m3u8", TEXT),
    // Films
    ("video/mp4", "MPEG-4 video", "mp4 m4v", ""),
    ("video/x-matroska", "Matroska video", "mkv", ""),
    ("video/webm", "WebM video", "webm", ""),
    ("video/quicktime", "QuickTime video", "mov qt", ""),
    ("video/x-msvideo", "AVI video", "avi", ""),
    ("video/x-ms-wmv", "Windows Media video", "wmv", ""),
    ("video/mpeg", "MPEG video", "mpg mpeg vob", ""),
    ("video/mp2t", "MPEG transport stream", "m2ts mts2", ""),
    ("video/ogg", "Ogg video", "ogv", ""),
    ("video/3gpp", "3GPP video", "3gp", ""),
    ("video/x-flv", "Flash video", "flv", ""),
    // Archives and images of disks
    (ZIP, "Zip archive", "zip", ""),
    ("application/x-7z-compressed", "7-Zip archive", "7z", ""),
    ("application/vnd.rar", "RAR archive", "rar", ""),
    ("application/x-tar", "Tar archive", "tar", ""),
    ("application/gzip", "Gzip archive", "gz", ""),
    ("application/x-compressed-tar", "Tar archive (gzip-compressed)", "tar.gz tgz", "application/gzip"),
    ("application/x-bzip2", "Bzip2 archive", "bz2", ""),
    ("application/x-bzip2-compressed-tar", "Tar archive (bzip2-compressed)", "tar.bz2 tbz tbz2", "application/x-bzip2"),
    ("application/x-xz", "XZ archive", "xz", ""),
    ("application/x-xz-compressed-tar", "Tar archive (XZ-compressed)", "tar.xz txz", "application/x-xz"),
    ("application/zstd", "Zstandard archive", "zst", ""),
    ("application/x-zstd-compressed-tar", "Tar archive (Zstandard-compressed)", "tar.zst tzst", "application/zstd"),
    ("application/x-lzma", "LZMA archive", "lzma", ""),
    ("application/x-lz4", "LZ4 archive", "lz4", ""),
    ("application/vnd.ms-cab-compressed", "Cabinet archive", "cab", ""),
    ("application/x-iso9660-image", "Disc image", "iso", ""),
    ("application/x-raw-disk-image", "Disk image", "img", ""),
    ("application/x-apple-diskimage", "Disk image of macOS", "dmg", ""),
    ("application/x-virtualbox-vhd", "Virtual disk", "vhd vhdx vdi vmdk qcow2", ""),
    // Programs
    ("application/vnd.microsoft.portable-executable", "Program for Windows", "exe com scr", ""),
    ("application/x-sharedlib", "Library", "dll so dylib sys", ""),
    ("application/x-msi", "Installer for Windows", "msi msix appx", ""),
    ("application/x-apple-package", "Installer for macOS", "pkg", ""),
    ("application/vnd.debian.binary-package", "Debian package", "deb", ""),
    ("application/x-rpm", "RPM package", "rpm", ""),
    ("application/vnd.appimage", "AppImage application bundle", "appimage", ""),
    ("application/vnd.android.package-archive", "Android package", "apk", ZIP),
    ("application/java-archive", "Java archive", "jar", ZIP),
    ("application/wasm", "WebAssembly module", "wasm", ""),
    ("application/x-ms-shortcut", "Shortcut", "lnk", ""),
    ("application/x-mswinurl", "Link to a page", "url webloc", TEXT),
    ("application/x-desktop", "Desktop entry", "desktop", TEXT),
    // The rest
    ("font/ttf", "TrueType font", "ttf", ""),
    ("font/otf", "OpenType font", "otf", ""),
    ("font/collection", "Collection of fonts", "ttc otc", ""),
    ("font/woff2", "WOFF2 font", "woff2", ""),
    ("font/woff", "WOFF font", "woff", ""),
    ("application/vnd.sqlite3", "SQLite database", "sqlite sqlite3 db db3", ""),
    ("application/x-bittorrent", "BitTorrent seed file", "torrent", ""),
    ("message/rfc822", "Mail", "eml", TEXT),
    ("application/pgp-keys", "PGP key", "gpg pgp", ""),
    ("application/x-x509-ca-cert", "Certificate", "crt cer pem der", ""),
    ("model/stl", "STL model", "stl", ""),
    ("model/obj", "OBJ model", "obj", TEXT),
    ("model/gltf-binary", "glTF model", "glb gltf", ""),
    ("application/x-blender", "Blender scene", "blend", ""),
    ("application/x-trash", "Backup", "bak old orig", ""),
    ("application/x-partial-download", "Partly downloaded file", "part crdownload download", ""),
];

/// Files that are known by their whole name, in lower case.
pub(super) const NAMES: &[(&str, &str)] = &[
    ("makefile", "text/x-makefile"),
    ("gnumakefile", "text/x-makefile"),
    ("cmakelists.txt", "text/x-cmake"),
    ("dockerfile", TEXT),
    ("license", TEXT),
    ("readme", TEXT),
];

/// How files of a type begin, for those without a name that says it.
pub(super) const STARTS: &[(&str, &[u8])] = &[
    ("image/png", b"\x89PNG\r\n\x1a\n"),
    ("image/jpeg", b"\xff\xd8\xff"),
    ("image/gif", b"GIF8"),
    ("application/pdf", b"%PDF-"),
    (ZIP, b"PK\x03\x04"),
    ("application/gzip", b"\x1f\x8b\x08"),
    ("application/x-xz", b"\xfd7zXZ\0"),
    ("application/zstd", b"\x28\xb5\x2f\xfd"),
    ("application/x-7z-compressed", b"7z\xbc\xaf\x27\x1c"),
    ("application/vnd.sqlite3", b"SQLite format 3\0"),
    ("audio/flac", b"fLaC"),
    ("audio/ogg", b"OggS"),
    ("application/x-shellscript", b"#!"),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn no_ending_and_no_type_is_there_twice() {
        let (mut types, mut endings) = (HashSet::new(), HashSet::new());
        for (mime, words, own, _) in TYPES {
            assert!(types.insert(mime) && !words.is_empty(), "{mime}");
            assert!(own.split(' ').all(|ending| endings.insert(ending)), "{own}");
        }
        let of = NAMES.iter().map(|(_, mime)| mime);
        let of = of.chain(STARTS.iter().map(|(mime, _)| mime));
        let parents = TYPES.iter().map(|(.., parent)| parent);
        for mime in of.chain(parents.filter(|parent| !parent.is_empty())) {
            assert!(types.contains(mime), "{mime}");
        }
    }
}
