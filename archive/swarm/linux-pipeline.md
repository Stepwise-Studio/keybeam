# Linux release pipeline for spotlight

Ready-to-use GitHub Actions workflow, modelled on the sibling
`neverland-meetings` (OpenDialogue) release, adapted to spotlight.
Copy the YAML below verbatim to `.github/workflows/release.yml`.

## What the sibling does (and what we keep / change)

Sibling evidence, all read directly:

- `neverland-meetings/.github/workflows/release.yml` — triggers on
  `push: tags: ["v*"]` plus `workflow_dispatch`; `permissions:
  contents: write`; one `build-linux` job on `ubuntu-24.04`,
  `timeout-minutes: 45`; installs apt deps; `dtolnay/rust-toolchain@stable`;
  `Swatinem/rust-cache@v2`; tests with `xvfb-run -a cargo test --release`;
  packages via `./scripts/package-release.sh`; uploads artifacts with
  `actions/upload-artifact@v4`; publishes only on tags with
  `softprops/action-gh-release@v2` (`fail_on_unmatched_files: true`).
- `neverland-meetings/scripts/package-release.sh` — derives the version
  from `Cargo.toml` with `sed`, runs `cargo build --release`, strips the
  binaries, lays out `dist/opendialogue-<version>-linux-x86_64/`, writes
  `dist/<name>.tar.gz` and a sibling-style `<name>.tar.gz.sha256`.
- `neverland-meetings/packaging/` — `install.sh`,
  `opendialogue.desktop` (with a `__BIN__` placeholder `sed`-substituted
  by the installer), `opendialogue-watcher.desktop`, `opendialogue.svg`.
- The sibling ships **no `.deb` and no AppImage** (searched
  `.github/`, `packaging/`, `scripts/`, `Cargo.toml` — no `dpkg-deb`,
  `cargo-deb`, or AppImage references). Per the task rule, AppImage is
  therefore omitted here; the `.deb` is added because the task requires
  it as a minimum alongside the tarball.

Changes for spotlight, and why:

- **No `scripts/package-release.sh` dependency.** Spotlight has no
  `scripts/` directory, so packaging is inlined in the workflow steps.
  That keeps the YAML self-contained as requested.
- **Trimmed apt list.** The sibling also installs `libssl-dev`,
  `libzstd-dev` and `libasound2-dev` for its whisper/parakeet/audio
  stack. Spotlight depends only on `gpui-kit = "0.13"`
  (`spotlight-ubuntu/Cargo.toml`), its `Cargo.lock` has no
  openssl/alsa/zstd crates, and `ldd target/release/spotlight` shows
  direct deps of only `libxcb`, `libxkbcommon`, `libxkbcommon-x11`,
  `libgcc_s`, `libm`, `libc` (Wayland/GL/fontconfig are dlopened by
  GPUI at runtime). Those three packages are dropped; everything else
  from the sibling list is kept because GPUI still links against the
  X11/Wayland/Vulkan/GL stack at build time.
- **`.deb` added** with plain `dpkg-deb` (no extra cargo plugin).
- **One sha256 file for all assets**: `dist/sha256sums.txt` covering the
  tarball and the `.deb`, plus the sibling-style per-tarball
  `.tar.gz.sha256` for compatibility with its installer pattern.

## Binary name and path

- Package name `spotlight` in `Cargo.toml`; the binary is
  `target/release/spotlight` (verified: a built ELF x86-64 executable
  exists at that path). Single binary, no watcher/helper binaries
  (unlike the sibling's two).
- Tarball: `spotlight` at the tarball root, mirroring the sibling.
- `.deb`: `/usr/bin/spotlight`, desktop entry at
  `/usr/share/applications/spotlight.desktop`, user unit at
  `/usr/lib/systemd/user/spotlight.service`.

## apt system dependencies

From the sibling workflow, minus `libssl-dev libzstd-dev
libasound2-dev` (see above), plus `libegl-dev libgl-dev` for the
`libEGL.so`/`libGL.so` link names in `vendor-libs/`:

```
build-essential clang cmake pkg-config
libfontconfig-dev libwayland-dev
libxkbcommon-dev libxkbcommon-x11-dev
libx11-dev libx11-xcb-dev libxcb1-dev libxcb-shape0-dev libxcb-image0-dev
libxcursor-dev libvulkan-dev libegl-dev libgl-dev
xvfb
```

`xvfb` is needed because the tests in `src/providers.rs`
(`#[cfg(test)]` module, 8 `#[test]` fns) link the GPUI stack, same
reason the sibling wraps tests in `xvfb-run -a`.

## Handling `vendor-libs/` symlinks in CI

Local state (both repos): `vendor-libs/` holds 11 **absolute** symlinks
such as `libxkbcommon.so -> /usr/lib/x86_64-linux-gnu/libxkbcommon.so.0.13.1`,
and `.cargo/config.toml` injects `-L vendor-libs` for
`x86_64-unknown-linux-gnu`. The spotlight README says this exists
because the `-dev` symlink packages are not installed on the dev
machine, and that installing `libxkbcommon-dev libwayland-dev
libx11-dev` and deleting the directory is the alternative.

In CI the absolute symlink targets are fragile: the exact versioned
filenames differ across runner images, so a checked-out symlink can
dangle and break the link. The workflow therefore:

1. Installs the real `-dev` packages above, which place proper
   `lib*.so` linker names in the default search path
   (`/usr/lib/x86_64-linux-gnu`).
2. Deletes the symlinks and recreates `vendor-libs/` as an **empty**
   directory (`rm -rf vendor-libs && mkdir -p vendor-libs`). The
   `-L vendor-libs` rustflag from `.cargo/config.toml` then points at
   an empty directory, which is harmless — the linker falls through to
   the system paths from step 1.

This needs no edit to `.cargo/config.toml` and works whether or not
the symlinks survive checkout. Long term, the cleaner fix (per the
README) is to delete `vendor-libs/` and the `-L` rustflag entirely
once dev machines have the `-dev` packages; the workflow above is
written to keep working after that deletion too.

## Known gaps this workflow works around

- `spotlight-ubuntu/packaging/spotlight.service` hardcodes the dev
  machine path (`ExecStart=%h/muse-exp/spotlight-ubuntu/target/release/spotlight daemon`).
  The workflow generates a corrected unit (`ExecStart=/usr/bin/spotlight daemon`)
  for both the tarball and the `.deb` instead of copying the repo file.
  Fix the repo file when convenient.
- Spotlight has **no `.desktop` file and no icon** in `packaging/`
  (only the service file). The workflow generates a minimal
  `spotlight.desktop` inline. Add a real desktop file and icon to the
  repo later and drop the inline heredoc.
- Spotlight has **no `LICENSE` file** (the sibling ships one and copies
  it into the tarball). The workflow conditionally copies `LICENSE*`
  only if present, so it does not fail today.
- Version comes from `Cargo.toml` (`0.1.0`), following the sibling
  script, not from the git tag. Tag `v0.1.0` with `Cargo.toml` at
  `0.1.0` to match.

## The workflow

```yaml
name: Release

on:
  push:
    tags: ["v*"]
  workflow_dispatch:

permissions:
  contents: write

jobs:
  build-linux:
    runs-on: ubuntu-24.04
    timeout-minutes: 45
    steps:
      - uses: actions/checkout@v4

      - name: Install system dependencies
        run: |
          sudo apt-get update
          sudo apt-get install -y \
            build-essential clang cmake pkg-config \
            libfontconfig-dev libwayland-dev \
            libxkbcommon-dev libxkbcommon-x11-dev \
            libx11-dev libx11-xcb-dev libxcb1-dev libxcb-shape0-dev libxcb-image0-dev \
            libxcursor-dev libvulkan-dev libegl-dev libgl-dev \
            xvfb

      # vendor-libs/ holds absolute symlinks to one machine's system
      # libraries; on a CI runner they may dangle. The -dev packages
      # above provide real lib*.so linker names in the default search
      # path, so replace the symlinks with an empty directory (the
      # -L vendor-libs rustflag in .cargo/config.toml stays harmless).
      - name: Neutralise vendor-libs symlinks
        run: |
          rm -rf vendor-libs
          mkdir -p vendor-libs

      - name: Install Rust
        uses: dtolnay/rust-toolchain@stable

      - name: Cache Rust build
        uses: Swatinem/rust-cache@v2

      - name: Test
        run: xvfb-run -a cargo test --release

      - name: Build release binary
        run: cargo build --release

      - name: Package tarball and .deb
        run: |
          set -eu
          VERSION=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -1)
          NAME="spotlight-$VERSION-linux-x86_64"
          OUT="dist/$NAME"
          rm -rf "$OUT" dist/*.deb dist/*.tar.gz
          mkdir -p "$OUT/packaging"

          # Corrected systemd user unit (repo packaging/spotlight.service
          # hardcodes a dev-machine path; do not copy it verbatim).
          cat > "$OUT/packaging/spotlight.service" <<'UNIT'
          [Unit]
          Description=Spotlight launcher daemon
          After=graphical-session.target
          PartOf=graphical-session.target

          [Service]
          Type=simple
          ExecStart=/usr/bin/spotlight daemon
          Restart=on-failure

          [Install]
          WantedBy=default.target
          UNIT

          # Minimal desktop entry (repo has none yet).
          cat > "$OUT/packaging/spotlight.desktop" <<'DESKTOP'
          [Desktop Entry]
          Type=Application
          Version=1.0
          Name=Spotlight
          GenericName=Launcher
          Comment=Spotlight-style launcher. Type to search apps and files.
          Exec=/usr/bin/spotlight toggle
          Icon=spotlight
          Terminal=false
          Categories=Utility;
          StartupWMClass=spotlight
          DESKTOP

          cp target/release/spotlight "$OUT/spotlight"
          cp README.md "$OUT/"
          cp LICENSE "$OUT/" 2>/dev/null || true
          chmod +x "$OUT/spotlight"
          if command -v strip >/dev/null 2>&1; then
            strip "$OUT/spotlight" || true
          fi

          tar -czf "dist/$NAME.tar.gz" -C dist "$NAME"
          (cd dist && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256")

          # --- .deb (plain dpkg-deb, no extra tooling) ---
          DEB="spotlight_${VERSION}_amd64.deb"
          ROOT="dist/debroot"
          rm -rf "$ROOT"
          mkdir -p "$ROOT/DEBIAN" \
                   "$ROOT/usr/bin" \
                   "$ROOT/usr/share/applications" \
                   "$ROOT/usr/share/doc/spotlight" \
                   "$ROOT/usr/lib/systemd/user"
          cp "$OUT/spotlight" "$ROOT/usr/bin/spotlight"
          cp "$OUT/packaging/spotlight.desktop" "$ROOT/usr/share/applications/spotlight.desktop"
          cp "$OUT/packaging/spotlight.service" "$ROOT/usr/lib/systemd/user/spotlight.service"
          cp README.md "$ROOT/usr/share/doc/spotlight/README.md"
          cat > "$ROOT/DEBIAN/control" <<CONTROL
          Package: spotlight
          Version: $VERSION
          Section: utils
          Priority: optional
          Architecture: amd64
          Depends: libc6 (>= 2.34), libfontconfig1, libwayland-client0, libwayland-cursor0, libx11-6, libxcb1, libegl1, libgl1, libvulkan1, libxkbcommon0, libxkbcommon-x11-0
          Maintainer: Stepwise Studio
          Description: Spotlight-style launcher for Ubuntu (Rust + GPUI)
           Type to search apps and files; Alt+Space toggles the launcher.
          CONTROL
          dpkg-deb --root-owner-group --build "$ROOT" "dist/$DEB"

          # One checksums file covering every published asset.
          (cd dist && sha256sum "$NAME.tar.gz" "$DEB" > sha256sums.txt)
          ls -lh dist/
          cat dist/sha256sums.txt

      - name: Upload artifact
        uses: actions/upload-artifact@v4
        with:
          name: spotlight-linux-x86_64
          path: |
            dist/*.tar.gz
            dist/*.tar.gz.sha256
            dist/*.deb
            dist/sha256sums.txt
          if-no-files-found: error

      - name: Publish GitHub release
        if: startsWith(github.ref, 'refs/tags/v')
        uses: softprops/action-gh-release@v2
        with:
          files: |
            dist/*.tar.gz
            dist/*.tar.gz.sha256
            dist/*.deb
            dist/sha256sums.txt
          fail_on_unmatched_files: true
```

## Usage

1. Save the YAML as `.github/workflows/release.yml` in the spotlight
   repo.
2. Bump `version` in `Cargo.toml`, then tag and push:
   `git tag v0.1.0 && git push origin v0.1.0`.
3. The tag run tests, builds, and publishes a GitHub Release with
   `spotlight-<version>-linux-x86_64.tar.gz`, its `.sha256`, the
   `.deb`, and `sha256sums.txt`. A `workflow_dispatch` run only
   uploads workflow artifacts and publishes nothing.
4. Install from the tarball with `cp spotlight /usr/local/bin/` (or
   `~/.local/bin/`), or with `sudo dpkg -i spotlight_<version>_amd64.deb`
   for the system-wide layout including the systemd user unit.
   Then run `spotlight bind` once to bind Alt+Space.

## Validation performed

The YAML block above was extracted and parsed with Python `yaml.safe_load`
(successfully), and the shell packaging steps mirror the sibling's
`package-release.sh` conventions (version from `Cargo.toml`, `strip`,
`tar -czf`, `sha256sum`). The workflow itself has not been run on a
GitHub runner — first tag push is the real test.
