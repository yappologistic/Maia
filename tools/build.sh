#!/bin/sh
# The small build that a release ships: dist/maia.
#
# The standard library is built again for size and without unwinding, identical functions are folded,
# and the linker drops what nothing uses. That needs a nightly compiler, which is pinned so that a
# release can be built again. Folders of whoever builds are written as /build, so the program names
# nobody's home.
#
#   MAIA_TARGET      x86_64-unknown-linux-gnu (the usual) or aarch64-unknown-linux-gnu
#   MAIA_TOOLCHAIN   another nightly than the pinned one
#   CARGO_TARGET_DIR where it is built (the usual: target)
set -eu
cd "$(dirname "$0")/.."
target=${MAIA_TARGET:-$(rustc -vV | sed -n 's/^host: //p')}
toolchain=${MAIA_TOOLCHAIN:-nightly-2026-12-15}
built=${CARGO_TARGET_DIR:-target}

# `RUSTFLAGS` takes the place of what .cargo/config.toml says.
RUSTFLAGS="-Zunstable-options -Cpanic=immediate-abort -Zlocation-detail=none \
-Cforce-unwind-tables=no -Clink-arg=-fuse-ld=lld -Clink-arg=-Wl,--icf=all \
-Cllvm-args=-enable-machine-outliner=always -Clink-arg=-Wl,--gc-sections \
-Clink-arg=-Wl,-O2 -Clink-arg=-Wl,-z,relro,-z,now \
--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/build/maia"
export RUSTFLAGS

cargo "+$toolchain" build --locked --release -p maia --target "$target" \
  -Z build-std=std,panic_abort -Z build-std-features=optimize_for_size

mkdir -p dist
# In one step, so that a copy that runs keeps running.
cp "$built/$target/release/maia" dist/maia.new
mv -f dist/maia.new dist/maia
echo "dist/maia: $(stat -c %s dist/maia) bytes"
