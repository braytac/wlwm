# wlwm

**English** | [Español](README_es.md)

A lightweight Wayland desktop environment, written in Rust, that looks like Windows 10, 11, 7 or XP.

**Status: all nine phases are finished.** It is a complete desktop: window manager, taskbar, Start menu,
flyouts, notifications, lock screen, screenshots and Control Panel. It can look like Windows 10, 11, 7 or XP,
while the Control Panel always looks like the one in Windows XP, inside the windows of the chosen look. Choose it on the login screen, or try it inside
a window. What is still missing is listed in the [roadmap](ROADMAP.md) (in Spanish).

## Screenshots

Click a screenshot to see it at full size.

| Windows 10 | Windows 11 |
|---|---|
| [![wlwm looking like Windows 10](docs/screenshots/windows-10.jpg)](docs/screenshots/windows-10.jpg?raw=true) | [![wlwm looking like Windows 11](docs/screenshots/windows-11.jpg)](docs/screenshots/windows-11.jpg?raw=true) |
| **Windows 7** | **Windows XP** |
| [![wlwm looking like Windows 7](docs/screenshots/windows-7.jpg)](docs/screenshots/windows-7.jpg?raw=true) | [![wlwm looking like Windows XP](docs/screenshots/windows-xp.jpg)](docs/screenshots/windows-xp.jpg?raw=true) |

## Installation

Each [release](https://github.com/braytac/wlwm/releases) has packages for x86_64 and ARM64. Your existing desktops are
left untouched.

| Distribution | File | Install | Remove |
|---|---|---|---|
| Debian 13, Ubuntu 24.04 and later | `.deb` | `sudo apt install ./wlwm_*.deb` | `sudo apt purge wlwm` |
| Fedora 44 and later | `.rpm` | `sudo dnf install ./wlwm-*.rpm` | `sudo dnf remove wlwm` |
| Arch | `wlwm-bin-*.src.tar.gz` (AUR recipe) | extract it and run `makepkg -si` inside | `sudo pacman -Rns wlwm-bin` |
| others with glibc 2.39 or later | `.tar.zst` | extract it and run `sudo ./install.sh` inside | `sudo /usr/share/wlwm/install.sh remove` |

Download only the file for your architecture. On Debian and Ubuntu, GDebi also installs the `.deb` with its
dependencies; `dpkg -i` does not download them. `install.sh` says which libraries are missing, if any.

### Building it

You need Rust 1.91 or later.

**Debian, Ubuntu and derivatives**

```sh
sudo apt install pkg-config libxkbcommon-dev libegl-dev libgbm-dev libinput-dev libseat-dev libudev-dev libpam0g-dev
cargo build --release --workspace
packaging/debian/build.sh
sudo apt install ./target/wlwm_*.deb      # to remove it: sudo apt purge wlwm
```

**Fedora and derivatives**

```sh
sudo dnf install cargo gcc rpm-build libglvnd-devel libinput-devel libseat-devel libxkbcommon-devel mesa-libgbm-devel pam-devel systemd-devel
cargo build --release --workspace
packaging/fedora/build.sh
sudo dnf install ./target/wlwm-*.rpm # to remove it: sudo dnf remove wlwm
```

**Arch and derivatives**

```sh
cd packaging/arch && makepkg -si          # to remove it: sudo pacman -Rns wlwm
```

Then choose the "wlwm" session on the login screen. With greetd, the command is `wlwm-session`. It runs with
systemd, or without it using elogind or seatd. Messages are logged to `~/.local/state/wlwm/session.log`.

**First sign-in.** wlwm starts as Windows 10 in dark mode. In the background it downloads the Windows 10 icons,
window theme, cursor, font and wallpaper, from their own projects to your home folder, and then the icons and wallpapers
of the other looks. What is done is noted in `[setup]` in `config.toml`; set a line back to 0 to download it again. If a
package is missing, a dialog names it.

**Themes.** The Windows 11 window theme is not downloaded by itself: run `wlwm-themes win11`, which needs `sassc`.

**Wallpapers.** Each look has its own default wallpaper, downloaded with `curl` the first time it is needed. To use
others, copy [`wallpapers.toml`](data/wallpapers.toml) to `~/.config/wlwm/` and change the addresses; it is applied when
you save. The wallpaper you pick in Control Panel → Display wins over these.

Volume, network, battery and Bluetooth need PulseAudio or `pipewire-pulse`, NetworkManager, UPower and BlueZ.
If one of them is missing, its indicator is not shown. Changing the time or the account uses timedate1 and
AccountsService.

What you copy is kept in CopyQ, next to the clock. To stop it from starting, turn it off in the startup programs of
the Control Panel.

Screen sharing uses `xdg-desktop-portal-wlr`. Input methods, such as fcitx5 or IBus, work in the text fields of
applications, not yet in wlwm's own.

## In a window

Running `wlwm-session` from a terminal inside another desktop, X11 or Wayland, opens wlwm in a window. Closing it ends
wlwm. Power off, restart and suspend from that window act on the real computer. With the `.tar.zst`, X11 also needs
`libxkbcommon-x11`, which `install.sh` does not detect.

## X11 applications

Programs that only speak X11, such as VirtualBox, need Xwayland. Without it they do not open, and some crash without
a message. The packages recommend it without requiring it; if it was not installed:

| Distribution | Install |
|---|---|
| Debian, Ubuntu | `sudo apt install xwayland` |
| Fedora | `sudo dnf install xorg-x11-server-Xwayland` |
| Arch | `sudo pacman -S xorg-xwayland` |

Then log in again: wlwm looks for it at startup and sets `DISPLAY` by itself. Without Xwayland everything else works
the same. X11 windows get wlwm's frame, snap and maximize like any other, and share the clipboard.

- On scaled monitors they look enlarged and somewhat blurry.
- You cannot drag and drop between an X11 program and a Wayland one.
- If Xwayland crashes, its programs are lost and it only comes back in the next session.

Supported since 0.2.1.

## Trying it without installing

Run it inside your current desktop. If your session is X11, also install `libxkbcommon-x11-0`.

```sh
cargo build --release --workspace
PATH="$PWD/target/release:$PWD/tools:$PATH" XDG_DATA_DIRS="$PWD/data:$PWD:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}" wlwm-session
```

The lock screen needs the PAM rules, which the package installs.

## Usage

- Desktop icons can be dragged and keep their place; “Sort by name” rearranges them. When they do not fit, the wheel
  shows the rest. Right click or F2, Delete and Ctrl+C, Ctrl+X and Ctrl+V rename, move to trash, copy, cut and paste.
- Craft apps (PhotoCraft and the rest) downloaded as AppImage into `~/Applications`, by ArtCraft Launcher or by hand,
  open their files with a double click, without root. A program already installed for a type keeps it.
- The first session also downloads ArtCraft Launcher as an AppImage into `~/Applications`. It is pinned to the Start
  menu, and so are WordCraft, GridCraft and PhotoCraft once installed, with the Word, Excel and Photoshop icons of the
  Windows looks. Unpinned ones do not come back.
- Right click a program in the Start menu, “Send to desktop”, to put a shortcut there.
- Right click the desktop, “New shortcut…”, to create one to an installed program, or to a program, file, folder or
  address that you type. Program shortcuts accept arguments, a start folder, an icon and a terminal.
- Right click a shortcut, “Properties”, to change any of that. Clear the icon and wlwm picks one for the target.
- The Trash is on the desktop: drop files on it, open it to restore or delete them, or empty it from its right-click
  menu. Right click, “Desktop icons…”, chooses which ones show (Trash, Home, Computer, Control Panel) or hides them
  all. It is also in Control Panel, “Display”, “Desktop” tab.
- Drag a title bar to move the window; drag it to an edge or corner of the screen to snap it.
- Double-click the title bar to maximize; right-click it to open the system menu, which can also keep the window
  always on top.
- On the taskbar, click to open, focus or minimize; middle-click to open another window; scroll to cycle through the
  windows of a group; drag to reorder and right-click to pin.
- Icons from other programs start out behind the arrow next to the clock; drag them to the taskbar to keep them
  visible.
- Hover over the maximize button to see the snap layouts, with the Windows 11 skin.
- In the Start menu, type to search. Windows 10 tiles can be dragged and resized with a right-click, and clicking a
  group's name changes it. Drag the menu's edge to resize it.
- "All programs" groups them by category. To see them in a single list: Control Panel, "Taskbar and Start Menu",
  "Start menu" tab.
- The Start menu does not show newly installed programs or recent files. That same tab turns them on, and "Clear list"
  forgets the recent files, in other programs too.
- To install or update programs: Control Panel, "Add or Remove Programs", "Add or Update Programs". It searches the
  repositories already set up in the distribution, with apt, dnf or pacman. The list is refreshed when it is more than
  an hour old, without a password. On Arch, updates are applied all together.
- To uninstall one or several: "Remove Programs", in the same place. It uses the package manager that installed them
  (apt, pacman, dnf, yum or zypper). Flatpak, Snap and AppImage programs can't be removed from there.
- Click a column title to sort either list. “Remove programs” also shows how much space each one takes.
- Adding or updating shows first everything that will change. When removing, if other packages depend on your choice,
  you are told how many and "Details" lists them; otherwise nothing is asked. `mate-polkit`, which the packages install and wlwm opens at log in,
  asks for the password. Turn it off or choose another one in “Startup Programs”, “Password” tab.
- systemd services: Control Panel, "Performance and Maintenance", "Services", only where there is `systemctl`. It lists,
  creates, edits, starts, enables and masks the units of the system and of the user. Changing those of the system needs
  the password once, with "Unlock", until the window closes.
- The task manager is [lxtask](https://github.com/lxde/lxtask). Use another one with `task_manager` in `[programs]`. If
  wlwm runs in a window or a virtual machine, the other system may keep Ctrl+Alt+Del: use Ctrl+Shift+Esc.

| Shortcut | Action |
|---|---|
| Super | Start menu |
| Super+1 to 9 | open or toggle a taskbar program |
| Super+Tab | Task View |
| Super+R | Run |
| Super+X | administration menu |
| Ctrl+Alt+Del, Ctrl+Shift+Esc | task manager |
| Alt+F4 | close |
| Alt+Space | system menu |
| Alt+Tab, Alt+Shift+Tab | switch windows, with thumbnails |
| Alt+left-drag, Alt+right-drag | move and resize a window from any point |
| Super+arrows | snap, maximize, restore, minimize |
| Super+Z | snap layouts, with the Windows 11 skin |
| Super+Shift+← → | move to another monitor |
| Super+D | show the desktop |
| Super+Ctrl+D, Super+Ctrl+F4 | create and close a virtual desktop |
| Super+Ctrl+← → | switch virtual desktops |
| Super+L | lock |
| Print Screen, Super+Shift+S | capture the screen or an area |
| Super+E | open pcmanfm |
| Super+Space | switch the keyboard layout |
| volume and brightness keys | adjust them, with an on-screen indicator |

`wlwmctl` controls wlwm from a terminal: `wlwmctl --help`.

The look, the icon and GTK themes, the wallpaper, the taskbar, the keyboard, the mouse, the monitors (resolution,
scale and rotation) and power (turning the screen off, suspending, power button and lid) are changed in the Control
Panel, without closing anything. Everything is saved in
`~/.config/wlwm/config.toml`, along with the shortcuts, which are edited there. The file is optional and is applied
when you save it; see the [example](docs/config.example.toml) (comments in Spanish).

GTK and Qt applications change icons, colors and font along with the look, including the ones already open. For Qt,
the session sets `QT_QPA_PLATFORMTHEME=gtk3`; if you already have it set, for example to use `qt6ct`, it is kept and
Qt applications follow that tool instead. Qt 5 applications need its GTK plugin (on Debian and Ubuntu,
`qt5-gtk-platformtheme`, which the package recommends).
With the icons of the Windows looks, `pcmanfm-qt`, Thunar and Dolphin are shown with the same icon as `pcmanfm`,
and CopyQ is shown in the tray with the paste icon.
Inside its window, Dolphin draws its own icons (Breeze).

The screen is drawn by the GPU if there is one, and by the processor otherwise. To choose, use Display →
Acceleration in the Control Panel, `render = "cpu"` in the file, or `wlwm-session --render cpu`, which helps if
nothing shows up when using the GPU. This is the only setting that requires logging in again. `wlwmctl render` shows
which one is drawing.

## Development

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

The tests run without a display and need `dbus-daemon` and `curl`. The ones that compare
images need Inter and Noto Sans (packages `fonts-inter` and `fonts-noto-core`), and fail if DejaVu Sans Condensed is
installed: button widths depend on the font. The X11 ones need `Xwayland`,
and are skipped without it.

The documentation is in Spanish:

- [Research](docs/research.md)
- [Architecture](docs/architecture.md)
- [Visual references](docs/visual-reference.md)
- [Skins](docs/skins.md)
- [Graphic assets](ASSETS.md)
- [Decisions](docs/adr/)

**Publishing a release.** With the version set in `Cargo.toml` and `packaging/arch/PKGBUILD`, create the `vX.Y.Z` tag
on `main`. GitHub compiles, builds the `.deb`, `.rpm` and `.tar.zst` packages for x86_64 and ARM64 and the AUR
recipe, tests them and creates the release. The AUR recipe is then uploaded by hand: `PKGBUILD`, `.SRCINFO` and `wlwm.install`.

Licensed under GPL-3.0-or-later. Independent project, not affiliated with Microsoft.
