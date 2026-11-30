#!/usr/bin/env bash
# Builds the Unity package tarball.
#
#   bindings/unity/pack.sh [--strict] <native-dir-or-release-dir> <out.tgz>
#
# <native-dir> is searched recursively for ds5native.dll, libds5native.so and libds5native.dylib
# (a cargo target directory, or a directory of downloaded release artifacts). The libraries are copied
# into Plugins/, every file and folder gets a .meta with a stable GUID (md5 of its path, so the
# output is reproducible), and the package is written as `package/` inside a gzip tar that Unity's
# "Add package from tarball" accepts. With --strict a missing library is an error; without it, a
# warning, which is what you want for a local build with only the host platform's library.
set -euo pipefail

strict=0
if [ "${1:-}" = "--strict" ]; then strict=1; shift; fi
if [ $# -ne 2 ]; then
  echo "usage: $0 [--strict] <native-dir-or-release-dir> <out.tgz>" >&2
  exit 2
fi

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
src="$here/com.iamkaf.ds5-native"
native="$(cd "$1" && pwd)"
out_dir="$(cd "$(dirname "$2")" && pwd)"
out="$out_dir/$(basename "$2")"
pkg_name="com.iamkaf.ds5-native"

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
pkg="$stage/package"
mkdir -p "$pkg"

# Source files, without editor leftovers or stale metas.
(cd "$src" && find . -type f ! -name '*.meta' ! -name '.*' ! -path '*/bin/*' ! -path '*/obj/*' -print0) |
  while IFS= read -r -d '' f; do
    mkdir -p "$pkg/$(dirname "$f")"
    cp "$src/$f" "$pkg/$f"
  done
for l in LICENSE-MIT LICENSE-APACHE; do
  [ -f "$repo/$l" ] && cp "$repo/$l" "$pkg/$l"
done

# Native libraries.
# The match closest to the top wins (a cargo target dir also holds copies under build/); several
# at the same depth are ambiguous.
find_one() {
  local name="$1" hits min
  hits="$(find "$native" -type f -name "$name" | awk -F/ '{ print NF "\t" $0 }' | sort -n -k1,1 -k2)"
  [ -z "$hits" ] && return 0
  min="$(printf '%s\n' "$hits" | head -n1 | cut -f1)"
  hits="$(printf '%s\n' "$hits" | awk -F'\t' -v m="$min" '$1 == m { print $2 }')"
  if [ "$(printf '%s\n' "$hits" | wc -l)" -gt 1 ]; then
    echo "error: several $name found under $native:" >&2
    echo "$hits" >&2
    exit 1
  fi
  printf '%s' "$hits"
}
install_lib() { # name dest-dir
  local name="$1" dest="$2" hit
  hit="$(find_one "$name")"
  if [ -z "$hit" ]; then
    if [ "$strict" -eq 1 ]; then echo "error: $name not found under $native" >&2; exit 1; fi
    echo "warning: $name not found under $native; the package will not support that platform" >&2
    return 0
  fi
  mkdir -p "$pkg/Plugins/$dest"
  cp "$hit" "$pkg/Plugins/$dest/$name"
  echo "plugin: $hit -> Plugins/$dest/$name"
}
install_lib ds5native.dll x86_64
install_lib libds5native.so x86_64
install_lib libds5native.dylib macOS

# Normalise permissions.
find "$pkg" -type d -exec chmod 755 {} +
find "$pkg" -type f -exec chmod 644 {} +

# .meta files -------------------------------------------------------------------------------

guid_for() { printf '%s' "$pkg_name/$1" | md5sum | cut -c1-32; }

# A PluginImporter meta. Args: guid editorOS editorCPU standalone standaloneCPU
# Standalone targets in 2021.3: Win, Win64, Linux64, OSXUniversal. Everything else is disabled.
plugin_meta() {
  local guid="$1" editor_os="$2" editor_cpu="$3" target="$4" cpu="$5" t
  cat <<YAML
fileFormatVersion: 2
guid: $guid
PluginImporter:
  externalObjects: {}
  serializedVersion: 2
  iconMap: {}
  executionOrder: {}
  defineConstraints: []
  isPreloaded: 0
  isOverridable: 1
  isExplicitlyReferenced: 0
  validateReferences: 1
  platformData:
  - first:
      Any: 
    second:
      enabled: 0
      settings: {}
  - first:
      Editor: Editor
    second:
      enabled: 1
      settings:
        CPU: $editor_cpu
        DefaultValueInitialized: true
        OS: $editor_os
YAML
  for t in Linux64 OSXUniversal Win Win64; do
    if [ "$t" = "$target" ]; then
      printf '  - first:\n      Standalone: %s\n    second:\n      enabled: 1\n      settings:\n        CPU: %s\n' "$t" "$cpu"
    else
      printf '  - first:\n      Standalone: %s\n    second:\n      enabled: 0\n      settings:\n        CPU: None\n' "$t"
    fi
  done
  printf '  userData: \n  assetBundleName: \n  assetBundleVariant: \n'
}

write_meta() { # relative path
  local rel="$1" path="$pkg/$1" guid base ext
  guid="$(guid_for "$rel")"
  base="$(basename "$rel")"
  ext="${base##*.}"
  [ "$ext" = "$base" ] && ext=""
  {
    if [ -d "$path" ]; then
      printf 'fileFormatVersion: 2\nguid: %s\nfolderAsset: yes\nDefaultImporter:\n  externalObjects: {}\n  userData: \n  assetBundleName: \n  assetBundleVariant: \n' "$guid"
    else
      case "$base" in
        ds5native.dll)        plugin_meta "$guid" Windows x86_64 Win64 x86_64 ;;
        libds5native.so)      plugin_meta "$guid" Linux x86_64 Linux64 x86_64 ;;
        libds5native.dylib)   plugin_meta "$guid" OSX AnyCPU OSXUniversal AnyCPU ;;
        *)
          case "$ext" in
            cs)
              printf 'fileFormatVersion: 2\nguid: %s\nMonoImporter:\n  externalObjects: {}\n  serializedVersion: 2\n  defaultReferences: []\n  executionOrder: 0\n  icon: {instanceID: 0}\n  userData: \n  assetBundleName: \n  assetBundleVariant: \n' "$guid" ;;
            asmdef)
              printf 'fileFormatVersion: 2\nguid: %s\nAssemblyDefinitionImporter:\n  externalObjects: {}\n  userData: \n  assetBundleName: \n  assetBundleVariant: \n' "$guid" ;;
            md|json|txt|xml|yml|yaml)
              printf 'fileFormatVersion: 2\nguid: %s\nTextScriptImporter:\n  externalObjects: {}\n  userData: \n  assetBundleName: \n  assetBundleVariant: \n' "$guid" ;;
            *)
              printf 'fileFormatVersion: 2\nguid: %s\nDefaultImporter:\n  externalObjects: {}\n  userData: \n  assetBundleName: \n  assetBundleVariant: \n' "$guid" ;;
          esac ;;
      esac
    fi
  } > "$path.meta"
}

# Folders ending in ~ (Samples~, Documentation~) are ignored by Unity and get no metas.
(cd "$pkg" && find . -mindepth 1 ! -name '*.meta' ! -path '*~/*' ! -name '*~' | sed 's|^\./||' | sort) |
  while IFS= read -r rel; do write_meta "$rel"; done

find "$pkg" -type f -exec chmod 644 {} +

# Reproducible tarball: sorted names, fixed times and owners, no gzip timestamp.
rm -f "$out"
tar --sort=name --mtime='2020-01-01 00:00:00Z' --owner=0 --group=0 --numeric-owner \
    -C "$stage" -cf - package | gzip -n -9 > "$out"
echo "wrote $out ($(wc -c < "$out") bytes)"
