<h1 align="center">
  <img src="Help/icon.png" alt="" width="104"><br>
  KinoChest
</h1>

<div align="center">

[![version 1.1.4](https://img.shields.io/badge/version-1.1.4-4c6ef5)](CHANGELOG.md)
[![Linux x64](https://img.shields.io/badge/Linux-x64-3776ab)](docs/LINUX-VERIFICATION.md)
[![Rust 1.96 or newer](https://img.shields.io/badge/Rust-1.96%2B-dea584)](#build-from-source)
[![serde_axon 1.2.0](https://img.shields.io/badge/serde__axon-1.2.0-dea584)](https://crates.io/crates/serde_axon/1.2.0)
[![licence GPL-3.0-only](https://img.shields.io/badge/licence-GPL--3.0--only-blue)](LICENSE)

This is KinoChest for Linux. [KinoChest for Windows](https://github.com/axonnext/KinoChest) has its own repository.

</div>

You know the movie is on one of your drives. You remember the poster and half the cast, but the folder shows three hundred file names, and none of them looks familiar. The show you started last month is on another drive, and your file manager can’t tell you which episode comes next.

KinoChest reads those folders and gives you shelves of covers. Open a movie to see its plot, ratings and technical details. Open a show to see its seasons and what you’ve watched so far. When you’re ready, **Play** opens the file in the player you already use.

Your videos stay where they are. KinoChest keeps a separate catalogue for each library, in text you can read. When you rename or move a video, it recognises the file and keeps your match and your watched mark.

## About the project

KinoChest is a free, open-source catalogue of movies and television shows for 64-bit Linux. It organises your videos and leaves playing them to your media player. Its desktop interface is built with [Slint](https://slint.dev/). Settings, service keys and catalogues use [AXON Next](https://github.com/axonnext/AXONNext).

There is a package for Ubuntu, Linux Mint and Debian, and one for Fedora and openSUSE. See [Install on Linux](#install-on-linux). KinoChest runs on X11 and on Wayland.

## Your movies and shows on shelves

Open **Movies** or **Television** in the sidebar and choose one genre, or **All** for a shelf per genre. **List** shows the same titles as compact rows. Search looks through the whole library, whatever you had open.

[![Shelf view with movies grouped by genre, a green bar on watched covers and the library’s size at the bottom](Help/pic-main.png)](Help/pic-main.png)

*Shelf view with invented titles. [Browse all 62 screenshots](docs/SCREENSHOTS.md).*

## What to watch next

Suppose you’re three episodes into a series and haven’t opened it for a month. **Continue Watching** lists every show you’ve started, each with the next episode you haven’t seen. A show’s page has a tab for each season, with a watched button on every episode.

| Pick up a series | Open a season |
| --- | --- |
| [![Continue Watching lists six shows, each with its next unwatched episode](Help/pic-resume-show.png)](Help/pic-resume-show.png) | [![A show’s page with season tabs, episode ratings, watched buttons and the selected file’s technical details](Help/pic-show.png)](Help/pic-show.png) |
| **Continue Watching** names the next episode of each show. | Mark one episode or the whole season as watched. |

## From file names to titles

* **Add Library…** looks through a folder first. It shows how many movies and episodes it found and how much space they take before it adds anything.
* **TMDB, TVDb and OMDb** supply titles, plots, genres and posters, using your own keys. IMDb ratings need no key.
* **Find Unmatched…** checks what the services missed against IMDb’s public lists. The comparison runs on your computer. You review the suggestions, and only the ones you tick are saved.
* **Fix Match** corrects one movie or a whole show. Search by title or paste an address or ID from IMDb, TVDb or TMDB.

| Review suggested matches | Correct one yourself |
| --- | --- |
| [![Review Matches with a movie and two episodes ticked, ready to apply](Help/pic-review-selected.png)](Help/pic-review-selected.png) | [![Fix Match offers the 1982 and 2011 versions of The Thing](Help/pic-fix-match.png)](Help/pic-fix-match.png) |

> [!IMPORTANT]
> **Delete…**, in a right-click menu, sends your video files to the Trash. If their folder holds no other videos to protect, the whole folder goes, with its subtitles and artwork. Read the question before you choose **Proceed**. Nothing else in KinoChest moves, renames or deletes your videos.

## Find it in KinoChest

| Question | Where to look |
| --- | --- |
| What should I watch tonight? | [Surprise Me](Help/pic-main.png) |
| Which episode comes next? | [Continue Watching](Help/pic-resume-show.png) |
| What did I add this month? | [Recently Added](Help/pic-recent-movies.png) |
| Which files did no service recognise? | [Unmatched](Help/pic-unmatched.png) |
| Which episodes have no rating? | [Missing Ratings](Help/pic-episode-gaps.png) |
| Is this copy HDR, and how large is it? | [Info → Technical Details](Help/pic-info.png) |
| What happened to a video I renamed? | [Check library drive](Help/pic-rename-question.png) |

## Install on Linux

KinoChest needs a 64-bit PC with Ubuntu 22.04, Linux Mint 21, Debian 12, a current Fedora or openSUSE, or anything newer. Look for the package of your system under **Assets** on the [Releases page](../../releases). Then open a terminal in the folder that you saved it to.

| System | Command |
| --- | --- |
| Ubuntu, Linux Mint, Debian | `sudo apt install ./KinoChest-1.1.4-Linux-x64.deb` |
| Fedora | `sudo dnf install ./KinoChest-1.1.4-Linux-x64.rpm` |
| openSUSE | `sudo zypper install --allow-unsigned-rpm ./KinoChest-1.1.4-Linux-x64.rpm` |

The package adds **KinoChest**, **KinoChest Help** and **Uninstall KinoChest** to the applications menu. Everyone who uses the computer can open KinoChest, and each person has settings, keys and libraries of their own.

Open **Settings**, enter your keys for [TMDB](https://www.themoviedb.org), [OMDb](https://www.omdbapi.com/apikey.aspx) and [TVDb](https://www.thetvdb.com/dashboard/account/apikey), and add a folder with **Library → Add Library…** on the menu bar. TMDB or OMDb is enough for movies. TVDb helps with television. Without any keys, KinoChest lists your videos by file name, and **Find Unmatched…** can still look them up on IMDb. **Help → KinoChest Help** explains how to get each key.

To update, install the newer package in the same way. Your settings, keys, catalogues and posters stay in place. The [user guide](Help/getting-started.html) has the commands that check or repair the installed files.

To uninstall, close KinoChest and choose **Uninstall KinoChest** in the applications menu. The [uninstaller](uninstaller/README.md) removes everything related to KinoChest: the application, its Help and its entries in the applications menu, settings and API keys, library catalogues and watched history, cached posters and other application data. Your movie and television files remain untouched. To keep your catalogues or keys, [back them up](REFERENCE.md#backups-and-pending-changes) in another folder first.

## Storage and privacy

KinoChest keeps its files in your home folder, where only you can open them.

| File or folder | What it holds |
| --- | --- |
| `~/.config/kinochest/settings.axn2` | Your libraries and preferences |
| `~/.config/kinochest/keys.axn2` | Your service keys, in plain text |
| `~/.local/share/kinochest/catalogue` | One readable catalogue per library, with matches and watched marks |
| `~/.local/share/kinochest/posters` | Downloaded covers |

KinoChest sends a service only what it needs to look a title up, such as a title taken from a file name, a release year, an episode number or a title ID. Each service receives its own key. Your video files stay on your drives, and **Find Unmatched…** compares IMDb’s lists on your computer without sending any file names.

Choose **Library → Export Catalogue…** to back up the open library. An export includes folder names and viewing history, so keep it private. To back up every library, close KinoChest and copy `~/.local/share/kinochest/catalogue`. The application guide shows [what a catalogue looks like](REFERENCE.md#how-data-is-stored) and how to [restore a backup](REFERENCE.md#backups-and-pending-changes).

## Source layout

```text
src/KinoChest/
  Core/         Scanning, title lookups, catalogues, settings, posters and file checks
  ViewModels/   Screen state, selections, background jobs and user actions
  Controls/     Shared buttons, fields, dialogs, tabs, ratings and colours
  MainWindow/   Slint window, page layouts, splash screen, event loop and prompts
  main.rs       Application entry point and startup checks
Help/           The offline guide, together with KCL_Help.html
uninstaller/    The uninstaller, a program of its own that the packages carry
packaging/      The packages, the menu entries and the script that builds them
tests/          Checks of the libraries, Help and the packages
```

[main.rs](src/KinoChest/main.rs) declares four Rust modules, one for each folder. The [core](src/KinoChest/Core/mod.rs) does the work on files, catalogues and services without using Slint. The [view models](src/KinoChest/ViewModels/mod.rs) keep the state behind each screen and pass slow work to the core. The [main window](src/KinoChest/MainWindow/mod.rs) opens the splash screen, runs the event loop and shows the prompts that appear outside the window. The [controls](src/KinoChest/Controls/common.slint) are shared by every page. The [application guide](REFERENCE.md#architecture) describes the files in each folder.

## Build from source

KinoChest uses Rust 2024 and [Slint](https://slint.dev/). Install stable Rust 1.96 or newer, a C compiler, pkg-config and the headers of OpenSSL and Fontconfig.

| System | Command |
| --- | --- |
| Ubuntu, Linux Mint, Debian | `sudo apt install build-essential pkg-config libssl-dev libfontconfig-dev` |
| Fedora | `sudo dnf install gcc pkgconf-pkg-config openssl-devel fontconfig-devel` |
| openSUSE | `sudo zypper install gcc pkg-config libopenssl-devel fontconfig-devel` |

Run these commands from the repository root.

```sh
cargo test --locked --all-targets
cargo build --release --locked
target/release/kinochest
```

Cargo downloads the [libraries](DEPENDENCIES.md) in the versions that `Cargo.lock` names. A build of your own uses the same settings and catalogues as an installed KinoChest. To keep them apart, set `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_CACHE_HOME` to other folders.

This script builds both packages and leaves them in `target/packages`. It also needs `rpmbuild`, which Ubuntu and Debian have in the package `rpm`. See the [packaging notes](packaging/README.md).

```sh
bash packaging/build.sh
```

## Guides and contributions

* [Screenshot gallery](docs/SCREENSHOTS.md) · [Application guide](REFERENCE.md) · [Linux checks](docs/LINUX-VERIFICATION.md)
* [Contributing](CONTRIBUTING.md) · [Version history](CHANGELOG.md) · [Dependencies](DEPENDENCIES.md) · [Packaging notes](packaging/README.md)

The illustrated [user guide](KCL_Help.html) opens in a web browser and works offline. After downloading the source, keep it beside the `Help` folder.

## Licence

KinoChest is free software under the [GNU General Public License, version 3 only](LICENSE) (`GPL-3.0-only`). Copyright © 2026 Michael Lauzon. Third-party components retain their own licences. See the [third-party notices](THIRD-PARTY-NOTICES.txt).

Movie and television information comes from [TMDB](https://www.themoviedb.org), [TVDb](https://www.thetvdb.com) and [OMDb](https://www.omdbapi.com). This product uses the TMDB API but is not endorsed or certified by TMDB. Information courtesy of IMDb ([https://www.imdb.com](https://www.imdb.com)). Used with permission.
