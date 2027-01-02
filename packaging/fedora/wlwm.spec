# Empaqueta lo ya compilado: se usa desde build.sh, que define wlwm_root, wlwm_bin y wlwm_version.

# Los programas ya vienen sin símbolos de depuración.
%global debug_package %{nil}

Name:           wlwm
Version:        %{wlwm_version}
Release:        1%{?dist}
Summary:        Lightweight Wayland desktop that looks like Windows 10 and 11
License:        GPL-3.0-or-later
URL:            https://github.com/braytac/wlwm

# Las bibliotecas enlazadas las agrega rpm. EGL, OpenGL ES y la de teclado de X11 se cargan al ejecutar.
Requires:       dbus-daemon
# La apariencia: tema de GTK, íconos, letra, lo que lleva los cambios a los programas y las descargas.
Requires:       adwaita-icon-theme
Requires:       adwaita-icon-theme-legacy
Requires:       copyq
Requires:       curl
Requires:       dconf
Requires:       glib2
Requires:       gvfs
Requires:       gvfs-afc
Requires:       gvfs-gphoto2
Requires:       gvfs-mtp
Requires:       gvfs-nfs
Requires:       gvfs-smb
Requires:       gsettings-desktop-schemas
# El complemento con el que Qt sigue el tema de GTK viene con Qt, pero no trae GTK.
Requires:       gtk3
Requires:       rsms-inter-fonts
Requires:       unzip
Requires:       libglvnd-egl
Requires:       libglvnd-gles
Requires:       lxtask
Requires:       mate-polkit
Requires:       polkit
Requires:       pam
Requires:       qt6-qtwayland
Requires:       libxkbcommon-x11
Recommends:     desktop-file-utils
Recommends:     foot
Recommends:     fuse3
Recommends:     mesa-dri-drivers
Recommends:     NetworkManager
Recommends:     pipewire-pulseaudio
Recommends:     qt5-qtwayland
Recommends:     upower
Recommends:     xdg-desktop-portal-gtk
Recommends:     xdg-desktop-portal-wlr
Recommends:     xcb-util-cursor
Recommends:     xdg-user-dirs
Recommends:     xorg-x11-server-Xwayland
Suggests:       accountsservice
Suggests:       bluez
Suggests:       greetd
Suggests:       pcmanfm
Suggests:       sassc

%description
wlwm is a Wayland compositor with its own taskbar, start menu, desktop,
notifications, screen locker, screenshot tool and control panel. Choose
"wlwm" on the login screen to start it. It does not change the desktops
that are already installed.

%install
# Las reglas de PAM de Arch usan system-auth, que en Fedora se llama igual.
%{wlwm_root}/packaging/install.sh %{buildroot} arch %{wlwm_bin}
install -Dm644 %{wlwm_root}/LICENSE %{buildroot}%{_licensedir}/%{name}/LICENSE

%files
%license %{_licensedir}/%{name}
%doc %{_docdir}/%{name}
%config(noreplace) %{_sysconfdir}/pam.d/wlwm-lock
%config(noreplace) %{_sysconfdir}/xdg/autostart/wlwm-copyq.desktop
%dir %{_sysconfdir}/xdg/xdg-desktop-portal-wlr
%config(noreplace) %{_sysconfdir}/xdg/xdg-desktop-portal-wlr/wlwm
%{_bindir}/wlwm
%{_bindir}/wlwm-*
%{_bindir}/wlwmctl
%{_datadir}/applications/wlwm-control.desktop
%{_datadir}/icons/wlwm-win10
%{_datadir}/themes/wlwm-dark
%{_datadir}/wayland-sessions/wlwm.desktop
%{_datadir}/wlwm
%dir %{_datadir}/xdg-desktop-portal
%{_datadir}/xdg-desktop-portal/wlwm-portals.conf
%{_prefix}/lib/systemd/user/wlwm-session.target
%{_prefix}/lib/wlwm
%{_datadir}/polkit-1/actions/io.github.braytac.wlwm.policy
