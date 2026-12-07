#!/usr/bin/env bash
# Downloads the fonts the app embeds (Panchang + Outfit) from Fontshare into assets/fonts/.
# Their license allows embedding them in the app but not redistributing the font files,
# so they are not committed to the repo: run this once before building.
set -euo pipefail
cd "$(dirname "$0")/.."

dest=assets/fonts
mkdir -p "$dest"

# Python's zipfile works the same on Linux, macOS and Windows runners.
py=""
for candidate in python3 python; do
    if "$candidate" -c "" >/dev/null 2>&1; then
        py=$candidate
        break
    fi
done
if [ -z "$py" ]; then
    echo "fetch_fonts.sh: needs python3 to unzip the fonts" >&2
    exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# fetch <fontshare family> <ttf files...>
fetch() {
    local family=$1
    shift

    local missing=0
    for file in "$@"; do
        [ -f "$dest/$file" ] || missing=1
    done
    if [ "$missing" = 0 ]; then
        echo "$family: already downloaded"
        return
    fi

    echo "$family: downloading from fontshare.com"
    curl -fsSL "https://api.fontshare.com/v2/fonts/download/$family" -o "$tmp/$family.zip"
    "$py" -m zipfile -e "$tmp/$family.zip" "$tmp/$family"
    for file in "$@"; do
        find "$tmp/$family" -path "*/WEB/fonts/$file" -exec cp {} "$dest/" \;
        if [ ! -f "$dest/$file" ]; then
            echo "fetch_fonts.sh: $file not found in the $family download" >&2
            exit 1
        fi
    done
}

fetch panchang Panchang-Bold.ttf
fetch outfit Outfit-Regular.ttf Outfit-Medium.ttf
