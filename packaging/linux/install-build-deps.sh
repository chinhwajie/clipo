#!/usr/bin/env bash
set -euo pipefail

apt-get update
apt-get install -y --no-install-recommends \
    build-essential pkg-config libfontconfig-dev libwayland-dev \
    libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
    dpkg-dev imagemagick desktop-file-utils
