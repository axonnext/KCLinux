# KinoChest dependency review

[Project overview](README.md) · [Third-party notices](THIRD-PARTY-NOTICES.txt)

## Current Linux builds

Cargo downloads every library from [crates.io](https://crates.io) while it builds, in the version that `Cargo.lock` names, and checks the SHA-256 digest of each one. No library is patched, forked or kept in this repository.

KinoChest and its uninstaller are built from the same locked libraries. The application has no built-in updater.

KinoChest reads and writes its own documents with serde_axon alone. Connections to TMDB, TVDb, OMDb and IMDb use the OpenSSL 3 library and the certificates of the system.

| Dependency scope | Libraries | Library versions | In more than one version |
|---|---:|---:|---:|
| Excluding procedural macros | 328 | 341 | 13 |
| Normal dependencies, including procedural macros | 390 | 407 | 16 |
| Normal and build dependencies | 404 | 421 | 16 |

Each version is counted once, however many libraries use it. Counts exclude KinoChest. The first row is what the linker chooses from. None of these counts measures how much code ends up in the program. The lockfile also records dependencies for other systems and for optional backends that a Linux build never uses.

## Direct dependencies

| Library | Version | What KinoChest uses it for |
|---|---|---|
| `slint` | 1.19.1 | The desktop interface |
| `serde_axon` | 1.2.0 | Catalogues, settings, keys and exports, and the services’ replies |
| `serde` | 1.0.230 | The records in those documents |
| `reqwest` | 0.13.5 | Requests to the information services |
| `image` | 0.25.10 | Decoding and scaling posters |
| `flate2` | 1.1.11 | Unpacking IMDb’s daily files |
| `regex` | 1.13.2 | Reading titles, seasons and episodes from file names |
| `icu_normalizer`, `unicase` | 2.4.0, 2.10.0 | Finding a title in any letter case and Unicode spelling |
| `walkdir` | 3.1.1 | Walking a library’s folder |
| `notify` | 9.0.1 | Watching the open library for moved and deleted files |
| `rayon-core` | 1.13.0 | Worker threads |
| `rfd` | 0.18.0 | The desktop’s folder and file dialogs |
| `log` | 0.4.35 | Hearing from `rfd` that the desktop has no such dialog |
| `zbus` | 5.19.0 | Asking the desktop whether it can show a file dialog |
| `libc` | 0.2.191 | Telling drives apart, and moving files to the Trash without replacing any there |
| `slint-build` | 1.19.1 | Compiling the interface |
| `sha2`, `toml` | 0.10.9, 1.2.3 | Tests of the lockfile and of AXON files |

## Libraries of the system

The programs load these libraries of the system when they start. The packages ask for them.

| Library | Needed for |
|---|---|
| glibc 2.35 or newer | Everything |
| OpenSSL 3 | Connections to the services |
| Fontconfig | Finding fonts |
| libX11, libXcursor, libXi, libxcb | Windows on X11 |
| libwayland-client, libwayland-egl | Windows on Wayland |
| libxkbcommon | The keyboard |
| libEGL, libGL | Drawing with the graphics card. Without one, KinoChest draws with the processor. |
| libdbus | The desktop’s file dialogs |

KinoChest also starts `xdg-open`, which opens videos and web pages, and `zenity` where the desktop has no file dialog of its own. The uninstaller starts `pkexec`.

## Why sixteen names have multiple versions

| Library | Versions | Requirements |
|---|---|---|
| `smithay-client-toolkit`, `calloop`, `calloop-wayland-source` | 0.19.2 and 0.20.0, 0.13.0 and 0.14.5, 0.3.0 and 0.4.2 | winit 0.30 requires the older ones for its windows on Wayland. The clipboard on Wayland uses the newer ones. |
| `rustix`, `linux-raw-sys` | 0.38.44 and 1.1.6, 0.4.15 and 0.12.1 | winit 0.30 requires the older ones. |
| `thiserror`, `thiserror-impl` | 1.0.69, 2.0.21 | The older Wayland libraries of winit require 1. |
| `tiny-skia`, `tiny-skia-path` | 0.11.4, 0.12.0 | winit draws the title bar on Wayland with 0.11. Slint uses 0.12. |
| `hashbrown` | 0.14.5, 0.16.1, 0.17.2 | indexmap and the font libraries use 0.17. clru, a cache in Slint, requires 0.16. rowan, which only the Slint compiler uses, requires 0.14. |
| `miniz_oxide` | 0.8.9, 0.9.1 | png requires 0.8. flate2 uses 0.9. |
| `phf`, `phf_shared` | 0.12.1, 0.14.0 | chrono-tz requires 0.12. The accessibility library uses 0.14. |
| `walkdir` | 2.5.1, 3.1.1 | notify requires 2.5. KinoChest walks a library with 3.1. |
| `smol_str` | 0.2.2, 0.3.7 | winit needs 0.2 in the program. The Slint compiler needs 0.3. |
| `syn` | 2.0.119, 3.0.10 | Procedural macros only. Neither version is part of the program. |

## How to reproduce the counts

Run the following from the repository root. Count distinct names and versions after ignoring repeated references marked with an asterisk.

```sh
cargo tree --locked --target x86_64-unknown-linux-gnu --edges normal,no-proc-macro --prefix none
cargo tree --locked --target x86_64-unknown-linux-gnu --edges normal --prefix none
cargo tree --locked --target x86_64-unknown-linux-gnu --edges normal,build --prefix none
```

The Linux workflow runs [check-duplicates.sh](.github/workflows/check-duplicates.sh). It rejects a library that newly comes in twice and an increase beyond the versions above. Fewer versions always pass. It also requires a licence text in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) for every library in the programs whose licence asks for one.
