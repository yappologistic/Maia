//! The language a file is written in, as the highlighter calls it, and how it marks comments.

mod names;

use names::{ENDINGS, EXTENSIONS, FILES, PROGRAMS};

/// The language of a file, by its name, or by its first line when the name does not tell. `None`
/// for plain text and for what nobody knows.
///
/// The names are those of the highlighter's languages.
pub fn language_for(name: &str, first_line: &str) -> Option<&'static str> {
    by_name(name).or_else(|| by_first_line(first_line))
}

fn by_name(name: &str) -> Option<&'static str> {
    let mut name = name.to_ascii_lowercase();
    loop {
        if let Some(language) = known(FILES, &name) {
            return Some(language);
        }
        if name.starts_with("dockerfile.") || name.starts_with("containerfile.") {
            return Some("docker");
        }
        if crate::environment::is_environment_file(&name) {
            return Some("dotenv");
        }
        if let Some(language) = by_extension(&name) {
            return Some(language);
        }
        let ending = ENDINGS.iter().find(|ending| name.ends_with(**ending))?;
        name.truncate(name.len() - ending.len());
    }
}

/// The language that goes with the extension of a name in small letters.
pub(crate) fn by_extension(name: &str) -> Option<&'static str> {
    let (_, extension) = name.rsplit_once('.')?;
    known(EXTENSIONS, extension)
}

fn known(table: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    let at = table
        .binary_search_by(|(known, _)| (*known).cmp(name))
        .ok()?;
    table.get(at).map(|(_, language)| *language)
}

fn by_first_line(line: &str) -> Option<&'static str> {
    let line = line.trim_start_matches('\u{feff}').trim();
    if let Some(command) = line.strip_prefix("#!") {
        return by_command(command);
    }
    let starts = |with: &str| {
        let start = line.get(..with.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(with))
    };
    match () {
        () if starts("<?php") => Some("php"),
        () if starts("<?xml") => Some("xml"),
        () if starts("<!doctype html") || starts("<html") => Some("html"),
        () if starts("diff --git ") => Some("diff"),
        () => None,
    }
}

/// `/usr/bin/env -S VAR=1 python3.12 -u` is Python.
fn by_command(command: &str) -> Option<&'static str> {
    let mut words = command.split_whitespace();
    let program = |word: &str| word.rsplit('/').next().unwrap_or(word).to_ascii_lowercase();
    let mut name = program(words.next()?);
    if name == "env" {
        name = program(words.find(|word| !word.starts_with('-') && !word.contains('='))?);
    }
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
    known(PROGRAMS, &name).or_else(|| known(PROGRAMS, bare))
}

/// How a language marks what is only for people.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Comments {
    /// What makes a comment of the rest of a line.
    pub line: &'static [&'static str],
    /// What a comment of any length begins and ends with.
    pub block: Option<(&'static str, &'static str)>,
}

/// How a language, named as by [`language_for`], marks its comments.
pub fn comments(language: &str) -> Comments {
    let (line, block): (&'static [&'static str], _) = match language {
        "asm" => (&["#", ";", "//"], Some(("/*", "*/"))),
        "ada" | "vhdl" | "lua" | "haskell" | "elm" | "sql" => {
            let block = match language {
                "lua" => Some(("--[[", "]]")),
                "haskell" | "elm" => Some(("{-", "-}")),
                "sql" => Some(("/*", "*/")),
                _ => None,
            };
            (&["--"], block)
        }
        "applescript" => (&["--", "#"], Some(("(*", "*)"))),
        "bat" => (&["rem ", "REM ", "::"], None),
        "c" | "cpp" | "csharp" | "cuda" | "cue" | "d" | "dart" | "glsl" | "go" | "groovy"
        | "haxe" | "hlsl" | "java" | "javascript" | "json" | "json5" | "jsonnet" | "jsx"
        | "kdl" | "kotlin" | "less" | "objective-c" | "odin" | "openscad" | "proto" | "qml"
        | "rust" | "sass" | "scala" | "scss" | "solidity" | "stylus" | "swift" | "tsx"
        | "typescript" | "typst" | "verilog" | "wgsl" => (&["//"], Some(("/*", "*/"))),
        "css" => (&[], Some(("/*", "*/"))),
        "clojure" | "common-lisp" => (&[";"], None),
        "coffee" => (&["#"], Some(("###", "###"))),
        "erlang" | "latex" | "matlab" => (&["%"], None),
        "fsharp" => (&["//"], Some(("(*", "*)"))),
        "html" | "markdown" | "mdx" | "svelte" | "vue" | "xml" | "astro" => {
            (&[], Some(("<!--", "-->")))
        }
        "ini" => (&["#", ";"], None),
        "julia" => (&["#"], Some(("#=", "=#"))),
        "nix" => (&["#"], Some(("/*", "*/"))),
        "nim" => (&["#"], Some(("#[", "]#"))),
        "ocaml" => (&[], Some(("(*", "*)"))),
        "pascal" => (&["//"], Some(("{", "}"))),
        "php" => (&["//", "#"], Some(("/*", "*/"))),
        "powershell" => (&["#"], Some(("<#", "#>"))),
        "terraform" => (&["#", "//"], Some(("/*", "*/"))),
        "viml" => (&["\""], None),
        "wasm" => (&[";;"], Some(("(;", ";)"))),
        "zig" | "prisma" | "gleam" => (&["//"], None),
        "awk" | "cmake" | "docker" | "dotenv" | "elixir" | "fish" | "gdscript" | "gnuplot"
        | "graphql" | "just" | "make" | "nginx" | "nushell" | "perl" | "python" | "r" | "raku"
        | "ruby" | "shellscript" | "tcl" | "toml" | "yaml" => (&["#"], None),
        _ => (&[], None),
    };
    Comments { line, block }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_can_be_searched() {
        for table in [EXTENSIONS, FILES, PROGRAMS] {
            assert!(table.is_sorted_by(|a, b| a.0 < b.0));
            assert!(
                table
                    .iter()
                    .all(|(name, _)| *name == name.to_ascii_lowercase())
            );
        }
    }

    #[test]
    fn names_tell_the_language() {
        let cases = [
            ("main.rs", "rust"),
            ("SRC.PY", "python"),
            ("sketch.ino", "cpp"),
            ("View.mm", "objective-c"),
            ("Makefile", "make"),
            ("CMakeLists.txt", "cmake"),
            ("Dockerfile.dev", "docker"),
            ("web.dockerfile", "docker"),
            ("Containerfile", "docker"),
            ("PKGBUILD", "shellscript"),
            (".bashrc", "shellscript"),
            (".vimrc", "viml"),
            ("Cargo.lock", "toml"),
            ("Gemfile", "ruby"),
            ("app.desktop", "ini"),
            ("tests.t", "perl"),
            ("main.tfvars", "terraform"),
            ("config.yml.example", "yaml"),
            ("setup.py~", "python"),
            ("config.h.in", "c"),
            (".env.local", "dotenv"),
            ("prod.env", "dotenv"),
        ];
        for (name, language) in cases {
            assert_eq!(language_for(name, ""), Some(language), "{name}");
        }
        for name in [
            "notes.txt",
            "photo.png",
            "README",
            "rs",
            "",
            ".",
            "a.bak.old",
            "~",
        ] {
            assert_eq!(language_for(name, "plain words"), None, "{name}");
        }
    }

    /// Whatever had colours keeps them.
    #[test]
    fn every_known_extension_has_a_language() {
        let extensions = "rs c h cc cpp cxx hpp hh hxx ino m mm js jsx mjs cjs ts tsx mts cts \
            py pyw pyi sh bash zsh fish ksh go java kt kts scala cs swift dart groovy gradle lua \
            rb rake gemspec php sql zig json jsonc json5 geojson webmanifest toml ini conf cfg \
            desktop service properties editorconfig yaml yml css scss sass less html htm xhtml \
            xml svg plist xsd xsl xslt ui glade csproj props vue svelte astro md markdown mdx mk \
            nix hs lhs elm purs ex exs heex r rmd jl pl pm t vim cmake proto graphql gql tf \
            tfvars hcl ps1 psm1 psd1 ml mli";
        for extension in extensions.split_whitespace() {
            assert!(
                language_for(&format!("a.{extension}"), "").is_some(),
                "{extension}"
            );
        }
    }

    #[test]
    fn the_first_line_tells_when_the_name_does_not() {
        let cases = [
            ("#!/bin/sh", "shellscript"),
            ("#! /usr/bin/env -S python3.12 -u", "python"),
            ("#!/usr/bin/env -S FOO=1 node", "javascript"),
            ("#!/usr/bin/perl -w", "perl"),
            ("#!/usr/bin/lua5.4", "lua"),
            ("\u{feff}<?xml version=\"1.0\"?>", "xml"),
            ("<!DOCTYPE html>", "html"),
        ];
        for (line, language) in cases {
            assert_eq!(language_for("tool", line), Some(language), "{line}");
        }
        assert_eq!(
            language_for("a.rb", "#!/bin/sh"),
            Some("ruby"),
            "the name comes first"
        );
        for line in [
            "#!",
            "#!/usr/bin/env",
            "#!/usr/bin/env -S",
            "#!/opt/thing",
            "é",
            "# a",
        ] {
            assert_eq!(language_for("tool", line), None, "{line}");
        }
    }

    #[test]
    fn comments_are_marked_the_way_of_the_language() {
        assert_eq!(comments("rust").line, ["//"]);
        assert_eq!(comments("lua").block, Some(("--[[", "]]")));
        assert_eq!(comments("none such"), Comments::default());
    }
}
