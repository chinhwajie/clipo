#!/usr/bin/env bash
set -euo pipefail

packages=(
    build-essential pkg-config libfontconfig-dev libwayland-dev libgtk-4-dev libadwaita-1-dev
    libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev
    dpkg-dev imagemagick desktop-file-utils "$@"
)

if [[ ${GITHUB_ACTIONS:-} != true || ! -r /etc/apt/sources.list.d/ubuntu.sources ]]; then
    apt-get update
    apt-get install -y --no-install-recommends "${packages[@]}"
    exit
fi

sources=$(mktemp -d)
trap 'rm -r "$sources"' EXIT
chmod 755 "$sources"
cache_dir=${CLIPO_APT_CACHE_DIR:-}
shopt -s nullglob
if [[ -n "$cache_dir" && -f "$cache_dir/.ready" ]]; then
    mkdir "$sources/empty"
    touch "$sources/empty.list"
    offline_options=(
        -o "Dir::Etc::sourcelist=$sources/empty.list"
        -o "Dir::Etc::sourceparts=$sources/empty"
        -o "Dir::State::lists=$sources/empty"
    )
    cached_archives=("$cache_dir"/*.deb)
    if apt-get "${offline_options[@]}" install -y --no-install-recommends \
        "${packages[@]}" "${cached_archives[@]}"; then
        exit
    fi
    echo "Cached packages could not be installed. Fetching them from Ubuntu." >&2
fi

# Use Ubuntu's sources only. On the hosted runner an unrelated repository
# or a slow mirror must not consume the release job's time budget.
source_file="$sources/ubuntu.sources"
archives="$sources/archives"
mkdir "$archives"
cp /etc/apt/sources.list.d/ubuntu.sources "$source_file"
apt_options=(
    -o "Dir::Etc::sourcelist=$source_file"
    -o "Dir::Etc::sourceparts=-"
    -o "Dir::Cache::archives=$archives"
    -o Acquire::Retries=0
    -o Acquire::http::Timeout=10
    -o Acquire::https::Timeout=10
    -o Acquire::Languages=none
)

update_timeout=25s
download_timeout=35s
if [[ ${CLIPO_PACKAGE_ARTIFACTS:-false} != true ]]; then
    update_timeout=90s
    download_timeout=180s
fi

fetch_packages() {
    timeout --kill-after=5s "$update_timeout" apt-get "${apt_options[@]}" update --error-on=any &&
        timeout --kill-after=5s "$download_timeout" apt-get "${apt_options[@]}" install \
            -y --no-install-recommends --download-only "${packages[@]}"
}

# The Azure mirror was the slow endpoint in the release build logs.
sed -Ei 's#https?://azure\.archive\.ubuntu\.com/ubuntu/?#https://archive.ubuntu.com/ubuntu/#g' "$source_file"
if ! fetch_packages; then
    rm -f -- "$archives"/*.deb
    sed -Ei 's#https?://archive\.ubuntu\.com/ubuntu/?#https://azure.archive.ubuntu.com/ubuntu/#g' "$source_file"
    fetch_packages
fi

if [[ -n "$cache_dir" ]]; then
    mkdir -p "$cache_dir"
    rm -f -- "$cache_dir/.ready" "$cache_dir"/*.deb
    downloaded_archives=("$archives"/*.deb)
    if (( ${#downloaded_archives[@]} > 0 )); then
        cp -- "${downloaded_archives[@]}" "$cache_dir/"
    fi
fi
apt-get "${apt_options[@]}" install -y --no-install-recommends --no-download "${packages[@]}"
if [[ -n "$cache_dir" ]]; then
    touch "$cache_dir/.ready"
fi
