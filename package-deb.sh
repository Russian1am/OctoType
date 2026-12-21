#!/usr/bin/env bash
# Build a native package. Extra arguments are passed to dpkg-shlibdeps.
set -Eeuo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
umask 022
app=io.github.Russian1am.OctoType
version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' crates/octotype-desktop/Cargo.toml)
arch=$(dpkg --print-architecture)
dpkg --validate-version "$version"
./setup.sh
./build.sh
target=$(realpath "${CARGO_TARGET_DIR:-target}")
binary="$target/release/octotype"
dynamic=$(readelf -d "$binary")
if grep -Eq '\((RPATH|RUNPATH)\)' <<<"$dynamic"; then
    echo "Remove custom runtime library paths and rebuild before packaging." >&2
    exit 1
fi

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
pkg="$work/debian/octotype"
install -Dm755 "$binary" "$pkg/usr/lib/octotype/octotype"
install -Dm644 assets/corpus/compiled/{en,ru}.vtc -t "$pkg/usr/lib/octotype/corpus"
install -Dm644 assets/corpus/LICENSE.md "$pkg/usr/share/doc/octotype/copyright"
install -Dm644 "assets/icons/$app.svg" "$pkg/usr/share/icons/hicolor/scalable/apps/$app.svg"
install -Dm644 "assets/$app.desktop" "$pkg/usr/share/applications/$app.desktop"
install -d "$pkg/usr/bin" "$pkg/DEBIAN" "$target/debian"
ln -s ../lib/octotype/octotype "$pkg/usr/bin/octotype"

# SQLite's unixepoch() is used in SQL and invisible to the ELF scanner.
printf 'Source: octotype\n\nPackage: octotype\nArchitecture: any\n' >"$work/debian/control"
deps=$(cd "$work" && dpkg-shlibdeps -O -xlibsqlite3-0 "$@" debian/octotype/usr/lib/octotype/octotype)
[[ "$deps" == shlibs:Depends=?* ]]
cat >"$pkg/DEBIAN/control" <<CONTROL
Package: octotype
Version: $version
Architecture: $arch
Section: education
Priority: optional
Maintainer: OctoType <Russian1am@users.noreply.github.com>
Homepage: https://github.com/Russian1am/OctoType
Installed-Size: $(du -sk "$pkg/usr" | cut -f1)
Depends: ${deps#shlibs:Depends=}, libsqlite3-0 (>= 3.38), fonts-dejavu-core, ca-certificates, packagekit-tools
Recommends: python3, libsdl2-2.0-0
Description: Touch typing trainer for Russian and English
 Practice typing with lessons, races, adaptive exercises and local statistics.
 Optional audio dictation downloads voices on first use.
CONTROL
file="octotype_${version}_${arch}.deb"
dpkg-deb --root-owner-group -Zxz --build "$pkg" "$target/debian/$file"
(cd "$target/debian" && sha256sum "$file" > "$file.sha256")
