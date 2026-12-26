#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-only
# Installs KinoChest's .deb, opens both programs on a virtual display and removes the package with the
# script that the uninstaller uses. This changes the whole computer, so it only runs where DISPOSABLE
# is yes.
#
# check-package.sh PACKAGE
set -euo pipefail
[ "${DISPOSABLE:-}" = yes ] || { echo "Set DISPOSABLE=yes on a computer that you can throw away." >&2; exit 2; }
package=$(realpath "$1")
fail() { echo "FAIL $*" >&2; exit 1; }

sudo apt-get install --yes "$package"
mapfile -t files < <(dpkg --listfiles kinochest)
[ "${#files[@]}" -gt 100 ] || fail "The package has only ${#files[@]} files."
# A computer can be set to leave out /usr/share/doc. KinoChest has to work without it.
changed=$(dpkg --verify kinochest | grep -v " /usr/share/doc/" || true)
[ -z "$changed" ] || fail "Installed files are not the ones in the package. $changed"
desktop-file-validate /usr/share/applications/io.github.axonnext.KinoChest*.desktop
echo "PASS installed"

home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
# Opens a program for a few seconds, with a home folder of its own.
open() {
    local status=0
    env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME HOME="$home" \
        xvfb-run --auto-servernum timeout 15 "$1" > "$home/output" 2>&1 || status=$?
    # timeout ends a program that is still open with this status.
    [ "$status" -eq 124 ] || { cat "$home/output" >&2; fail "$1 closed by itself ($status)."; }
}
open /usr/bin/kinochest
[ -s "$home/.config/kinochest/settings.axn2" ] || fail "KinoChest wrote no settings."
[ -e "$home/.local/share/kinochest/kinochest.lock" ] || fail "KinoChest did not open its library."
for folder in .config/kinochest .local/share/kinochest; do
    [ "$(stat --format %a "$home/$folder")" = 700 ] || fail "Others can open $folder."
done
# The Help entry of the applications menu, with a stand-in for the browser.
mkdir "$home/bin"
printf '#!/bin/sh\nprintf "%%s" "$1" > "%s/guide"\n' "$home" > "$home/bin/xdg-open"
chmod 755 "$home/bin/xdg-open"
env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME HOME="$home" PATH="$home/bin:$PATH" \
    kinochest --guide
guide=$(cat "$home/guide")
[ "$(basename "$guide")" = KCL_Help.html ] && [ -s "$(dirname "$guide")/Help/files.html" ] ||
    fail "KinoChest Help opened $guide."
open /usr/libexec/kinochest/uninstall
[ -s "$home/.config/kinochest/settings.axn2" ] || fail "The uninstaller did not wait for an answer."
echo "PASS opened"

sudo /usr/libexec/kinochest/remove-package
if dpkg --status kinochest > /dev/null 2>&1; then fail "The package is still there."; fi
for file in "${files[@]}"; do
    case $file in
        *[Kk]ino[Cc]hest*) [ ! -e "$file" ] || fail "$file is still there." ;;
    esac
done
echo "PASS removed"
