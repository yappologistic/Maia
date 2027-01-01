# Working on Maia

## Setup

You need the Rust that `rust-toolchain.toml` names (rustup fetches it) and a C linker. Maia needs
no libraries with headers. Tests of some engines use the programs that Maia runs itself; each says which one is
missing: `git`, `bsdtar`, `7z`, `ffmpeg`, poppler, `sqlite3`, ImageMagick, `exiv2`, LibreOffice.

```sh
cargo run --release        # the program
cargo test -p maia-fs      # one crate
cargo xtask check          # everything a change has to pass
```

A first build compiles Rune and takes some minutes. The engines do not need it: `cargo test -p maia-ops` is
quick from the start.

## Checks

| Command | What it looks at |
| --- | --- |
| `cargo fmt --all --check` | formatting |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | lints, with the strict ones on |
| `cargo clippy --workspace -- -D warnings` | the same for the program as it is released |
| `cargo test --workspace` | behaviour |
| `cargo xtask tidy` | what the others cannot see: private text, hidden characters, programs that are run past `maia_base::tool`, colours outside the themes, the names of systems outside `sys`, files that are too long, the order of the crates, workflows |

Tests work in folders of their own, on invented files. They never read the real home folder, open a
window, or use the network. A test of the window builds the whole app without a screen, presses real keys
and buttons, and looks at what is drawn and at what is on the disk; `crates/maia/src/tests.rs` has the
stage for that.

## Pictures

The feature `pictures` adds options that draw a window without a screen. It is never part of a release.

```sh
cargo run --features pictures -- --list-scenes
cargo run --features pictures -- --scene home --snap home.png --size 1180x760 --scale 2
```

A scene is a state of the window, in `crates/maia/src/scenes.rs`. A change that can be seen comes with
its scenes, and somebody looks at them: dark and light, narrow and wide, with long names. Pictures show
invented files only. Set `HOME` to a folder made for it.

The parts that windows are made of are on one page, in every style and state. It is built much faster
than Maia:

```sh
cargo run -p maia-ui --example parts --features tooling -- --scene mac-light --snap parts.png --size 1180x860 --scale 2
```

Its other scenes are in `crates/maia-ui/examples/parts.rs`.

`MAIA_MANNER` draws any scene in the style of Windows, on every system: `light` or `dark`, then `strong` for
the high contrast of the desktop, `flat` for no transparency, `behind` for a window behind another one, `70%`
for the size of everything or six digits for its accent, as in `MAIA_MANNER="dark 150% ffb900"`. With `mac`
in it, as in `MAIA_MANNER="mac dark"`, it is the style of macOS. Maia's own letters and icons stand in for
those of Windows and macOS, so only a picture from a real one shows how wide the words are there.

## Measuring

Measure before and after, on the same files, and say how. `cargo bench -p maia-fs -- FOLDER` times the parts
of a list. For the window, `--snap` prints how long frames took.

## Dependencies

Every dependency is named once, in the `Cargo.toml` at the top, with only the features that are used. Rune is
pinned to one commit; its crates move together. A new dependency has to do something that would be worse if it
were written here, and it has to be read before it is added.
