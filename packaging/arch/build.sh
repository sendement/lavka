#!/bin/sh
# A package of the last commit for any x86-64 computer, whatever this one's
# makepkg.conf says. The folder is seen as /mnt, so no path of it gets in.
# Result: target/arch/lavka-*.pkg.tar.zst
set -eu
cd "$(dirname "$0")/../.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=$PWD/target/arch
mkdir -p "$out"
rm -rf "$out/src" "$out/pkg" "$out"/lavka-*
cp packaging/arch/PKGBUILD "$out/"
git archive --prefix="lavka-$v/" -o "$out/lavka-$v.tar.gz" HEAD
cat /etc/makepkg.conf /etc/makepkg.conf.d/rust.conf | sed 's/-march=native/-march=x86-64 -mtune=generic/; s/-C target-cpu=native/-C target-cpu=x86-64/' > "$out/makepkg.conf"
echo 'unset PKGDEST SRCDEST BUILDDIR; PACKAGER="Sendem <18467008+sendement@users.noreply.github.com>"' >> "$out/makepkg.conf"
bwrap --dev-bind / / --bind "$out" /mnt --chdir /mnt makepkg --config /mnt/makepkg.conf -f --skipchecksums --nodeps "$@"
ls -la "$out"/*.pkg.tar.zst
