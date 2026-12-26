#!/bin/bash
# Builds KinoChest for 64-bit Linux and packs it in a .deb (Debian, Ubuntu, Linux Mint) and an .rpm
# (Fedora, openSUSE) with the same files. The packages are left in target/packages.
#
# It needs Rust, a C compiler, pkg-config, the OpenSSL and Fontconfig headers, dpkg-deb and rpmbuild.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
target=${CARGO_TARGET_DIR:-target}
packages=$target/packages
files=$packages/files
app=io.github.axonnext.KinoChest

# The programs do not have to name the folders of the computer that they were built on.
RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=/usr/src/kinochest"
RUSTFLAGS+=" --remap-path-prefix=$(realpath -m "$target")=/usr/src/kinochest/target"
RUSTFLAGS+=" --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/usr/src/cargo"
export RUSTFLAGS
cargo build --release --locked --bins

rm -rf "$packages"
mkdir -p "$files"

# put MODE FILE PLACE
put() { install -D -m "$1" "$2" "$files/usr/$3"; }

put 755 "$target/release/kinochest" bin/kinochest
put 755 "$target/release/kinochest-uninstall" libexec/kinochest/uninstall
put 755 packaging/remove-package libexec/kinochest/remove-package
for entry in "$app" "$app.Help" "$app.Uninstall"; do
    put 644 "packaging/$entry.desktop" "share/applications/$entry.desktop"
done
for size in 16 24 32 48 64 128 256; do
    put 644 "assets/icons/kinochest-$size.png" "share/icons/hicolor/${size}x$size/apps/$app.png"
done
put 644 "packaging/$app.metainfo.xml" "share/metainfo/$app.metainfo.xml"
put 644 "packaging/$app.policy" "share/polkit-1/actions/$app.policy"
put 644 resources/region-codes.axn2 share/kinochest/region-codes.axn2
put 644 KCL_Help.html share/doc/kinochest/KCL_Help.html
for page in Help/*; do
    put 644 "$page" "share/doc/kinochest/$page"
done
for text in CHANGELOG.md LICENSE THIRD-PARTY-NOTICES.txt resources/LICENSE-UNICODE.txt \
    packaging/copyright; do
    put 644 "$text" "share/doc/kinochest/$(basename "$text")"
done

# The oldest C library that has everything the programs need. Newer functions that Rust can do without
# are marked as weak.
glibc=$(readelf -VW "$files/usr/bin/kinochest" "$files/usr/libexec/kinochest/uninstall" |
    grep -v WEAK | grep -o 'Name: GLIBC_[0-9.]*' | sed 's/.*_//' | sort -V | tail -n 1)
[ -n "$glibc" ]

deb=$packages/deb
mkdir -p "$deb/DEBIAN"
cp -a "$files/usr" "$deb/usr"
sed -e "s/@VERSION@/$version/" -e "s/@GLIBC@/$glibc/" \
    -e "s/@SIZE@/$(du -sk "$deb/usr" | cut -f 1)/" packaging/control > "$deb/DEBIAN/control"
(cd "$deb" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)
dpkg-deb --root-owner-group -Zxz --build "$deb" "$packages/KinoChest-$version-Linux-x64.deb"

rpmbuild -bb --quiet --target x86_64 \
    --define "_topdir $(realpath "$packages")/rpm" \
    --define "_rpmdir $(realpath "$packages")/rpm" \
    --define "_rpmfilename kinochest.rpm" \
    --define "FILES $(realpath "$files")" \
    --define "RELEASE $version" \
    packaging/kinochest.spec
mv "$packages/rpm/kinochest.rpm" "$packages/KinoChest-$version-Linux-x64.rpm"

rm -rf "$files" "$deb" "$packages/rpm"
(cd "$packages" && sha256sum KinoChest-*)
