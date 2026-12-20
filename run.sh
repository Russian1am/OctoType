#!/usr/bin/env bash

set -Eeuo pipefail

ROOT_DIR="$(
    cd -- "$(dirname -- "${BASH_SOURCE[0]}")" &&
    pwd -P
)"

cd "$ROOT_DIR"

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT_DIR/target}"

if [[ "$TARGET_DIR" != /* ]]; then
    TARGET_DIR="$ROOT_DIR/$TARGET_DIR"
fi

export CARGO_TARGET_DIR="$TARGET_DIR"

APP_NAME="octotype"
APP_BIN="$TARGET_DIR/release/$APP_NAME"

FORCE_BUILD=0

if [[ "${1:-}" == "--build" ]]; then
    FORCE_BUILD=1
    shift
fi

if [[ "$FORCE_BUILD" -eq 1 || ! -x "$APP_BIN" ]]; then
    printf '%s\n' "Building OctoType..."

    # rustup may have just been installed in a child shell by install-deps.sh.
    if [[ -x "${CARGO_HOME:-$HOME/.cargo}/bin/rustup" ]]; then
        export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        printf '%s\n' \
            "Cargo not found. Run ./setup.sh first." >&2
        exit 1
    fi

    ./build.sh
fi

# Avoid GL/Vulkan discovery for the small text-only scene. Allow overrides.
if [[ ! -v GSK_RENDERER ]]; then
    export GSK_RENDERER=cairo
    export GDK_DISABLE="${GDK_DISABLE-gl,vulkan}"
fi

exec "$APP_BIN" "$@"
