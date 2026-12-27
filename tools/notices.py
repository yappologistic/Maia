#!/usr/bin/env python3
"""Writes assets/THIRD-PARTY-NOTICES.txt: the licences of everything that is built into Maia, as
its authors ship them, so that a copy of the program carries the notices they ask for. A text that
several crates share is printed once, with all of their names.

Run it after a dependency changes:  tools/notices.py
With --check it writes nothing and fails when the file is not up to date.
"""
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets" / "THIRD-PARTY-NOTICES.txt"
# Releases are for these. One text serves all: it names what is built into any of them.
TARGETS = (
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
)
PROGRAM = "maia"
# How the files that hold a licence are named.
NAMES = ("license", "licence", "copying", "notice", "unlicense", "copyright", "third_party_notices")
# What is built in besides the crates: what it is, and its licence.
ASSETS = (
    ("Google Sans Flex, the font of the interface", "fonts/GoogleSansFlex-OFL.txt"),
    ("JetBrains Mono, the font of code and the terminal", "fonts/JetBrainsMono-OFL.txt"),
    ("Lucide, the icons of the interface", "LUCIDE-LICENSE.txt"),
)


# For crates that offer it alone and ship no text.
MIT = """MIT License

Copyright (c) {authors}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


def cargo(*args):
    ran = subprocess.run(["cargo", *args, "--offline"], cwd=ROOT, check=True, capture_output=True, text=True)
    return ran.stdout


def crates():
    """Every crate that is linked into the program, but for Maia's own."""
    packages = json.loads(cargo("metadata", "--format-version", "1"))["packages"]
    # The graph of `metadata` has crates that nothing turns on; `tree` has what is built.
    built = set()
    for target in TARGETS:
        tree = cargo("tree", "-p", PROGRAM, "-e", "normal", "--target", target, "--prefix", "none", "--format", "{p}")
        built |= {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    chosen = [p for p in packages if p["source"] and (p["name"], "v" + p["version"]) in built]
    return sorted(chosen, key=lambda p: (p["name"], p["version"]))


def authors(package):
    """Names only: the addresses in a manifest are not for this file."""
    names = [re.sub(r"\s*<[^>]*>", "", name) for name in package.get("authors") or []]
    return ", ".join(names) or f"the authors of {package['name']}"


def licences(package):
    """The texts that a crate ships. One from a repository of many crates may have them at its top."""
    folder = Path(package["manifest_path"]).parent
    found = []
    while not found:
        found = [p for p in sorted(folder.iterdir()) if p.is_file() and p.name.lower().startswith(NAMES)]
        if not package["source"].startswith("git+") or (folder / ".git").exists() or folder == folder.parent:
            break
        folder = folder.parent
    # 0BSD asks for no notice, and a crate that offers it has another licence beside it.
    found = [p for p in found if "0bsd" not in p.name.lower()] or found
    return [p.read_text(encoding="utf-8", errors="replace").strip() for p in found]


def notices():
    texts, listing, without = {}, [], []
    for package in crates():
        label = f"{package['name']} {package['version']}"
        source = package.get("repository") or f"https://crates.io/crates/{package['name']}"
        listing.append(f"  {label:<40} {package.get('license') or 'see its licence'}\n    {source}")
        bodies = licences(package)
        if not bodies and package.get("license") == "MIT":
            bodies = [MIT.format(authors=authors(package))]
        if not bodies:
            without.append(package)
        for body in bodies:
            texts.setdefault(hashlib.sha256(body.encode()).digest(), (body, []))[1].append(label)
    # A crate that ships no text is taken under the Apache-2.0 it offers, whose text needs no line of its own.
    apache = next((users for body, users in texts.values() if "TERMS AND CONDITIONS FOR USE" in body), None)
    for package in without:
        if apache is None or "Apache-2.0" not in (package.get("license") or ""):
            sys.exit(f"{package['name']} ships no licence and does not offer Apache-2.0: add its notice by hand")
        apache.append(f"{package['name']} {package['version']} (by {authors(package)}; it ships no licence text)")

    line = "\n" + "=" * 78 + "\n"
    parts = [
        "Maia is free software under the GNU General Public License, version 3 or later (LICENSE).\n"
        "It is built with the crates below. Each keeps its own licence; their texts follow, and then those\n"
        "of the fonts and icons.\n\n" + "\n".join(listing) + "\n"
    ]
    parts += [f"{line}Used by: {', '.join(users)}\n\n{body}\n" for body, users in texts.values()]
    for what, name in ASSETS:
        parts.append(f"{line}Built in: {what}\n\n{(ROOT / 'assets' / name).read_text(encoding='utf-8').rstrip()}\n")
    return "".join(parts), len(listing), len(texts)


def main():
    # What only the other systems build is not here after a build.
    subprocess.run(["cargo", "fetch", "--locked"], cwd=ROOT, check=True)
    text, count, different = notices()
    if "--check" in sys.argv[1:]:
        if OUT.read_text(encoding="utf-8") != text:
            sys.exit(f"{OUT.relative_to(ROOT)} is not up to date: run tools/notices.py")
        return
    OUT.write_text(text, encoding="utf-8")
    print(f"{OUT.relative_to(ROOT)}: {count} crates, {different} different texts")


if __name__ == "__main__":
    main()
