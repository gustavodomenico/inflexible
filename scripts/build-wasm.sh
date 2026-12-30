#!/bin/sh
# Builds the inflexible front end as WebAssembly for the playground.
#
# Output: playground/src/wasm/inflexible_wasm{.js,_bg.wasm,.d.ts} (git-ignored).
# One-time setup: see "Building the WebAssembly module" in docs/README.md.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

TARGET=wasm32-unknown-unknown
PROFILE=wasm
OUT_DIR=playground/src/wasm

if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
    . "$HOME/.cargo/env"
fi

# The CLI must match the `wasm-bindgen` crate exactly, so read the version from Cargo.lock.
BINDGEN_VERSION=$(awk '
    $0 == "name = \"wasm-bindgen\"" { found = 1; next }
    found && /^version = / { gsub(/"/, "", $3); print $3; exit }
' Cargo.lock)

if ! command -v wasm-bindgen >/dev/null 2>&1; then
    echo "error: wasm-bindgen is not installed." >&2
    echo "Install it with:" >&2
    echo "    cargo install wasm-bindgen-cli --version $BINDGEN_VERSION --locked" >&2
    exit 1
fi

INSTALLED_VERSION=$(wasm-bindgen --version | awk '{ print $2 }')
if [ "$INSTALLED_VERSION" != "$BINDGEN_VERSION" ]; then
    echo "error: wasm-bindgen $INSTALLED_VERSION is installed, but Cargo.lock uses $BINDGEN_VERSION." >&2
    echo "Install the matching version with:" >&2
    echo "    cargo install wasm-bindgen-cli --version $BINDGEN_VERSION --locked --force" >&2
    exit 1
fi

if ! rustup target list --installed | grep -qx "$TARGET"; then
    rustup target add "$TARGET"
fi

cargo build -p inflexible-wasm --target "$TARGET" --profile "$PROFILE"

wasm-bindgen --target web --out-dir "$OUT_DIR" --out-name inflexible_wasm \
    "target/$TARGET/$PROFILE/inflexible_wasm.wasm"

echo "Wrote $OUT_DIR/inflexible_wasm.js, inflexible_wasm_bg.wasm and inflexible_wasm.d.ts"
