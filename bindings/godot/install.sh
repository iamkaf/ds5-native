#!/usr/bin/env bash
# Builds the extension for this machine and installs the addon into a Godot project.
# Usage: install.sh <godot-project-dir> [release]
set -euo pipefail

project=${1:?usage: install.sh <godot-project-dir> [release]}
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
profile=debug
cargo_flags=()
if [ "${2:-}" = release ]; then
    profile=release
    cargo_flags=(--release)
fi

(cd "$repo" && cargo build -p ds5-native-godot "${cargo_flags[@]}")

case "$(uname -s)" in
    Linux) lib=libds5_native_godot.so; dest=libds5_native_godot.linux.x86_64.so ;;
    Darwin) lib=libds5_native_godot.dylib; dest=libds5_native_godot.macos.dylib ;;
    MINGW* | MSYS* | CYGWIN*) lib=ds5_native_godot.dll; dest=ds5_native_godot.windows.x86_64.dll ;;
    *) echo "unsupported OS" >&2; exit 2 ;;
esac

addon="$project/addons/ds5_native"
rm -rf "$addon"
mkdir -p "$addon/bin"
cp "$here/addon/addons/ds5_native/ds5_native.gdextension" "$addon/"
cp "$repo/target/$profile/$lib" "$addon/bin/$dest"
echo "installed $addon"
