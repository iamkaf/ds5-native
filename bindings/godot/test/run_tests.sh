#!/usr/bin/env bash
# Builds the GDExtension, installs it into this project and runs test.gd headlessly.
# Never opens a controller. Usage: run_tests.sh [release]   (GODOT=path overrides `godot`)
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
godot=${GODOT:-godot}

"$here/../install.sh" "$here" "$@"

# Godot lists extensions in .godot/extension_list.cfg, written by an import pass. Godot 4.7.2
# can crash when that first headless import exits, after the files are written, so ignore it.
"$godot" --headless --path "$here" --import >/dev/null 2>&1 || true
"$godot" --headless --path "$here" --script res://test.gd
