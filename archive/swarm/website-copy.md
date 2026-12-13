# spotlight — website copy (draft)

Status: copy only. Not built, not published. Working name is lowercase
`spotlight`; the final name is still to be decided. Every `[PLACEHOLDER]`
must be replaced before anything goes live.

## Voice matched from OpenDialogue

Taken from `neverland-meetings/README.md` and `neverland-meetings/docs/index.html`
(hero, feature tiles, privacy/install block, FAQ, and footer):

- Headline is two short lines, the second in muted grey, ended with a full stop.
- Subhead is one or two plain sentences. It names what the app does, then says
  what it does not do: "No cloud, no accounts."
- Section headings are short declarative sentences: "Built for the whole
  workflow.", "Nothing leaves your machine.", "Before you install."
- Feature tiles are numbered 01, 02, 03… Each has a one-sentence heading and
  one or two concrete sentences underneath. No vague adjectives.
- Prices, sizes and counts are stated plainly where they are known.
- The install block is one terminal command, with a manual alternative linked.
- FAQ questions sound like a person asking: "What do I need to get started?"
  Answers run two to four sentences and explain jargon in place.
- Anything not built yet is said out loud, in a Status line or an FAQ entry.
  OpenDialogue says "Linux today" rather than implying other platforms.

Product facts below come only from `spotlight-ubuntu/README.md` and
`spotlight-ubuntu/docs/visual-spec.md`. Anything in their "Next steps" list is
described as not built yet.

---

## Nav

- Brand: `spotlight`
- Links: Features · How it works · Install · GitHub `[GITHUB_URL]`
- Primary button: Download `[DOWNLOAD_URL]`

## Hero

### Option A — recommended

Headline:

> Everything,
> one keystroke away.

Subhead:

> Press Alt+Space and search your apps, files, maths and system actions from
> one small panel on your Ubuntu desktop. Built in Rust. No Python, no GTK,
> no Electron.

CTAs: **Download for Linux** `[DOWNLOAD_URL]` · **Star on GitHub** `[GITHUB_URL]`

Below the CTAs, product shot: `[SCREENSHOT — the launcher open over a
desktop, centred panel, one result selected]`

### Option B

Headline:

> Type less.
> Find it faster.

Subhead:

> One panel for launching apps, opening files, doing sums and reaching system
> actions. Press Alt+Space, type, press Enter.

CTAs: same as Option A.

### Option C

Headline:

> A launcher
> that stays out of the way.

Subhead:

> spotlight sits quietly in the background until you press Alt+Space. Then it
> searches your apps and home-folder files, and gets out of your way again.

CTAs: same as Option A.

## Features

Section heading: **Built for the whole desktop.**

Lead line: Everything you reach for during the day, in one panel: open an app,
find a file, work out a sum, search the web, change a system setting. Press
Alt+Space and type.

### 01 — Open any app, without hunting for it.

Apps come from the `.desktop` files already on your system, fuzzy matched as
you type. Type the first letters, press Enter, and the app opens.

### 02 — Your files, from the keyboard.

Files come from an index of your home folder, scanned once when spotlight
starts. They are there when you press Alt+Space, not fetched while you wait.

### 03 — Maths, answered where you type.

Type an expression such as `2+3*4`, `200*10%` or `sqrt(16)` and the answer is
in the list. Press Enter to copy the result.

### 04 — Search the web, without opening a tab first.

Any query can be sent to Google. Prefixes narrow it down: `g ` for Google,
`yt ` for YouTube, `gh ` for GitHub.

### 05 — System actions, without leaving the panel.

Sleep, lock, shut down, restart and log out are in the same list as your apps.
So are toggles for Wi-Fi and Bluetooth, a screenshot, a terminal, Settings —
and dark mode. Type `dark` and Enter to toggle it.

### 06 — Keyboard first. Mouse if you want it.

Up and Down move through the results, Enter opens the selected one, and Esc
closes the panel. Clicking and hovering work too, for the times your hand is
already on the mouse.

---

## How it works

Section heading: **One daemon, always ready.**

Lead line: spotlight is not an app you keep open. It is a small background
process that puts one panel on your screen when you ask for it, and takes it
away again when you are done.

### 01 — A daemon stays running, with no window.

One background process stays alive and shows nothing. When you press
Alt+Space, it creates the launcher window. When you close it, the window goes
away and the process waits for the next press. Because the process is already
running, repeat opens are fast.

### 02 — Alt+Space comes from GNOME, not from a grabbed key.

Wayland does not let ordinary apps grab global keys, so Alt+Space is bound
through GNOME's custom keybindings (`spotlight bind`). Pressing it runs
`spotlight toggle`, which talks to the waiting daemon over a Unix socket at
`$XDG_RUNTIME_DIR/spotlight.sock` and asks it to show or hide the panel.

### 03 — The panel is a GPUI window, drawn in Rust.

The panel is a centred, borderless GPUI window — the same Rust stack as the
`files` and OpenDialogue apps. The app and file index is built once, on a
worker thread, when spotlight starts. Drawing the list only reads memory.

Honest note for this section, in small text under step 03:

> About the look. The panel is translucent, so your desktop shows through
> around it. It does not blur what is behind it: ordinary apps cannot do
> macOS-style backdrop blur on GNOME/Wayland, so the frosted look is faked
> with transparency. A small GNOME Shell extension that blurs this window
> could be added later. It is not part of spotlight today.

## Install

Section heading: **Install it, then press Alt+Space.**

Body copy:

Ubuntu is all you need. `[INSTALL_COMMAND]` installs spotlight and binds
Alt+Space in GNOME settings, so the launcher is one keypress away from the
moment it finishes. The download itself is `[DOWNLOAD_SIZE]`.

Terminal block (placeholder — replace before publishing):

```text
$ curl -fsSL [INSTALL_SCRIPT_URL] | sh
```

After installing, press Alt+Space in any app. Prefer a manual install, a
release tarball, or building from source? See `[MANUAL_INSTALL]` and
`[RELEASES_URL]`. Current version: `[VERSION]`.

Prefer to build it yourself? Clone `[SOURCE_URL]`, then:

```bash
cargo build --release
./target/release/spotlight bind
```

`bind` sets Alt+Space as the GNOME shortcut that toggles the launcher. To
start the daemon at login as well, link the included user service:

```bash
systemctl --user link "$PWD/packaging/spotlight.service"
systemctl --user enable --now spotlight.service
```

That service step is optional. The daemon starts on first use either way:
running `spotlight toggle` starts it if it is not already running.

Small print under the terminal, matching OpenDialogue's honest-status habit:

> Status: Linux, for Ubuntu with GNOME on Wayland. `[AUTO_START_NOTE — confirm
> whether a login service is linked by the released installer.]` Not yet
> included: clipboard history, unit and currency conversion, and ranking by
> recent or frequent use.

## FAQ

Section heading: **Before you install.**

### 1. What do I need to get started?

Just an Ubuntu computer. Build or install spotlight, run `spotlight bind` once
so GNOME connects Alt+Space to the launcher, and you are done. The binding
goes through GNOME's custom keybindings, because Wayland does not let ordinary
apps grab global keys themselves. Run `spotlight unbind` to remove it again.

### 2. How do I open it after installing?

Press Alt+Space, anywhere. The first press starts the background daemon if it
is not running; after that, presses show and hide the same panel. Type to
search, use Up and Down to move, Enter to open, and Esc to close. Mouse click
and hover also work.

### 3. Does the panel blur my desktop behind it?

No. The panel is translucent, so the desktop shows through around and behind
it, and the frosted look is faked with transparency. True macOS-style backdrop
blur is not available to ordinary apps on GNOME/Wayland, and GPUI's blurred
background has no Linux implementation. An optional GNOME Shell extension that
blurs this window could be added later; it is not shipped today.

### 4. Where does the search look?

Three places, all set up before you type: your apps, from the `.desktop` files
on the system; your files, from a home-folder index scanned once at startup;
and a built-in calculator, for expressions such as `2+3*4` or `sqrt(16)`. Web
search is handed to your browser: any query can go to Google, and `g `, `yt `
and `gh ` search Google, YouTube and GitHub.

### 5. Can it toggle dark mode and reach system actions?

Yes. Type `dark` and press Enter to toggle dark mode. The same list holds
sleep, lock, shut down, restart and log out, Wi-Fi and Bluetooth toggles, a
screenshot, a terminal, and Settings.

### 6. What is not in it yet?

Clipboard history, unit and currency conversion, and ranking results by recent
or frequent use are planned, not built — they are listed as next steps, so this
page does not promise them. The optional blur extension above is in the same
boat. To stop the daemon, run `spotlight quit`. To remove the Alt+Space
binding, run `spotlight unbind`.

## Footer

- Line 1: `© [YEAR] Stepwise Studio · spotlight — [LICENSE — confirm before publishing]`
- Line 2: `Working name: spotlight. The final name is still to be decided.`
- Links: Features · How it works · Install · FAQ · GitHub `[GITHUB_URL]`
- Small line: `Built in Rust with GPUI. No Python, no GTK, no Electron.`

## Guardrails for whoever builds the page

- Say "translucent panel". Never say the panel blurs, frosts, or shows a
  blurred backdrop — at most, say the look is faked with transparency.
- The release has no licence file in the repo yet, so do not print "MIT" (or
  any licence) in the footer, badge or metadata until one is chosen.
- Do not promise clipboard history, conversions, recent/frequent ranking, or
  whole-disk search. Files means the home-folder index built at startup.
- Do not quote speed, size, or download numbers until they are measured.
  `[DOWNLOAD_SIZE]` stays a placeholder.
- Do not describe the opening motion (fade and scale) as shipped. The visual
  spec lists it as not yet implemented.
- Keep the working name lowercase — `spotlight` — until the final name is set,
  then find and replace everywhere, including the install command.

