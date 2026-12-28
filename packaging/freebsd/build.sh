#!/bin/sh
# Build the FreeBSD pkg for jetfish.
#
# Usage: build.sh <version>
#
# Expects `target/release/jetfish` and the license files in the repository
# root; emits `dist/jetfish-<version>-freebsd-x86_64.pkg`.
set -eu

VER="${1:?usage: build.sh <version>}"
cd "$(dirname "$0")/../.."

rm -rf stage dist
mkdir -p stage/usr/local/bin stage/usr/local/share/licenses/jetfish dist
cp target/release/jetfish stage/usr/local/bin/jetfish
cp LICENSE-APACHE LICENSE-MIT stage/usr/local/share/licenses/jetfish/

sed "s/@VERSION@/${VER}/" packaging/freebsd/+MANIFEST > +MANIFEST
cp packaging/freebsd/pkg-plist pkg-plist
pkg create -M +MANIFEST -p pkg-plist -r stage -o dist
mv dist/jetfish-*.pkg "dist/jetfish-${VER}-freebsd-x86_64.pkg"
pkg info -lF "dist/jetfish-${VER}-freebsd-x86_64.pkg" | grep -q '/usr/local/bin/jetfish'
