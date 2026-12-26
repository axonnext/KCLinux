# Contributing to KinoChest

[Project overview](README.md) · [Application guide](REFERENCE.md) · [Linux checks](docs/LINUX-VERIFICATION.md)

## Report a problem

Include the KinoChest version shown in **Help → About KinoChest**, your distribution and its version, your desktop, whether it runs on X11 or Wayland, and whether you used a package or a build of your own. Describe what you selected, what you expected and what happened.

If a title was matched wrongly, give the file name, the name of the folder around it and the title you expected. A made-up name with the same pattern is just as useful. Mention which services have a key in **Settings**.

Remove account names, private paths and viewing history from screenshots and logs. Never post `keys.axn2`: it holds your service keys in plain text. Catalogues and exports include folder names and watched marks. The [sample export](examples/sample_media_catalog.axn2) shows their layout without anyone’s data.

## Find the relevant code

[KinoChest’s source](src/KinoChest) is organised by responsibility. The four top-level modules are declared in [main.rs](src/KinoChest/main.rs). Each folder has its own `mod.rs` file. Unit tests sit beside the code they cover, and a test has a name such as `Core::parser::tests::…`. Cargo locates KinoChest and its uninstaller through the binary targets in [Cargo.toml](Cargo.toml). The [build script](build.rs) compiles the Slint windows and embeds the offline guide.

| Area | Start here |
| --- | --- |
| Application entry point | [main.rs](src/KinoChest/main.rs) |
| Titles and episodes in file names | [Release names](src/KinoChest/Core/release_name.rs), [parser](src/KinoChest/Core/parser.rs) |
| Scanning and moved files | [Scanner](src/KinoChest/Core/scanner/mod.rs), [file identity](src/KinoChest/Core/media_identity.rs) |
| TMDB, TVDb and OMDb lookups | [Lookup](src/KinoChest/Core/lookup.rs), [TMDB](src/KinoChest/Core/tmdb.rs), [TVDb](src/KinoChest/Core/tvdb.rs), [OMDb](src/KinoChest/Core/omdb/mod.rs) |
| IMDb lists and ratings | [IMDb data](src/KinoChest/Core/imdb_data/mod.rs) |
| Shelves, search and sorting | [Shelf](src/KinoChest/Core/shelf/mod.rs) |
| Play, folders and web pages | [Playback](src/KinoChest/Core/playback.rs), [what the desktop opens](src/KinoChest/Core/shell.rs) |
| Catalogues | [Catalogue](src/KinoChest/Core/catalogue/mod.rs), [export and import](src/KinoChest/Core/exchange.rs) |
| Settings and keys | [Settings documents](src/KinoChest/Core/axon_store/mod.rs) |
| Deleting files | [Deletion](src/KinoChest/Core/deletion/mod.rs) |
| Work shared between threads | [Background jobs](src/KinoChest/Core/background.rs), [parallel batches](src/KinoChest/Core/parallel/mod.rs) |
| Screen state and event handling | [View models](src/KinoChest/ViewModels/mod.rs) |
| Shared interface elements | [Controls](src/KinoChest/Controls/common.slint) |
| Window and pages | [Main window](src/KinoChest/MainWindow/MainWindow.slint), [menu bar](src/KinoChest/MainWindow/menu_bar.slint), [event loop](src/KinoChest/MainWindow/mod.rs) |
| Packages and the uninstaller | [Packaging](packaging/README.md), [uninstaller](uninstaller/README.md) |
| Libraries | [Cargo.toml](Cargo.toml), [what each one is for](DEPENDENCIES.md) |

The [application guide](REFERENCE.md#architecture) describes the files in each folder. Add a new source file to its list. `cargo test` compares the list with the folder. Keep Slint components and screen state out of `Core/`. A new screen can use the shared controls in `Controls/` and keep its Rust event handlers in `ViewModels/`. Slow work belongs in the core, on its background queues, so the window stays responsive.

## Test a change

Start with the [build instructions](README.md#build-from-source). From the repository root, run

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

If you change a dependency, run `bash .github/workflows/check-duplicates.sh` and update [DEPENDENCIES.md](DEPENDENCIES.md) and [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

For interface changes, check the dark and light appearance, both sizes and a small window, and try the change with the keyboard as well as the mouse. Use invented titles in screenshots. Update the [offline guide](KCL_Help.html) when a label or a step changes. `cargo test` checks its links and pictures.

Check changes to scanning, moving and deleting with test files in the home folder of a user made for the test. Include a file that is renamed or replaced while a question is open, and a drive other than the one with the home folder. The [Linux checklist](docs/LINUX-VERIFICATION.md) covers the packages, the uninstaller and the installed app.

## Submit a change

Explain the problem and how to reproduce it. Include the tests you ran and any checks still outstanding. For a visual change, add a screenshot with invented titles. Leave personal catalogues, service keys, posters, compiled programs, packages and generated build folders out of your submission.
