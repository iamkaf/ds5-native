#!/usr/bin/env bash
# Assembles the release zip: addons/ds5_native/{ds5_native.gdextension,LICENSE-*,bin/<libs>}.
# Usage: pack.sh <dir-with-built-libs> <out.zip>
#
# The libs directory must hold the three libraries under the names the .gdextension expects:
#   libds5_native_godot.linux.x86_64.so
#   ds5_native_godot.windows.x86_64.dll
#   libds5_native_godot.macos.dylib        (universal: x86_64 + arm64)
set -euo pipefail

libs=${1:?usage: pack.sh <dir-with-built-libs> <out.zip>}
out=${2:?usage: pack.sh <dir-with-built-libs> <out.zip>}
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
manifest="$here/addon/addons/ds5_native/ds5_native.gdextension"

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
addon="$stage/addons/ds5_native"
mkdir -p "$addon/bin"
cp "$manifest" "$addon/"
cp "$repo/LICENSE-MIT" "$repo/LICENSE-APACHE" "$here/THIRD_PARTY.md" "$addon/"

# Every library the manifest names must be present, and nothing else is shipped.
for lib in $(sed -n 's|^[a-z0-9._]* *= *"res://addons/ds5_native/bin/\(.*\)"$|\1|p' "$manifest" | sort -u); do
    if [ ! -f "$libs/$lib" ]; then
        echo "missing $libs/$lib" >&2
        exit 1
    fi
    cp "$libs/$lib" "$addon/bin/"
done

mkdir -p "$(dirname "$out")"
out=$(cd "$(dirname "$out")" && pwd)/$(basename "$out")
rm -f "$out"
(cd "$stage" && zip -qr -X "$out" addons)
echo "wrote $out"
