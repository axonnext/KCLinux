# KinoChest 1.1.4 on Linux

[Project overview](../README.md) · [Uninstaller](../uninstaller/README.md) · [Packaging notes](../packaging/README.md)

Install the package on a disposable system and open KinoChest from the applications menu. Run the source checks below from a separate checkout of the same version.

These are verification instructions. The tests do not verify the applications menu, the password question, the file dialogs, the Trash of your desktop or the default player. Record each check separately. Use a virtual machine with a restore point, copies of a few videos and invented file names.

## Run the source checks

Open a terminal in the repository root of a fresh checkout, with the [build tools](../README.md#build-from-source) installed.

```sh
cargo test --locked --all-targets
bash packaging/build.sh
```

The tests use made-up files in the temporary folder and a local server in place of the information services. They need no service keys and no desktop, and they leave an installed copy of KinoChest alone.

## Check the package

1. **First installation.** Install the package with the [command for the system](../README.md#install-on-linux). Do this at least once on Ubuntu 22.04 or Debian 12, on Fedora and on openSUSE.
2. **What it installs.** Look for **KinoChest**, **KinoChest Help** and **Uninstall KinoChest** in the applications menu, each with the KinoChest icon. Open each one. The panel or dock has to show the same icon while a window is open.
3. **First launch.** Open KinoChest and change a setting. Check that `~/.config/kinochest` and `~/.local/share/kinochest` belong to you and that nobody else can open them. Sign in as another user, open KinoChest there and confirm that it starts with no library.
4. **X11 and Wayland.** Open KinoChest in a session of each kind.
5. **Repair.** Delete a page from `/usr/share/doc/kinochest/Help`, check the package and repair it with the [commands in the guide](../Help/getting-started.html). Settings, keys, catalogues and posters have to survive.
6. **Update.** Install the previous release, add a library and install this package. Confirm that the library, matches and watched marks are still there.

## Check the uninstaller

1. **Open app.** Leave KinoChest open and choose **Uninstall KinoChest**. It has to ask you to close KinoChest and remove nothing until you do.
2. **Cancelled password.** Close the question for the password. The uninstaller has to say that KinoChest was not removed, and KinoChest has to open as before.
3. **Video in the folder.** Put a test video in `~/.local/share/kinochest`. Confirm that the uninstaller names it and removes nothing until you have moved it.
4. **Removal.** Read the list of folders and choose **Uninstall**. Afterwards check that the three entries in the applications menu, `/usr/bin/kinochest` and the folders are gone, and that the package manager no longer lists `kinochest`. Compare the videos in your test library with the originals.
5. **Once more.** Install KinoChest again. Confirm that it starts with an empty library.

## Check a library

1. **Add a library.** Choose **Library → Add Library…** and select a folder with movies, two seasons of a show, a sample and a file that is not a video. Compare the counts and the total size in the **Scan** window with the folder before you choose **Scan**.
2. **Keys.** Enter a key on the **Keys** tab of **Settings** and save it. Check that the library is looked up straight away. Enter a wrong key and confirm that the message names the service and never shows the key.
3. **Play.** Play a movie and an episode. Confirm that each opens in the default player for its kind of file and is marked as watched. Close KinoChest while the player is open. The player has to stay open. Remove the default player and confirm that **Play** says so and marks nothing. KDE has to ask which program to use. Leave its window open for half a minute. KinoChest has to say that the mark stays as it is.
4. **Moves and renames.** Rename a watched movie and move a whole show to another folder while KinoChest is open. Read **Check library drive**, choose **Continue** and confirm that matches, ratings and watched marks came along. Repeat with KinoChest closed.
5. **Drives.** Repeat the last step on a USB stick with FAT or exFAT, on an NTFS drive and on a network share. Unplug the stick while its library is open. KinoChest has to keep the catalogue. Plug it in again and check that the titles return.
6. **Another computer.** Open a library on a NAS. On another computer, rename a movie, move a show and delete a video. KinoChest has to rescan by itself, usually within 15 seconds. Then do the same in the file manager of the NAS, which can take a few minutes. Take the NAS off the network for a minute. KinoChest has to keep the catalogue.
7. **Delete.** Delete a movie that has a folder of its own, a movie in a shared folder and a whole show, on the drive with your home folder and on a USB stick. Compare the question, including the number of other files in the folder, with what your file manager shows under **Trash**. Restore the files there and rescan. Try it on a share that is mounted read-only. The question has to say that there is no Trash, the file has to stay, and the message has to say why.
8. **Export and import.** Export a catalogue to the home folder, to a network share and to a USB stick. Each has to finish without a warning. Mark another video as watched and import an export. KinoChest has to ask before it clears the mark. Choose **Cancel**, then import again and choose **OK**. Check the report of matched and skipped videos.
9. **Whole show.** Open a show, choose **Fix Series Match…** under its poster and pick another show. The title, years, plot, poster, genre and link have to change on the page. Change it back.

## Check the window and Help

1. **Display scaling.** Check the window at 100%, 125% and 150% scaling, in both appearances and both sizes, on the shelves and in List view. Move it between two monitors with different scaling.
2. **Long names.** Use a long folder name, a title with accents and a title in another alphabet. Confirm that nothing is cut off without a way to read it in full.
3. **Menu bar.** Open **Library**, move along to **Help** and back, then click **Settings** once. The Settings window has to open straight away. Do the same with **F10** and the arrow keys. Check the menu bar in both appearances.
4. **Keyboard.** Go through the window with **Tab** and watch the outline. Paste a key in **Settings** with **Ctrl+V** and save it with **Enter**. Open a cover with **Enter** and its menu with **Shift+F10**, open **Fix Match…** and leave each page with **Esc**. [Mouse and Keyboard](../Help/keyboard.html) lists the keys.
5. **Offline Help.** Disconnect from the network. Choose **Help → KinoChest Help**, and **KinoChest Help** in the applications menu. Do this with Firefox on Ubuntu too, which is a snap and can only read some folders. Follow a link to a page with a picture and enlarge it.
6. **About.** Choose **Help → About KinoChest**. Check the version, the credits and **Read GPLv3**.

Record the app version, the distribution and its version, the desktop, X11 or Wayland, the expected and observed results and any exact message. Mark checks you haven’t run as pending. Restore the snapshot after testing.
