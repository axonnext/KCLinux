# KinoChest packages

[Project overview](../README.md) · [Uninstaller](../uninstaller/README.md) · [Linux checks](../docs/LINUX-VERIFICATION.md)

`bash packaging/build.sh` builds KinoChest and its uninstaller and packs them twice, with the same files:

* `target/packages/KinoChest-1.1.4-Linux-x64.deb` for Ubuntu, Linux Mint and Debian
* `target/packages/KinoChest-1.1.4-Linux-x64.rpm` for Fedora and openSUSE

It ends with the SHA-256 digest of each. Besides the [build tools](../README.md#build-from-source) it needs `dpkg-deb` and `rpmbuild`. On Ubuntu and Debian, install the package `rpm`.

## Which systems the packages run on

The programs need glibc 2.35 or newer, so the packages run on Ubuntu 22.04, Debian 12, openSUSE Leap 15.6 and anything newer. The script reads the version from the finished programs and writes it into the .deb. The .rpm lists what it needs by itself. Programs built on a newer system can need a newer glibc. The [workflow](../.github/workflows/linux.yml) builds on Ubuntu 24.04 and checks that 2.35 is still enough.

Both packages ask for OpenSSL 3, Fontconfig, the libraries of X11, Wayland and OpenGL, `xdg-utils`, a file dialog (a desktop portal or `zenity`) and `pkexec`. They recommend `zenity` beside a portal, because an installed portal does not start on every desktop. XFCE 4.20 with portal 1.22 is an example. [Dependencies](../DEPENDENCIES.md#libraries-of-the-system) says what each is for.

## What they install

| Path | What it is |
|---|---|
| `/usr/bin/kinochest` | KinoChest |
| `/usr/libexec/kinochest/uninstall` | The [uninstaller](../uninstaller/README.md) |
| `/usr/libexec/kinochest/remove-package` | Removes the package once an administrator has allowed it |
| `/usr/share/applications` | The menu entries **KinoChest**, **KinoChest Help** and **Uninstall KinoChest** |
| `/usr/share/icons/hicolor` | The icon, from 16 to 256 pixels |
| `/usr/share/metainfo` | The description that software managers show |
| `/usr/share/polkit-1/actions` | What the desktop says when it asks for the password |
| `/usr/share/kinochest` | The region codes |
| `/usr/share/doc/kinochest` | The offline Help, the licences and the changelog |

The guide is in `/usr/share/doc` because Firefox on Ubuntu is a snap, which can read that folder but not the others in `/usr/share`. A computer can also be set to leave the folder out. **KinoChest Help** in the applications menu therefore starts `kinochest --guide`, which opens the installed guide if it is complete and otherwise a copy of the one in the program.

The packages run no scripts of their own when they are installed or removed. They never touch anything in a home folder.

## Checking a package

```sh
dpkg-deb --info target/packages/KinoChest-1.1.4-Linux-x64.deb
dpkg-deb --contents target/packages/KinoChest-1.1.4-Linux-x64.deb
rpm --query --package --requires --list target/packages/KinoChest-1.1.4-Linux-x64.rpm
```

The packages are not signed. `zypper` asks about that, so the installation command for openSUSE allows it.
