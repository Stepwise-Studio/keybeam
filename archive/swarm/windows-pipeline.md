# Windows release pipeline (draft, Task E)

Status: **draft for review — not yet runnable.** The workflow below is
complete as YAML, but the current source does not compile for Windows.
Section 2 lists the blockers that must land first. Do not tag `v*`
until every blocker in section 2 is cleared and a manual
`workflow_dispatch` run on `windows-latest` is green.

## 1. What the sibling OpenDialogue pipeline does (and does not) give us

Read in full for this draft:

- `/home/akhil/muse-exp/neverland-meetings/.github/workflows/release.yml`
- `/home/akhil/muse-exp/neverland-meetings/.github/workflows/deploy-site.yml`
- `/home/akhil/muse-exp/neverland-meetings/scripts/package-release.sh`
- `/home/akhil/muse-exp/neverland-meetings/packaging/install.sh`
- `/home/akhil/muse-exp/neverland-meetings/Cargo.toml`
- `/home/akhil/muse-exp/spotlight-ubuntu/Cargo.toml` (package `spotlight`,
  version `0.1.0`, edition 2024, single dependency `gpui-kit = "0.13"`,
  no `license` field)

Precedent adopted from OpenDialogue's `release.yml`:

| Pattern | OpenDialogue (Linux) | This Windows draft |
|---|---|---|
| Trigger | push tags `v*` + `workflow_dispatch` | same |
| Permissions | `contents: write` | same |
| Toolchain | `dtolnay/rust-toolchain@stable` | same |
| Cache | `Swatinem/rust-cache@v2` | same |
| Tests before packaging | `xvfb-run -a cargo test --release` (line 37) | `cargo test --release` (no Xvfb on Windows; see blocker B5) |
| Publish | `softprops/action-gh-release@v2` with `fail_on_unmatched_files: true`, gated on `startsWith(github.ref, 'refs/tags/v')` | same pattern, Windows file globs |
| Artifact naming | `opendialogue-<version>-linux-x86_64.tar.gz` + `.tar.gz.sha256` sidecar | `spotlight-<version>-windows-x86_64.zip` / `.msi` + SHA-256 sidecars |
| Version source | `package-release.sh` extracts `version` from `Cargo.toml` (line 6) | PowerShell equivalent in section 4 |

Precedent **not** available — OpenDialogue has no Windows support at all:

- Its only release job runs on `ubuntu-24.04` and installs X11/Wayland/
  Vulkan/ALSA dev packages (`release.yml` lines 18–28). There is no
  `windows-latest` job, no WiX/MSIX step, and no code-signing step in
  `.github/`, `packaging/`, or `scripts/` (searched; the only job and
  the only packaging script are the Linux ones above).
- `scripts/package-release.sh` is POSIX `sh` (`sed`, `tar`, `strip`,
  `cp` from `target/release/<name>` with no `.exe` suffix). It cannot
  run on a Windows runner and must not be reused as-is; section 4
  replaces it with inline PowerShell steps.
- `packaging/install.sh` (Linux user-prefix installer with `.desktop`
  entries and `curl` model downloads) has no Windows counterpart.
  The MSI in section 5 replaces its role for Windows.

GPUI Windows backend (verified from the locally cached crates that
`gpui-kit 0.13` resolves to):

- `gpui-kit 0.13.0` default features include `gpui-pre`, which pulls
  `gpui-pre-platform 0.3.16`. That crate's Windows target dependencies
  are `gpui-pre-windows 0.3.16` ("Zed's `gpui_windows` crate") and the
  `windows-manifest` feature backed by `embed-resource`.
- `gpui-pre-windows` depends on `gpui_d3d11` — i.e. the Windows backend
  renders through **Direct3D 11 / DXGI / DirectWrite** via the `windows`
  crate (DirectComposition, DirectManipulation, DirectWrite features).
  There is no OpenGL/Vulkan dependency on Windows.
- Build requirements are therefore just the MSVC toolchain and the
  Windows SDK, both preinstalled on GitHub's `windows-latest` image.
  No `apt`-style system packages, no X11/Wayland libraries.
- Runtime requirements: D3D11, DXGI and DirectWrite ship with
  Windows 10/11, so no GPU driver install step is needed. Rust's
  MSVC target statically links the CRT by default, so the portable
  `.exe` is expected to need no VC++ Redistributable — but this is
  **unverified for this binary**; the first green run must confirm it
  with `dumpbin /dependents target\release\spotlight.exe` (or
  Dependencies Explorer) before anyone claims "no redistributable".
- Font caveat: `src/main.rs` lines 217–218 set `"SF Pro"` / `"SF Mono"`,
  which are not on Windows. GPUI/font-kit will fall back to a default
  sans/mono. Cosmetic only; a Windows build should substitute
  "Segoe UI" / "Cascadia Mono" (or bundle a font) under `cfg(windows)`.

## 2. Blockers — the current source does not compile or work on Windows

Every item below was read at the cited lines in
`/home/akhil/muse-exp/spotlight-ubuntu/src/providers.rs` and
`/home/akhil/muse-exp/spotlight-ubuntu/src/main.rs` (plus `view.rs`
where noted). `cargo build --release` on `windows-latest` will fail
on B1 alone; B2–B6 would leave a binary that compiles but does nothing
useful. Fix order: B1 → B5 → B2 → B3/B4 → B6–B9 in the workflow notes.

### B1. Compile blockers: Unix-only std APIs (hard failures)

- `src/main.rs:15` — `std::os::unix::net::{UnixListener, UnixStream}`.
  The whole daemon IPC (`socket_path` lines 28–31 under
  `$XDG_RUNTIME_DIR`, `send_cmd` lines 33–43, `serve_socket` lines
  45–88) is Unix sockets. Windows has no equivalent in `std`.
  Replacement: named pipes (`\\.\pipe\spotlight`) via a crate such as
  `interprocess`, or a localhost TCP socket on a fixed/ephemeral port
  stored under `%LOCALAPPDATA%`. This is the largest single change.
- `src/main.rs:91,101` — `std::os::unix::process::CommandExt` with
  `.process_group(0)` in `spawn_daemon`. Same call in
  `providers.rs:677,683` (`spawn_detached`) and `providers.rs:725`
  (clipboard thread). Gate with `#[cfg(unix)]`; on Windows use
  `Command::creation_flags(CREATE_NO_WINDOW)` (0x08000000 from
  `windows-sys`/`std::os::windows::process::CommandExt`) or just the
  plain detached spawn.
- `src/providers.rs:259–261` — `home_dir()` reads `$HOME` and falls
  back to `/`. On Windows `$HOME` is usually unset, so the file index
  would walk the filesystem root. Use `%USERPROFILE%` (or
  `SHGetKnownFolderPath(FOLDERID_Profile)`), keeping `$HOME` for Unix.
  Note `std::env::home_dir()` is deprecated; read the env var per-OS.

### B2. Daemon model and global hotkey are GNOME-specific

- `src/main.rs:258–340` — `bind_hotkey`/`unbind_hotkey` shell out to
  `gsettings` to write GNOME custom keybindings (`<Alt>space`).
  No Windows equivalent in shell terms. Replacement: `RegisterHotKey`
  (Win32) inside the daemon, with the `bind`/`unbind` commands writing
  that choice to a config file. Decide the default chord on Windows:
  Alt+Space is the system window menu on Windows, so it is a poor
  default there — pick e.g. Ctrl+Alt+Space or make it configurable.
- `packaging/spotlight.service` (systemd user unit, `graphical-session
  .target`) is Linux-only. Windows autostart equivalent for the MSI:
  a `HKCU\...\Run` registry value (per-user, no admin) or a Startup
  folder shortcut. The portable zip should document `spotlight daemon`
  plus manual autostart; do not silently add a Run key from the zip.

### B3. App/file providers are freedesktop-specific (runtime-useless on Windows)

These compile (pure std path/string code) but find nothing on Windows:

- `providers.rs:53–62` — app dirs `/usr/share/applications`,
  `/var/lib/flatpak/exports/share/applications`, `/snap/share/...`,
  `~/.local/share/applications`.
- `providers.rs:118–154` — `parse_desktop` parses `[Desktop Entry]`
  `Name`/`Exec`/`Icon`/`Terminal`/`NoDisplay`. `clean_exec` (157–163)
  and `split_exec` (166–191) implement the freedesktop Exec syntax.
  Windows replacement: enumerate `.lnk` shortcuts in
  `%ProgramData%\Microsoft\Windows\Start Menu\Programs` and
  `%APPDATA%\Microsoft\Windows\Start Menu\Programs`, resolve target,
  args and icon index through `IShellLinkW` (via the `windows` crate),
  storing the resolved `.ico`/icon source on `AppEntry` instead of a
  theme name. `AppEntry.icon_path` (line 20) already models a resolved
  file, so the view needs no change beyond icon decoding (`.ico`
  support in `view.rs:127–136` `decode_icon`, which today only sniffs
  SVG vs PNG).
- `providers.rs:195–257` — `resolve_icon` walks freedesktop icon
  themes (hicolor/Yaru/Adwaita…, `/usr/share/pixmaps`). Windows
  replacement: extract the icon from the target exe/`.lnk` with
  `ExtractIconExW` at scan time (off the UI thread, as today).
- `providers.rs:88–116` — `walk_home` is portable logic once
  `home_dir()` is fixed, except `SKIP_DIRS` (38–41) names Linux paths
  (`.local/share/Trash`) and hidden-dotfile skipping (104, 110) does
  not match Windows conventions (`AppData`, `NTUSER.DAT`, junctions).
  Add Windows skips (`AppData`, `$Recycle.Bin`, `System Volume
  Information`) under `cfg(windows)` and do not follow junctions
  (`file_type().is_symlink()` is already not descended into, but
  junction points report as dirs — test on Windows).

### B4. `execute` / system actions shell out to Linux tools

`providers.rs:696–813`. Each `Act::Sys` id (declared at 524–536) needs
a Windows branch or must be dropped from `SYS_ACTIONS` under
`cfg(windows)`:

| Action (Linux today) | Linux call sites | Windows replacement |
|---|---|---|
| Launch terminal app | `gnome-terminal`, `x-terminal-emulator` (707–712) | `wt.exe`, fallback `cmd.exe /c` |
| Open file / URL | `xdg-open` (719, 745) | `ShellExecuteW` / `explorer.exe`, `cmd /c start` |
| Copy result | `wl-copy`, `xclip` (726) | `clip.exe` or Win32 clipboard APIs |
| Sleep | `systemctl suspend` (754) | `rundll32 powrprof.dll,SetSuspendState` |
| Lock | `loginctl lock-session`, `dbus-send` ScreenSaver (757–762) | `LockWorkStation()` (user32) |
| Power off / reboot | `systemctl poweroff`/`reboot` (766, 769) | `shutdown /s /t 0`, `shutdown /r /t 0` |
| Log out | `gnome-session-quit --logout` (772) | `shutdown /l`, or `ExitWindowsEx` (needs `SeShutdownPrivilege`) |
| Dark mode | `gsettings ... color-scheme` `toggle_dark` (803–807) | registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` `AppsUseLightTheme` / `SystemUsesLightTheme` |
| Wi-Fi / Bluetooth | `nmcli radio` `toggle_radio` (809–813) | **no clean CLI equivalent** — `netsh wlan` can disconnect but cannot toggle the radio; recommend dropping these two actions on Windows rather than faking them |
| Screenshot | `gnome-screenshot -a`, `grim` under `~/Pictures/Screenshots` (777–790) | launch `ms-screenclip:` (Snipping Tool) or capture via GPUI/D3D11; simplest first cut: open Snipping Tool |
| Terminal action | `gnome-terminal` (792) | `wt.exe`, fallback `cmd.exe` |
| Settings action | `gnome-control-center` (797) | `ms-settings:` URI via ShellExecute |

### B5. Tests assume the Ubuntu dev machine

`providers.rs:847–871` — `icon_resolution_cases` asserts
`resolve_icon("firefox")` resolves via Yaru/hicolor and probes the
hardcoded path `/home/akhil/android-studio/bin/studio.svg`;
`icon_decode_cases` depends on the same. These fail on a Windows
runner (and on any other Linux machine without those icons).
Gate both tests `#[cfg(target_os = "linux")]`, or make them
self-contained fixtures. The pure-logic tests (`calc_cases` 820,
`fuzzy_cases` 833, `exec_clean_cases` 841, `desired_height_cases`
874) are portable and should keep running in CI.

### B6. Packaging assets that do not exist yet

- No `packaging/windows/` directory, no `.wxs`, no `.ico` icon in
  `spotlight-ubuntu` (only `packaging/spotlight.service`). The MSI
  step in section 4 is guarded by `hashFiles(...)` so the portable zip
  still ships before these files land; remove the guard when they do.
- No `LICENSE` file and no `license` field in `Cargo.toml` (checked;
  OpenDialogue has both). Add an MIT `LICENSE` before the first
  public Windows release; the zip step below copies `README.md` only.
- `Cargo.toml` version is `0.1.0`; MSI `ProductVersion` must be a
  numeric `x.y.z` (see workflow comment), so pre-release tags such
  as `v0.2.0-beta.1` need sanitising for the MSI step.

### B7. `.cargo/config.toml` is Linux-scoped (verify, low risk)

`spotlight-ubuntu/.cargo/config.toml` sets
`[target.x86_64-unknown-linux-gnu] rustflags = ["-L", "vendor-libs"]`
for the local symlink farm of Linux `.so` files. Because it is scoped
to the Linux target triple it should be inert on `windows-latest`,
but the first Windows run must confirm no warning/error comes from it
(the `vendor-libs` symlinks do not resolve on Windows). If it does
interfere, move it to `.cargo/config.linux.toml` with a build alias,
as the sibling repo has the identical file.

### B8. Unsigned binaries and SmartScreen (release-quality blocker)

See section 6. The pipeline below ships unsigned artifacts; expect
"Windows protected your PC" on first run. Signing is a later step
with a real cost/identity decision — not something CI can wish away.

### B9. This has never been built

Neither repo has ever compiled `gpui-kit 0.13` for Windows (no Windows
job, no `cfg(windows)` code anywhere). Treat the first
`workflow_dispatch` run as discovery: expect unknown GPUI/Windows-SDK
friction beyond B1 (e.g. `windows-manifest` embed-resource behaviour,
font-kit fallback). Budget a fix-up round; do not promise a date.

## 3. `cfg`-gating plan (minimum diff to compile)

Suggested shape, keeping Linux behaviour byte-identical:

- `src/main.rs`: split daemon IPC behind `#[cfg(unix)]` (current code)
  and `#[cfg(windows)]` (named pipe or loopback TCP). Split
  `bind_hotkey`/`unbind_hotkey` the same way (`gsettings` vs
  `RegisterHotKey` config). Replace `process_group(0)` with a
  `spawn_detached` helper defined per-OS (it already exists in
  `providers.rs:676` — reuse that pattern in `main.rs`).
- `src/providers.rs`: `home_dir()` per-OS; `build_index`/`parse_desktop`
  get a Windows Start-Menu scanner as the `cfg(windows)` alternates;
  `resolve_icon` gets an icon-extraction alternate; `execute`/`run_sys`
  get the B4 replacements or per-OS `SYS_ACTIONS` subsets; gate the
  two icon tests (B5) to Linux.
- `src/view.rs`: no compile changes expected. Runtime follow-ups only:
  `.ico` decoding in `decode_icon` (127–136) and the font names in
  `main.rs:217–218`. The `WINDOW_INSET` Wayland shadow margin
  (`view.rs:30–34`) is harmless padding on Windows; revisit after
  first visual check.
- `Cargo.toml`: add per-target dependencies only if needed, e.g.
  `[target.'cfg(windows)'.dependencies] windows = { version = "0.62",
  features = [...] }` mirroring what `gpui-pre-windows` already pulls,
  or `interprocess` for named pipes. Do not add them unconditionally.

## 4. The workflow: `.github/workflows/release-windows.yml`

Copy the YAML below verbatim to `.github/workflows/release-windows.yml`
(after B1/B5 land, so the test step passes). It mirrors OpenDialogue's
`release.yml` shape, then adds portable-zip packaging, optional WiX
MSI packaging (section 5), SHA-256 sidecars for every artifact, and
tag-gated GitHub Release publishing. PowerShell notes: `windows-latest`
default shell for `run:` is PowerShell 5.1 unless `shell: pwsh` is set;
steps below use PowerShell syntax throughout, and `$env:GITHUB_ENV`
(file-append env vars) bridges the version between steps.

```yaml
name: Release Windows

on:
  push:
    tags: ["v*"]
  workflow_dispatch:

permissions:
  contents: write

jobs:
  build-windows:
    runs-on: windows-latest
    timeout-minutes: 45
    steps:
      - uses: actions/checkout@v4

      - name: Install Rust
        uses: dtolnay/rust-toolchain@stable

      - name: Cache Rust build
        uses: Swatinem/rust-cache@v2

      # NOTE: fails until blockers B1 (Unix sockets / CommandExt) and
      # B5 (Linux-only icon tests in providers.rs) are cfg-gated.
      - name: Test
        run: cargo test --release

      - name: Build release binary
        run: cargo build --release

      # Version from Cargo.toml, mirroring scripts/package-release.sh
      # in OpenDialogue (sed extraction of the first version line).
      - name: Determine version and stage portable layout
        shell: pwsh
        run: |
          $line = Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
          $version = $line.Matches[0].Groups[1].Value
          if (-not $version) { throw "could not read version from Cargo.toml" }
          "SPOTLIGHT_VERSION=$version" | Out-File -FilePath $env:GITHUB_ENV -Append -Encoding ascii
          # MSI ProductVersion must be numeric x.y.z: strip any
          # -prerelease/+build suffix from the Cargo version.
          $msiVersion = ($version -split '[-+]')[0]
          "SPOTLIGHT_MSI_VERSION=$msiVersion" | Out-File -FilePath $env:GITHUB_ENV -Append -Encoding ascii
          $stage = "dist/spotlight-$version-windows-x86_64/portable"
          New-Item -ItemType Directory -Force -Path $stage | Out-Null
          Copy-Item "target/release/spotlight.exe" "$stage/spotlight.exe"
          Copy-Item "README.md" "$stage/README.md"
          # TODO once a LICENSE file exists (blocker B6):
          # Copy-Item "LICENSE" "$stage/LICENSE"
          Write-Host "Staged spotlight $version (MSI version $msiVersion)"

      - name: Portable zip + SHA-256 sidecar
        shell: pwsh
        run: |
          $name = "spotlight-$env:SPOTLIGHT_VERSION-windows-x86_64"
          Compress-Archive -Path "dist/$name/portable" -DestinationPath "dist/$name.zip" -CompressionLevel Optimal
          # sha256sum-compatible sidecar: "<hash>  <filename>"
          $hash = (Get-FileHash "dist/$name.zip" -Algorithm SHA256).Hash.ToLower()
          "$hash  $name.zip" | Out-File -FilePath "dist/$name.zip.sha256" -Encoding ascii -NoNewline
          Write-Host "$hash  dist/$name.zip"

      # --- Optional MSI (blocker B6) ---------------------------------
      # Runs only once packaging/windows/spotlight.wxs and an .ico
      # exist in the repo. Remove the `if:` guard when they land so a
      # tag release cannot silently ship without an MSI.
      - name: Install WiX Toolset
        if: hashFiles('packaging/windows/spotlight.wxs') != ''
        shell: pwsh
        run: |
          dotnet tool install --global wix
          wix extension add WixToolset.UI.wixext

      - name: Build MSI with WiX
        if: hashFiles('packaging/windows/spotlight.wxs') != ''
        shell: pwsh
        run: |
          $name = "spotlight-$env:SPOTLIGHT_VERSION-windows-x86_64"
          $stage = "dist/$name/portable"
          New-Item -ItemType Directory -Force -Path "dist/msi-staging" | Out-Null
          Copy-Item "$stage/*" "dist/msi-staging/" -Recurse
          wix build packaging/windows/spotlight.wxs `
            -ext WixToolset.UI.wixext `
            -d Version=$env:SPOTLIGHT_MSI_VERSION `
            -d StagingDir=dist/msi-staging `
            -o "dist/$name.msi"
          $hash = (Get-FileHash "dist/$name.msi" -Algorithm SHA256).Hash.ToLower()
          "$hash  $name.msi" | Out-File -FilePath "dist/$name.msi.sha256" -Encoding ascii -NoNewline
          Write-Host "$hash  dist/$name.msi"

      # --- Code signing: LATER STEP, intentionally absent ------------
      # Unsigned artifacts trigger SmartScreen (see section 6).
      # When a certificate exists, sign spotlight.exe BEFORE the zip
      # step and the .msi AFTER the WiX step, then recompute checksums
      # (signing changes the bytes). Sketch with signtool from the
      # Windows SDK (preinstalled on windows-latest):
      #   signtool sign /fd SHA256 /tr http://timestamp.digicert.com
      #     /td SHA256 /a dist/.../portable/spotlight.exe
      #   signtool sign /fd SHA256 /tr http://timestamp.digicert.com
      #     /td SHA256 /a dist/spotlight-<version>-windows-x86_64.msi

      - name: Upload artifacts
        uses: actions/upload-artifact@v4
        with:
          name: spotlight-windows-x86_64
          path: |
            dist/*.zip
            dist/*.zip.sha256
            dist/*.msi
            dist/*.msi.sha256
          if-no-files-found: error

      # Same publish pattern as OpenDialogue release.yml lines 51-58.
      # On workflow_dispatch (non-tag) this step is skipped and the
      # artifacts are only available from the run page.
      - name: Publish GitHub release
        if: startsWith(github.ref, 'refs/tags/v')
        uses: softprops/action-gh-release@v2
        with:
          files: |
            dist/*.zip
            dist/*.zip.sha256
            dist/*.msi
            dist/*.msi.sha256
          fail_on_unmatched_files: true
```

Workflow caveats, honestly:

- `dist/*.msi*` globs match nothing until B6 lands. `upload-artifact`
  with `if-no-files-found: error` still passes because the zip
  patterns match; `softprops/action-gh-release` with
  `fail_on_unmatched_files: true` — verify on first tag run that an
  unmatched MSI glob does not fail the publish (if it does, list only
  the zip during the interim, or commit B6 assets first). This is
  flagged, not silently assumed.
- The zip contains a top-level `portable/` folder
  (`Compress-Archive -Path dist/$name/portable` includes the folder
  name). If a flat zip is preferred, archive `$stage/*` instead and
  adjust the MSI staging copy accordingly.
- No smoke test of the built `.exe` runs in CI (a GPUI window on a
  headless runner is not reliable, same reason OpenDialogue uses
  `xvfb-run` only for `cargo test` on Linux). First-run manual smoke
  checklist is in section 7.

## 5. MSI via WiX — feasibility and exact steps

Feasible with WiX Toolset v4+ (the `wix` .NET tool). `windows-latest`
ships the .NET SDK, so no image changes are needed:

1. `dotnet tool install --global wix` — installs current WiX v4/v5.
2. `wix extension add WixToolset.UI.wixext` — provides the standard
   `WixUI_InstallDir` dialog set used below.
3. `wix build packaging/windows/spotlight.wxs -ext WixToolset.UI.wixext
   -d Version=<x.y.z> -d StagingDir=<dir with spotlight.exe etc>
   -o dist/spotlight-<version>-windows-x86_64.msi` (see section 4).

Prerequisites that do not exist yet (blocker B6): 
`packaging/windows/spotlight.wxs` and a multi-size `spotlight.ico`.
Draft `.wxs` to commit (per-user install under `%LOCALAPPDATA%`, no
admin prompt, matching the Linux installer's user-prefix model in
OpenDialogue's `packaging/install.sh`):

```xml
<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
  <!-- Generate ONE UpgradeCode GUID for this product and never change
       it; every release reuses it or upgrades break. The GUID below
       is a placeholder - replace it once before first release. -->
  <Package Name="Spotlight" Manufacturer="Stepwise Studio"
           Version="$(var.Version)" UpgradeCode="{00000000-0000-0000-0000-000000000001}"
           Scope="perUser" Compressed="yes">
    <MajorUpgrade DowngradeErrorMessage="A newer version of Spotlight is already installed." />
    <MediaTemplate EmbedCab="yes" />

    <StandardDirectory Id="$(var.LocalAppDataFolder)">
      <Directory Id="INSTALLFOLDER" Name="Spotlight">
        <Component Id="MainExecutable" Guid="*">
          <File Id="SpotlightExe" Name="spotlight.exe"
                Source="$(var.StagingDir)\spotlight.exe" KeyPath="yes">
            <Shortcut Id="DesktopShortcut" Directory="DesktopFolder"
                      Name="Spotlight" WorkingDirectory="INSTALLFOLDER"
                      Icon="SpotlightIcon" Advertise="yes" />
            <Shortcut Id="StartMenuShortcut" Directory="ProgramMenuFolder"
                      Name="Spotlight" WorkingDirectory="INSTALLFOLDER"
                      Icon="SpotlightIcon" Advertise="yes" />
          </File>
        </Component>
        <Component Id="ReadmeFile" Guid="*">
          <File Id="Readme" Name="README.md"
                Source="$(var.StagingDir)\README.md" KeyPath="no" />
        </Component>
      </Directory>
    </StandardDirectory>

    <Icon Id="SpotlightIcon" SourceFile="$(var.StagingDir)\spotlight.ico" />
    <Property Id="ARPPRODUCTICON" Value="SpotlightIcon" />

    <Property Id="WIXUI_INSTALLDIR" Value="INSTALLFOLDER" />
    <UIRef Id="WixUI_InstallDir" />
  </Package>
</Wix>
```

Notes and open decisions for the MSI:

- `Scope="perUser"` + `LocalAppDataFolder` avoids UAC. If a
  machine-wide install is wanted later, switch to `ProgramFiles64Folder`
  and `Scope="perMachine"` — do not ship both in v1.
- `Guid="*"` lets WiX generate component GUIDs at build time
  (acceptable for a single simple MSI; pin fixed GUIDs if components
  grow, or upgrades will churn).
- Autostart: deliberately not in the draft `.wxs`. Add a
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value
  (`spotlight.exe daemon`) as an explicit installer choice once B2's
  hotkey work lands; removing it on uninstall then needs a
  `RemoveRegistryValue` element. Do not add it silently.
- The `.ico` must be staged next to `spotlight.exe` at build time
  (workflow copies the portable dir, which is exe+README today — add
  the copy of `packaging/windows/spotlight.ico` to the staging step,
  or point `SourceFile` at `packaging/windows/spotlight.ico`).
  Fix this path choice at B6 implementation time; both are shown
  here so the mismatch is visible, not hidden.
- Harvesting (`wix build` with a generated fragment via
  `heat`/WiX harvesting) is unnecessary for two files; the explicit
  components above are the whole installer.

## 6. Unsigned binaries, SmartScreen, and signing as a later step

Until this ships signed, Windows will show:

- Portable zip → `spotlight.exe`: "Windows protected your PC"
  (SmartScreen, reputation-based). User path: *More info → Run anyway*.
  AV/sandbox may also flag a freshly published unsigned launcher that
  registers a global hotkey and spawns arbitrary programs — expect
  false-positive friction and say so in the release notes.
- MSI: same SmartScreen prompt on `spotlight-<version>-windows-x86_64.msi`,
  plus "publisher unknown" in the installer UI.

SmartScreen reputation accrues per binary hash/download volume and an
OV/EV certificate alone does not fully remove it immediately; do not
promise users a prompt-free install pre-signing.

Later signing step (decision needed, not in this workflow):

1. Obtain a code-signing identity: OV/EV certificate from a CA, or
   Azure Trusted Signing (Microsoft's managed signing, lower cost,
   cloud key in Azure Key Vault), or an open-source signing programme
   (e.g. SignPath Foundation) if the project qualifies.
2. Store only cloud-signing credentials as GitHub secrets
   (e.g. `AZURE_*` for Trusted Signing, or a `PFX` only if a local
   cert is truly used — a raw `.pfx` secret is the legacy option).
3. CI order matters: sign `spotlight.exe` **before** zipping, sign
   the `.msi` **after** WiX builds it, timestamp both
   (`signtool /tr http://timestamp.digicert.com /td SHA256`), and
   (re)compute SHA-256 sidecars **after** signing, since signing
   changes the bytes. The commented `signtool` sketch in section 4
   marks the insertion points.
4. Verify with `signtool verify /pa` in CI and document
   `Get-AuthenticodeSignature` checks for users.

## 7. First-run verification checklist (manual `workflow_dispatch`)

1. Windows test + build steps green; `dumpbin /dependents` on
   `spotlight.exe` recorded (VC++ redist question, section 1).
2. Download the run's zip artifact on a clean Windows 10/11 VM:
   SmartScreen behaviour observed and documented (section 6).
3. `spotlight daemon` opens the launcher; chosen hotkey (B2) toggles
   it; `spotlight quit` exits; second `spotlight toggle` does not
   spawn a duplicate daemon (named-pipe/TCP replacement for
   `main.rs:15` behaves like the Unix socket did).
4. App search finds Start Menu apps with real icons; file search
   indexes `%USERPROFILE%` (not `/`); calculator/web hits work;
   each `Act::Sys` row present on Windows does what B4 promises, and
   Wi-Fi/Bluetooth rows are absent rather than dead.
5. MSI (once B6 lands): installs per-user, shortcuts launch the app,
   upgrade from previous MSI replaces cleanly (fixed `UpgradeCode`),
   uninstall removes files/shortcuts.
6. SHA-256 sidecars verify (`sha256sum -c` or PowerShell
   `Get-FileHash` comparison) against the published release assets.
7. Only then: tag `v*` for the first real GitHub Release.

## 8. Sources for this draft

- `/home/akhil/muse-exp/neverland-meetings/.github/workflows/release.yml`
  — Linux-only release precedent (tags `v*`, `ubuntu-24.04`,
  `dtolnay/rust-toolchain@stable`, `Swatinem/rust-cache@v2`,
  `softprops/action-gh-release@v2`, tarball + `.sha256` sidecar).
- `/home/akhil/muse-exp/neverland-meetings/.github/workflows/deploy-site.yml`
  — unrelated docs deploy; confirms no other release jobs exist.
- `/home/akhil/muse-exp/neverland-meetings/scripts/package-release.sh`
  — POSIX packaging precedent (version from `Cargo.toml`, `dist/`
  layout, `sha256sum` sidecar); not reusable on Windows.
- `/home/akhil/muse-exp/neverland-meetings/packaging/install.sh` —
  Linux per-user installer model (informs MSI `Scope="perUser"`).
- `/home/akhil/muse-exp/neverland-meetings/Cargo.toml` — sibling has
  `license = "MIT"`, `gpui-kit = "0.13"`, plus Linux-only deps
  (`whisper-rs`, `parakeet-rs`) with no Windows relevance here.
- `/home/akhil/muse-exp/spotlight-ubuntu/Cargo.toml` — `spotlight`
  0.1.0, sole dep `gpui-kit = "0.13"`, no `license` field (B6).
- `/home/akhil/muse-exp/spotlight-ubuntu/src/main.rs` — Unix socket
  daemon (15, 28–88), `process_group` spawn (91–103), `gsettings`
  hotkey bind/unbind (258–340), SF Pro fonts (217–218).
- `/home/akhil/muse-exp/spotlight-ubuntu/src/providers.rs` — freedesktop
  app/icon providers (53–62, 118–257), `home_dir` (259–261), Linux
  `execute`/`run_sys` (696–813), Linux-only icon tests (847–871).
- `/home/akhil/muse-exp/spotlight-ubuntu/src/view.rs` — portable UI;
  `decode_icon` SVG/PNG sniffing (127–136), Wayland inset note (30–34).
- Cached `gpui-kit 0.13.0` / `gpui-pre-platform 0.3.16` /
  `gpui-pre-windows 0.3.16` manifests under
  `~/.cargo/registry/src/` — Windows target = `gpui_windows` + D3D11 +
  `windows-manifest` via `embed-resource` (section 1).
- `/home/akhil/muse-exp/spotlight-ubuntu/.cargo/config.toml` and
  `/home/akhil/muse-exp/spotlight-ubuntu/packaging/spotlight.service`
  — Linux-scoped rustflags (B7) and systemd unit (B2).
- Absence checks (no file found): no `packaging/windows/`, no `.wxs`,
  no `.ico`, no `LICENSE` in `spotlight-ubuntu`; no Windows/WiX/signing
  step in OpenDialogue `.github/`, `packaging/`, or `scripts/`.



