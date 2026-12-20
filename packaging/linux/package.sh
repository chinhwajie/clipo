#!/usr/bin/env bash
set -euo pipefail

binary=$(realpath "${1:?Pass the amd64 Clipo executable}")
output=$(realpath -m "${2:?Pass the output directory}")
version=${3:?Pass the package version}
repo=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
root="$work/debian/clipo"

test "$(dpkg --print-architecture)" = amd64
readelf -h "$binary" | awk '/Machine:/ { if ($0 ~ /X86-64/) found=1 } END { exit !found }'
mkdir -p "$root/DEBIAN" "$output"
install -Dm755 "$binary" "$root/usr/bin/clipo"
strip --strip-debug "$root/usr/bin/clipo"
install -Dm644 "$repo/LICENSE" "$root/usr/share/doc/clipo/copyright"
install -Dm644 "$repo/packaging/linux/app.clipo.desktop" "$root/usr/share/applications/app.clipo.desktop"
extension="clipo-clipboard@clipo.app"
for file in metadata.json extension.js; do
    install -Dm644 "$repo/packaging/linux/gnome-shell/$extension/$file" \
        "$root/usr/share/gnome-shell/extensions/$extension/$file"
done
icons="$root/usr/share/icons/hicolor"
for size in 32 64 128 256; do
    folder="$icons/${size}x${size}/apps"
    mkdir -p "$folder"
    convert "$repo/assets/clipo-icon-linux.png" -resize "${size}x${size}" "$folder/app.clipo.png"
done

cat > "$root/DEBIAN/control" <<CONTROL
Package: clipo
Version: $version
Section: utils
Priority: optional
Architecture: amd64
Maintainer: Clipo contributors <chinhwajie@users.noreply.github.com>
Homepage: https://github.com/chinhwajie/clipo
Description: Lightweight desktop clipboard history application
 Clipo provides a searchable clipboard history interface.
CONTROL
printf 'Source: clipo\n\n' > "$work/debian/control"
cat "$root/DEBIAN/control" >> "$work/debian/control"
dependencies=$(cd "$work" && dpkg-shlibdeps -O -e debian/clipo/usr/bin/clipo)
printf 'Depends: %s, libvulkan1\n' "${dependencies#shlibs:Depends=}" >> "$root/DEBIAN/control"
desktop-file-validate "$root/usr/share/applications/app.clipo.desktop"
package="$output/clipo_${version}_amd64.deb"
dpkg-deb --root-owner-group --build "$root" "$package"
dpkg-deb --info "$package"
