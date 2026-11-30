# Native libraries

This package needs the ds5-native C library for each platform. The release tarball
(`com.iamkaf.ds5-native-<version>.tgz`) already contains them. When you use the package from source,
for example through a git URL, copy them into your own project instead (not into this package, which
is read-only) and select the right platforms in the Inspector of each file.

| File | Folder | Platform in the importer |
| --- | --- | --- |
| `ds5native.dll` | `Plugins/x86_64/` | Windows x86_64, Editor on Windows |
| `libds5native.so` | `Plugins/x86_64/` | Linux x86_64, Editor on Linux |
| `libds5native.dylib` | `Plugins/macOS/` | macOS (Intel and Apple silicon), Editor on macOS |

Get them from the GitHub release assets, or build them with `cargo build -p ds5-native-ffi --release`
(the output is in `target/release/`).

Unity matches the C# `[DllImport("ds5native")]` name to whichever of these is enabled for the current
platform. Do not enable more than one file for the same platform.

`bindings/unity/pack.sh` in the repository copies the libraries into this layout, writes the `.meta`
files with the correct importer settings, and builds the tarball.
