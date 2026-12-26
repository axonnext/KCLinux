# KinoChest Uninstaller 1.1.4

[Project overview](../README.md) · [Packaging notes](../packaging/README.md) · [Linux checks](../docs/LINUX-VERIFICATION.md)

The uninstaller is a program of its own. The packages carry it and install it with KinoChest. It removes everything related to KinoChest.

## Uninstall KinoChest

Close KinoChest and choose **Uninstall KinoChest** in the applications menu. The window lists the folders that will be deleted. Choose **Uninstall** and enter an administrator’s password when your desktop asks for it.

## What it removes

| Removed | Where it is |
|---|---|
| The application, its Help and its entries in the applications menu | The package `kinochest` |
| Settings and API keys | `~/.config/kinochest` |
| Library catalogues and watched history | `~/.local/share/kinochest/catalogue` |
| Cached posters and other application data | The rest of `~/.local/share/kinochest`, and `~/.cache/kinochest` |
| Copies of the menu entries | KinoChest’s entries in `~/.local/share/applications`, `~/.config/autostart` and the Desktop folder |

This cannot be undone. To keep your catalogues, settings or keys, [back them up](../REFERENCE.md#backups-and-pending-changes) in another folder first. If your system sets `XDG_CONFIG_HOME`, `XDG_DATA_HOME` or `XDG_CACHE_HOME`, KinoChest’s folders are there instead.

Your movie and television files remain untouched. They normally sit in folders of their own. If the uninstaller finds one in KinoChest’s folders, it names the file and stops until you have moved it. It uses KinoChest’s own list of [video files](../src/KinoChest/Core/video_files.rs).

If you have replaced one of KinoChest’s folders with a link to a folder elsewhere, the uninstaller deletes the link and KinoChest’s own files in that folder. It leaves everything else there.

Other people who use the computer keep their own settings and catalogues in their home folders. To remove only the application, remove the package `kinochest` with your software manager.

## In what order

The uninstaller first checks that KinoChest is closed, that it may delete every folder and that there is no video in them. It then removes the package, and after that your files. If you close the question for the password or the package manager stops, nothing has been removed. The window says why.

## Source

| File | What it does |
|---|---|
| [main.rs](main.rs) | Opens the window and runs the steps in their order |
| [window.slint](window.slint) | The window |
| [removal.rs](removal.rs) | Finds and deletes KinoChest’s files, with tests |
| [package.rs](package.rs) | Has the package removed |
| [remove-package](../packaging/remove-package) | The script that runs as an administrator. It takes no argument and only removes the package that it belongs to. |

The uninstaller compiles two files of KinoChest’s own source, so that both programs agree: [folders.rs](../src/KinoChest/Core/folders.rs) and [video_files.rs](../src/KinoChest/Core/video_files.rs).
