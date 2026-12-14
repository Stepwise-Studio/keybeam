<p align="center">
  <img src="packaging/keybeam.svg" width="96" alt="Keybeam icon">
</p>

<h1 align="center">Keybeam</h1>

<p align="center">
  Everything, one keystroke away.<br>
  No Python. No GTK. No Electron.
</p>

<p align="center">
  <a href="https://github.com/Stepwise-Studio/keybeam/releases/latest"><img src="https://img.shields.io/github/v/release/Stepwise-Studio/keybeam?label=Download" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-green" alt="MIT License"></a>
  <a href="https://keybeam.stepwise.studio"><img src="https://img.shields.io/badge/Website-keybeam.stepwise.studio-blue" alt="Website"></a>
</p>

![Keybeam launcher](docs/hero.png)

Press **Alt+Space** in any app and a small panel appears. Type to search your
apps and files, work out a sum, search the web, or reach a system action —
including toggling dark mode — without leaving the keyboard.

## Features

- **Every app, fuzzy matched** — from the `.desktop` files already on your system, with their real icons.
- **Your files, from the keyboard** — a home-folder index scanned once at startup, ready when you press the keys.
- **Maths where you type** — `2+3*4`, `200*10%`, `sqrt(16)`. Enter copies the result.
- **Web search in your browser** — any query goes to Google; `g `, `yt ` and `gh ` search Google, YouTube and GitHub.
- **Clipboard history** — the last five copies (text, links, images and screenshots), captured when the panel opens.
- **Emoji picker** — the full Unicode emoji set, with your most-used emoji floating to the first row.
- **System actions in the same list** — type `dark` to toggle dark mode. Sleep, lock, restart, shut down, Wi-Fi and Bluetooth toggles, screenshot, terminal and Settings are there too.
- **Instant repeat opens** — a small daemon stays resident with no window; Alt+Space shows and hides the panel it already owns.

The panel is translucent, so your desktop shows through around it. It does
not blur what is behind it — ordinary apps cannot do macOS-style backdrop
blur on GNOME/Wayland, so the frosted look is faked with transparency.

## Install

Ubuntu with GNOME is all you need. One command installs Keybeam (about
17 MB) and binds Alt+Space in GNOME settings:

```bash
curl -fsSL https://raw.githubusercontent.com/Stepwise-Studio/keybeam/main/packaging/install.sh | sh
```

After installing, press Alt+Space anywhere. Starting at login is optional:
the installer prints the one `systemctl --user` command for it, and the
daemon starts on first use either way.

### Build from source

Needs a Rust toolchain and the GPUI system libraries (`libxkbcommon-dev`,
`libwayland-dev`, `libx11-dev`, `libfontconfig-dev`, `libvulkan-dev`,
`libegl-dev`, `libgl-dev` on Debian/Ubuntu):

```bash
cargo build --release
./target/release/keybeam bind
```

`bind` sets Alt+Space as the GNOME shortcut that toggles the launcher.
Run `keybeam unbind` to remove it again.

## How it works

Wayland does not let ordinary apps grab global keys, so Alt+Space is a
GNOME custom keybinding that runs `keybeam toggle`. That talks to the
resident daemon over a Unix socket at `$XDG_RUNTIME_DIR/keybeam.sock`; the
daemon creates or removes the centred, borderless GPUI window. The app and
file index is built once on a worker thread at startup — drawing the list
only reads memory.

## Search folders

By default Keybeam searches your home folder, ranking shallower files
first so deep project and download trees do not flood the results. To
search only specific places, list them in
`~/.config/keybeam/folders.txt`, one folder per line (`#` comments
allowed, `~/` expands to your home folder):

```text
~/Documents
~/Projects
```

## Pasting emoji and text

Pressing Enter on an emoji, a calculator result, or a clipboard text
entry copies it and then tries to paste it straight into the field you
came from, using `wtype` or `ydotool` if either is available. The copy
always happens first, so Ctrl+V works everywhere as the fallback. On
a stock GNOME desktop none of the typing tools can work (Mutter
advertises no virtual-keyboard protocol, and apps like Ulauncher hit
the same wall), so when every paste attempt fails Keybeam shows a
one-time notification saying the text was copied and Ctrl+V will
paste it — the copy itself always lands.

Plain GNOME/Mutter currently advertises no virtual-keyboard protocol,
so direct paste cannot work there out of the box. On GNOME, the route
that works is the `ydotool` daemon, which types through the kernel's
uinput device:

```sh
sudo apt install ydotool
sudo usermod -aG input $USER   # then log out and back in
systemctl --user enable --now ydotool
```

Keybeam tries `wtype`, then `ydotool`, then `xdotool` (for XWayland
apps) whenever you press Enter or click an emoji or clipboard text
entry; whichever route your system supports takes over from there.

## Privacy

No account, no telemetry. The index lives in memory and the only runtime
file is the control socket. Only web searches leave the machine, and only
when you pick one.

## Status

Linux, for Ubuntu with GNOME on Wayland. Not yet included: unit and
currency conversion, ranking by recent or frequent use for apps, and an
optional GNOME Shell extension for true backdrop blur.

## Licence

MIT. See [LICENSE](LICENSE).
