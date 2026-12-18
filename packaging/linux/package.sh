#!/bin/bash
# Builds Moody for Linux and packs it as a .tar.gz and a .deb in dist/.
#
#   packaging/linux/package.sh
#
# Links against the glibc of the machine it is built on: CI builds on the oldest Ubuntu it
# supports, so the packages run on that and anything newer.
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "moody"))')
arch=$(uname -m)
case "$arch" in
    x86_64) deb_arch=amd64 ;;
    aarch64) deb_arch=arm64 ;;
    *) echo "no package for $arch" >&2; exit 1 ;;
esac

cargo build --release --locked -p moody
mkdir -p dist

# One tree, as installed under /usr, for both packages.
root=target/package/linux/root
rm -rf target/package/linux
install -Dm755 target/release/moody "$root/usr/bin/moody"
install -Dm644 packaging/linux/moody.desktop "$root/usr/share/applications/moody.desktop"
install -Dm644 packaging/moody.svg "$root/usr/share/icons/hicolor/scalable/apps/moody.svg"
# Pixel sizes too: some docks and launchers take no SVG, and the small ones are drawn simpler.
for n in 16 32 48 64 128 256 512; do
    install -Dm644 "packaging/icon/moody-$n.png" "$root/usr/share/icons/hicolor/${n}x$n/apps/moody.png"
done

# The .tar.gz: the same files under a folder of the release's name.
name="moody-$version-linux-$arch"
mkdir -p "target/package/linux/$name"
cp -r "$root/usr/." "target/package/linux/$name/"
tar -C target/package/linux -czf "dist/$name.tar.gz" --owner=0 --group=0 "$name"

# The .deb. ALSA is the one library the binary is linked to beyond glibc; the window's
# (X11 or Wayland, Vulkan or GL) are opened at run time, from what the desktop has.
mkdir -p "$root/DEBIAN"
size=$(du -sk "$root/usr" | cut -f1)
cat > "$root/DEBIAN/control" <<CONTROL
Package: moody
Version: $version
Architecture: $deb_arch
Maintainer: Moody <noreply@moody.invalid>
Installed-Size: $size
Depends: libc6 (>= 2.35), libasound2t64 | libasound2
Recommends: libvulkan1 | libgl1
Section: sound
Priority: optional
Homepage: https://github.com/berendkleinhaneveld/moody
Description: Record, arrange and mix music
 Moody is a digital audio workstation: it records audio and MIDI, edits takes and comps,
 hosts CLAP and VST3 plug-ins and renders mixes and stems.
CONTROL
dpkg-deb --build --root-owner-group "$root" "dist/moody_${version}_${deb_arch}.deb" >/dev/null

ls -l dist/"$name".tar.gz dist/moody_"${version}"_"${deb_arch}".deb
