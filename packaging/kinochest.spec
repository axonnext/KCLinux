# build.sh says where the FILES of the package are, and which RELEASE of KinoChest they are.
Name:           kinochest
Version:        %{RELEASE}
Release:        1
Summary:        Catalogue of your movies and television shows
License:        GPL-3.0-only
Vendor:         Michael Lauzon

# The programs are built and stripped already.
%global debug_package %{nil}
%global _build_id_links none
%global __strip /bin/true
%global __brp_mangle_shebangs %{nil}
%global _binary_payload w19.zstdio
# The C library before 2.39 has everything that KinoChest cannot do without.
%global __requires_exclude ^libc\\.so\\.6\\(GLIBC_2\\.39\\)

# KinoChest opens these when it starts, on X11 or on Wayland.
Requires:       libX11.so.6()(64bit)
Requires:       libX11-xcb.so.1()(64bit)
Requires:       libXcursor.so.1()(64bit)
Requires:       libXi.so.6()(64bit)
Requires:       libxkbcommon.so.0()(64bit)
Requires:       libxkbcommon-x11.so.0()(64bit)
Requires:       libwayland-client.so.0()(64bit)
Requires:       libwayland-egl.so.1()(64bit)
Requires:       libEGL.so.1()(64bit)
Requires:       libGL.so.1()(64bit)
Requires:       libdbus-1.so.3()(64bit)
Requires:       ca-certificates
Requires:       xdg-utils
Requires:       (xdg-desktop-portal or zenity)
# A portal that is installed does not start on every desktop.
Recommends:     zenity
Requires:       /usr/bin/pkexec

%description
KinoChest reads the folders that hold your movies and television shows and gives
you shelves of covers. Open a movie to see its plot, ratings and technical
details. Open a show to see its seasons and what you have watched so far. Play
opens the file in the player you already use.

Your videos stay where they are. KinoChest keeps a separate catalogue for each
library, in text you can read.

%install
cp -a %{FILES}/. %{buildroot}/

%files
%defattr(-,root,root,-)
/usr/bin/kinochest
/usr/libexec/kinochest
/usr/share/applications/io.github.axonnext.KinoChest*.desktop
/usr/share/doc/kinochest
/usr/share/icons/hicolor/*/apps/io.github.axonnext.KinoChest.png
/usr/share/kinochest
/usr/share/metainfo/io.github.axonnext.KinoChest.metainfo.xml
/usr/share/polkit-1/actions/io.github.axonnext.KinoChest.policy
