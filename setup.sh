#!/usr/bin/env bash
set -Eeuo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
source /etc/os-release
case "$ID" in
fedora*) deps='dnf install gcc gtk4-devel sqlite-devel libcurl-devel cmake pkgconf-pkg-config';;
arch*) deps='pacman -S base-devel gtk4 sqlite curl cmake pkgconf';;
*) deps='apt install build-essential libgtk-4-dev libsqlite3-dev libcurl4-openssl-dev cmake pkg-config';;
esac
echo "System dependencies ($ID), install manually if missing: $deps"
command -v cargo && command -v rustc && rustc -V || { echo 'Install Rust stable via https://rustup.rs' >&2; exit 1; }
pkg-config --print-errors --exists 'gtk4 >= 4.0' sqlite3 libcurl
mkdir -p assets/corpus/compiled
cargo build --locked --release -p corpus-compiler "$@"
for lang in en ru; do
    "${CARGO_TARGET_DIR:-target}/release/corpus-compiler" "$lang" "assets/corpus/source/$lang.txt" "assets/corpus/compiled/$lang.vtc"
done
