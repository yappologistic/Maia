#!/bin/sh
# The small build that a release ships: dist/maia, or dist/maia.exe on Windows.
#
# The standard library is built again for size and without unwinding, identical functions are folded,
# and the linker drops what nothing uses. That needs a nightly compiler, which is pinned so that a
# release can be built again. Folders of whoever builds are written as /build, so the program names
# nobody's home.
#
#   MAIA_TARGET      x86_64-unknown-linux-gnu, aarch64-apple-darwin, x86_64-pc-windows-msvc … (the
#                    usual: what the compiler runs on). On Windows this runs in Git Bash.
#   MAIA_TOOLCHAIN   another nightly than the pinned one
#   CARGO_TARGET_DIR where it is built (the usual: target)
set -eu
cd "$(dirname "$0")/.."
target=${MAIA_TARGET:-$(rustc -vV | sed -n 's/^host: //p')}
toolchain=${MAIA_TOOLCHAIN:-nightly-2026-12-15}
built=${CARGO_TARGET_DIR:-target}
name=maia

# `RUSTFLAGS` takes the place of what .cargo/config.toml says.
RUSTFLAGS="-Zunstable-options -Cpanic=immediate-abort -Zlocation-detail=none \
--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/build/maia"

# Shares repeated code between functions. Windows wants to know where each one begins and ends, which
# the two together get wrong.
outline="-Cforce-unwind-tables=no -Cllvm-args=-enable-machine-outliner=always"

case "$target" in
  *-linux-*)
    RUSTFLAGS="$RUSTFLAGS $outline -Clink-arg=-fuse-ld=lld -Clink-arg=-Wl,--icf=all \
-Clink-arg=-Wl,--gc-sections -Clink-arg=-Wl,-O2 -Clink-arg=-Wl,-z,relro,-z,now"
    ;;
  *-windows-msvc)
    name=maia.exe
    # Icon, version and manifest go in as a resource, and the C runtime with them, so that nothing
    # has to be installed beside the program.
    tools/windows-resource.sh "$built/resource"
    RUSTFLAGS="$RUSTFLAGS -Ctarget-feature=+crt-static \
-Clink-arg=$(cygpath -m "$built/resource/maia.res") -Clink-arg=/MANIFEST:NO \
--remap-path-prefix=$(cygpath -w "$HOME")=/build --remap-path-prefix=$(cygpath -w "$PWD")=/build/maia"
    ;;
  *-apple-darwin)
    RUSTFLAGS="$RUSTFLAGS $outline"
    export MACOSX_DEPLOYMENT_TARGET=13.0
    ;;
esac
export RUSTFLAGS

cargo "+$toolchain" build --locked --release -p maia --target "$target" \
  -Z build-std=std,panic_abort -Z build-std-features=optimize_for_size

mkdir -p dist
# In one step, so that a copy that runs keeps running.
cp "$built/$target/release/$name" "dist/$name.new"
mv -f "dist/$name.new" "dist/$name"
echo "dist/$name: $(wc -c < "dist/$name") bytes"
