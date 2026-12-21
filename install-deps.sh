#!/usr/bin/env bash
# Install native build + runtime dependencies for the current desktop user.
set -Eeuo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
source /etc/os-release
case " $ID ${ID_LIKE:-} " in
    *" ubuntu "*|*" debian "*) ;;
    *) echo "This installer supports Debian and Ubuntu." >&2; exit 1 ;;
esac
packages=(build-essential pkg-config libgtk-4-dev libsqlite3-dev libcurl4-openssl-dev cmake sqlite3 ca-certificates curl git python3 libsdl2-2.0-0 fonts-dejavu-core)
case ${1:-} in
    --rust-only) ;;
    --tests) packages+=(xvfb xauth xdotool x11-xkb-utils x11-utils imagemagick) ;;
    --dry-run) printf 'apt-get install -y %s\n' "${packages[*]}"; echo 'Install Rust stable via rustup and run ./setup.sh'; exit 0 ;;
    '') ;;
    *) echo "Usage: ./install-deps.sh [--tests|--dry-run]" >&2;exit 2 ;;
esac
if [[ ${1:-} != --rust-only ]]; then
    admin=()
    if (( EUID != 0 )); then
        command -v sudo >/dev/null || { echo "Install sudo or run the package step as root." >&2; exit 1; }
        admin=(sudo)
    fi
    "${admin[@]}" apt-get update
    "${admin[@]}" apt-get install -y "${packages[@]}"
fi
if (( EUID == 0 )) && [[ -n ${SUDO_USER:-} && $SUDO_USER != root ]]; then
    exec sudo -H -u "$SUDO_USER" ./install-deps.sh --rust-only
fi
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
if ! command -v rustup >/dev/null; then
    curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
fi
rustup toolchain install stable --profile minimal --component rustfmt,clippy
./setup.sh
echo 'Ready. Run ./run.sh --build'
