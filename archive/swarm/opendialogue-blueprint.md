# OpenDialogue shipping blueprint — for spotlight-ubuntu

Source inspected: `/home/akhil/muse-exp/neverland-meetings` (git remote
`https://github.com/Stepwise-Studio/opendialogue.git`, HEAD = tag `v0.1.1`).
Everything below was read in the files named. Spotlight's own current state
was checked in `/home/akhil/muse-exp/spotlight-ubuntu` and is marked
**Spotlight today** where it differs.

The short version: the website is hand-written HTML/CSS/JS with **no build
step**, deployed verbatim from `docs/` to **Cloudflare Pages**. Releases are
a **tag-triggered GitHub Actions** build that runs one shell script,
`scripts/package-release.sh`, which produces a versioned `.tar.gz` plus a
`.sha256` sidecar and uploads both to a GitHub Release. A `curl | sh`
installer (`packaging/install.sh`) can install from an extracted tarball
**or** bootstrap itself by downloading the latest release.

---

## 1. Exact file tree (tracked files only)

`git ls-files` in neverland-meetings. `dist/`, `target/`, `.cargo/`,
`vendor-libs/`, `progress.md` exist on disk but are gitignored (see §5).

```
.cargo/config.toml                     (on disk only, gitignored)
.gitignore
.github/workflows/deploy-site.yml
.github/workflows/release.yml
Cargo.lock
Cargo.toml                             name=opendialogue, version=0.1.1, license=MIT
LICENSE                                MIT, "Copyright (c) 2026 OpenDialogue contributors"
README.md
capsule/extension.js                   GNOME Shell recording pill (526 lines)
capsule/metadata.json                  uuid opendialogue-capsule@opendialogue, shell-version ["50"]
docs/admin.html                        analytics dashboard, robots noindex (764 lines)
docs/apple-touch-icon.png
docs/benchmarks.md                     also publicly deployed (it lives in docs/)
docs/bg/cap1.jpg cap1-dark.jpg ... cap6.jpg cap6-dark.jpg  (6 pairs)
docs/bg/footer-cosmos.jpg footer-dome.jpg
docs/favicon.svg
docs/fonts/switzer-400.woff2 switzer-500.woff2 switzer-600.woff2 switzer-700.woff2
docs/index.html                        the whole marketing site, 1548 lines / ~94 KB
docs/llms.txt
docs/og.jpg                            1200x630 social card
docs/robots.txt
docs/shots/avatars.png cropper.png library.png mainpage.jpg transcript.png
docs/sitemap.xml                       single URL (the homepage)
docs/system-design.png system-design.svg system-design.tldraw   (also deployed)
packaging/install.sh                   installer + curl|sh bootstrap
packaging/opendialogue.desktop         has __BIN__ placeholder, sed-substituted at install
packaging/opendialogue-watcher.desktop same, installed to autostart
packaging/opendialogue.svg
scripts/package-release.sh
src/main.rs  src/assets.rs  src/audio.rs  src/store.rs  src/transcribe.rs
src/bin/opendialogue-watcher.rs        second binary (cargo builds both automatically)
src/assets/...                         avatars/*.svg, huge/*.svg icons, hero-bg.jpg, meeting-bg.jpg
```

There is **no** `package.json`, no `wrangler.toml`, no `_redirects`,
`_headers`, or `CNAME`, and no static-site generator config anywhere.
Cloudflare project settings (project name, custom domain) live server-side
in Cloudflare, not in the repo.

Local build artefact on disk (ignored, but shows the release shape):

```
dist/opendialogue-0.1.0-linux-x86_64.tar.gz        (29 MB)
dist/opendialogue-0.1.0-linux-x86_64.tar.gz.sha256 (one line: "<hash>  opendialogue-0.1.0-linux-x86_64.tar.gz")
dist/opendialogue-0.1.0-linux-x86_64/              extracted staging dir
  opendialogue  opendialogue-watcher  install.sh  LICENSE  README.md
  capsule/extension.js capsule/metadata.json
  packaging/install.sh opendialogue.desktop opendialogue-watcher.desktop opendialogue.svg
```

Note the local `dist/` is **0.1.0** while `Cargo.toml` and the git tag are
**0.1.1** — `dist/` is a stale local artefact, never committed.

## 2. Website: how it is built and deployed

### 2.1 No build step — `docs/` is the web root

- `docs/index.html` is a single hand-written file: inline `<style>` in the
  head (CSS custom properties, ~950 lines) and inline `<script>` at the end
  of `<body>`. No templating, no bundler, no framework. Editing the file
  and pushing to `main` is the whole "build".
- Fonts are self-hosted: `@font-face` Switzer 400/500/600/700 from
  `docs/fonts/*.woff2` (`font-display:swap`). Admin page reuses the same
  `@font-face` block.
- Imagery is committed binary assets referenced relatively:
  `shots/mainpage.jpg` (hero), `shots/avatars.png` (sprite used by the
  CSS demos), `bg/capN.jpg` + `bg/capN-dark.jpg` tile backgrounds,
  `bg/footer-cosmos.jpg`, `og.jpg`, `favicon.svg`, `apple-touch-icon.png`.
- Feature demos in the bento grid are pure CSS keyframe animations
  (12 s and 13 s loops) with an `IntersectionObserver` that pauses
  off-screen tiles; a `prefers-reduced-motion` media block freezes them
  in their end states. JS does only: pill timer sync, FAQ accordion,
  navbar scroll state, copy-install-button, live GitHub star count
  (`fetch` to `api.github.com/repos/...`), and analytics (below).
- Site sections: fixed pill nav → hero (headline, Download + Star CTAs,
  product screenshot) → 4-tile features bento → privacy/install bento
  (offline %, download size, models size, MIT) with a terminal card
  showing the `curl … | sh` one-liner → footer with FAQ accordion over
  artwork. Skip-link, `:focus-visible` outlines, aria-expanded FAQ
  buttons, alt text on images.

### 2.2 SEO / discovery files (all hand-maintained in `docs/`)

- Canonical + OG/Twitter cards in `index.html` head, all pointing at
  `https://opendialogue.stepwise.studio/` and `og.jpg` (1200x630).
- JSON-LD `@graph`: `SoftwareApplication` (with `softwareVersion`,
  `downloadUrl` → `/releases/latest`, `codeRepository`, license URL,
  offers price 0, featureList), `WebSite`, and `FAQPage` (4 Q&As kept in
  sync with the visible FAQ).
- `docs/robots.txt`: allow-all, explicitly naming AI crawlers
  (GPTBot, ClaudeBot, PerplexityBot, CCBot, etc.), ends with
  `Sitemap: https://opendialogue.stepwise.studio/sitemap.xml`.
- `docs/sitemap.xml`: exactly one `<url>` (homepage) with an ISO
  `lastmod` that must be bumped by hand.
- `docs/llms.txt`: product summary for LLMs — what it is, platform,
  install command, FAQ highlights, links. Contains a hand-written
  "Current release: 0.1.0" line (stale vs 0.1.1 — see §6).
- `docs/admin.html`: unlinked, `noindex,nofollow` analytics dashboard
  (KPIs, 30-day chart, breakdowns, event table) that queries the
  analytics backend with credentials typed into the page itself.

### 2.3 Analytics

- `index.html` has a PostHog snippet guarded by a `POSTHOG_KEY` variable
  (inert while empty). `autocapture` + `capture_pageview` on,
  `api_host: https://us.i.posthog.com`.
- UTM params and referrer/referring-domain are registered as
  superproperties.
- Custom events via `window.__odTrack`: `install_copied` (copy button),
  `download_clicked` / `github_clicked` (any release/GitHub link, with
  `source`/`placement` = nav, hero, footer, other), `faq_opened`.

### 2.4 Deploy workflow — `.github/workflows/deploy-site.yml`

Workflow name: **Deploy site**. Read in full; it is 24 lines.

- Triggers: `push` to `main` with `paths: ["docs/**", ".github/workflows/deploy-site.yml"]`,
  plus `workflow_dispatch` (manual).
- `concurrency: { group: deploy-site, cancel-in-progress: false }`.
- One job on `ubuntu-latest`: `actions/checkout@v4`, then
  `cloudflare/wrangler-action@v3` with secrets `CLOUDFLARE_API_TOKEN` and
  `CLOUDFLARE_ACCOUNT_ID`, running:

  ```
  pages deploy docs --project-name=opendialogue --branch=main
  ```

- That is the entire pipeline: no install, no build, no tests. The
  custom domain `opendialogue.stepwise.studio` is bound to the Pages
  project in Cloudflare (referenced from README badge, canonical URLs,
  robots, sitemap, llms.txt — never configured in-repo).

Manual equivalent (what the workflow does):

```
npx wrangler pages deploy docs --project-name=opendialogue --branch=main
```

## 3. Releases: how they are published

### 3.1 Workflow — `.github/workflows/release.yml`

Workflow name: **Release**.

- Triggers: `push` of tags matching `v*`, plus `workflow_dispatch`.
- `permissions: contents: write` (needed to create the GitHub Release).
- Job `build-linux` on `ubuntu-24.04`, `timeout-minutes: 45`:
  1. `actions/checkout@v4`
  2. apt install: `build-essential clang cmake pkg-config libssl-dev
     libfontconfig-dev libzstd-dev libwayland-dev libxkbcommon-dev
     libxkbcommon-x11-dev libx11-xcb-dev libxcb1-dev libxcb-shape0-dev
     libxcb-image0-dev libxcursor-dev libvulkan-dev libasound2-dev xvfb`
     (a past commit dropped `libwayland-cursor-dev` — not a 24.04 package)
  3. `dtolnay/rust-toolchain@stable`
  4. `Swatinem/rust-cache@v2`
  5. Test: `xvfb-run -a cargo test --release` (headless display for GPUI)
  6. Package: `./scripts/package-release.sh`
  7. `actions/upload-artifact@v4` as `opendialogue-linux-x86_64` with
     `dist/*.tar.gz` + `dist/*.tar.gz.sha256`, `if-no-files-found: error`
  8. Only on a tag (`startsWith(github.ref, 'refs/tags/v')`):
     `softprops/action-gh-release@v2` publishes the GitHub Release with
     both files, `fail_on_unmatched_files: true`.

So a manual `workflow_dispatch` run builds + tests + uploads a CI
artefact but creates **no** release; only pushing a `v*` tag publishes.

### 3.2 Packaging script — `scripts/package-release.sh`

Read in full; POSIX `sh`, `set -eu`. This is the single source of the
release artefact, used identically locally and in CI:

1. `VERSION` = first `version = "…"` in `Cargo.toml`
   (`sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -1`).
   **Cargo.toml is the only version source.**
2. `NAME="opendialogue-$VERSION-linux-x86_64"`, `OUT="dist/$NAME"`.
3. `cargo build --release` (builds both binaries: the package binary
   and `src/bin/opendialogue-watcher.rs`).
4. `rm -rf $OUT`, then copy in the binaries, `capsule/*`,
   `packaging/{install.sh, opendialogue.desktop,
   opendialogue-watcher.desktop, opendialogue.svg}`, a **duplicate**
   `packaging/install.sh` at the tarball root, plus `README.md` and
   `LICENSE`. `chmod +x` binaries + installer; `strip` them if available.
5. `tar -czf "dist/$NAME.tar.gz" -C dist "$NAME"`.
6. `(cd dist && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256")`,
   then prints the hash and `du -h` size.

Release naming: tag `v<version>` → asset
`opendialogue-<version>-linux-x86_64.tar.gz` + `.tar.gz.sha256`.
No signing of any kind: no GPG, cosign, or attestation anywhere in
`.github/`, `scripts/`, or `packaging/` (searched). Integrity is the
plain SHA-256 sidecar only. CI artefact name drops the version:
`opendialogue-linux-x86_64`.

### 3.3 Installer — `packaging/install.sh`

Read in full; POSIX `sh`, `set -eu`. Two modes:

- **From an extracted tarball** (normal): copies `opendialogue` +
  `opendialogue-watcher` to `$PREFIX/bin` (default `~/.local`), the
  GNOME capsule extension to
  `~/.local/share/gnome-shell/extensions/opendialogue-capsule@opendialogue`,
  the icon to `share/icons/hicolor/scalable/apps/`, the app `.desktop`
  to `share/applications/` and the watcher `.desktop` to
  `~/.config/autostart/` (both with `__BIN__` sed-substituted), then
  downloads speech models to `${XDG_DATA_HOME:-~/.local/share}/opendialogue/models`
  with a pinned SHA-256 per file (cached on re-run; mismatch aborts).
- **Standalone `curl | sh` bootstrap**: if the binaries are not next to
  the script, it queries
  `https://api.github.com/repos/Stepwise-Studio/opendialogue/releases/latest`,
  extracts the first `browser_download_url` ending in `.tar.gz`, downloads
  and extracts it to a temp dir, re-runs that `install.sh` with the same
  args, and exits with its status. Fallback URL is a hardcoded
  `…/releases/latest/download/opendialogue-0.1.1-linux-x86_64.tar.gz`.

Flags: `--prefix=DIR`, `--skip-models`, `--models-only`, `--with-whisper`.
Ends with `check_deps` warnings (missing `curl`/`pw-record`/`wpctl`,
no `gnome-shell`) and "log out and back in once" instructions.

The README one-liner pipes the script from `main`:

```
curl -fsSL https://raw.githubusercontent.com/Stepwise-Studio/opendialogue/main/packaging/install.sh | sh
```

### 3.4 Build prerequisites worth copying

- `.cargo/config.toml` (local only, gitignored):
  `[target.x86_64-unknown-linux-gnu] rustflags = ["-L", "vendor-libs"]`
  — points the linker at `vendor-libs/` symlinks to system libs because
  `-dev` symlink packages are absent on the dev machine. CI does not use
  it; CI installs the real `-dev` packages via apt instead. Both paths
  produce the same binary.
- `.gitignore`: `/target`, `/dist/`, `/.cargo/`, `/progress.md`, `*.db`,
  `*.log`, `models/`, `/vendor-libs`, `.DS_Store`.

## 4. Repo polish

- `LICENSE`: standard MIT text, `Copyright (c) 2026 OpenDialogue
  contributors`. Also copied into every release tarball.
- `Cargo.toml` carries `license = "MIT"` and a one-line `description`.
- `README.md` structure: centred SVG icon (`packaging/opendialogue.svg`)
  → H1 → tagline → badge row (shields.io GitHub-release badge, MIT
  badge, website badge) → hero screenshot (`docs/shots/mainpage.jpg`)
  → short pitch → Features (5 bullets) → second screenshot → Install
  (one-liner, download size, log-out note, link to releases) → Privacy
  → Models and licenses → Status → footer line with org + website links.
- `docs/benchmarks.md`: internal bench notes (measured 2026-12-10),
  rerun commands, known weak spots. Sits inside `docs/`, so it is
  publicly deployed whether intended or not.
- **No `CHANGELOG`** (confirmed absent from `git ls-files`), no
  CONTRIBUTING/SECURITY files. Release notes are whatever the tag push
  produces — `softprops/action-gh-release` is given no body/`generate_release_notes`.
- Git history is small and conventional-ish prefixes (`packaging:`,
  `CI:`, `site:`); a single tag `v0.1.1` exists, on HEAD.

## 5. Known drift / sharp edges in the original

These are facts about neverland-meetings, listed so Spotlight avoids them:

1. Version strings live in at least four hand-edited places and have
   already drifted: `Cargo.toml` = 0.1.1, git tag = v0.1.1, but
   `docs/index.html` JSON-LD `softwareVersion` = 0.1.0, `docs/llms.txt`
   "Current release: 0.1.0", local `dist/` = 0.1.0. Only the fallback
   URL in `install.sh` was bumped to 0.1.1.
2. Download-size claims ("about 29 MB", README + site + llms.txt) are
   hand-written and will drift.
3. `docs/sitemap.xml` `lastmod` is hand-maintained.
4. No release signing — SHA-256 sidecar only.
5. `docs/benchmarks.md` and `docs/system-design.*` are deployed
   publicly because everything in `docs/` is the web root.
6. `package-release.sh` runs `cargo build --release` without `--locked`,
   and takes the **first** `version =` in Cargo.toml — fine today
   (single package, `[package]` first), fragile if deps move above it.

## 6. Copy-this checklist for spotlight-ubuntu

Spotlight today (checked): `Cargo.toml` name `spotlight` v0.1.0, no
`license` field; `README.md` still says "temporary name" with usage/build
sections but no badges, screenshots, or install one-liner; `packaging/`
holds only `spotlight.service` whose `ExecStart` hardcodes
`%h/muse-exp/spotlight-ubuntu/target/release/spotlight` (dev-machine
path — must not ship); `.gitignore` is only `/target`; no `.github/`, no
`LICENSE`, no `scripts/`; `docs/` holds only `visual-spec.md` (which
would become public if `docs/` becomes the web root). Single binary
`spotlight` (src: `main.rs`, `providers.rs`, `view.rs`); `.cargo/` +
`vendor-libs/` symlinks already mirror OpenDialogue's local-build trick.

### Repo polish
- [ ] Add `LICENSE` (MIT, matching the OpenDialogue wording/year) and
      `license = "MIT"` in `Cargo.toml`.
- [ ] Rewrite `README.md` to the OpenDialogue shape: centred icon/title,
      tagline, badge row (release, license, website), hero screenshot,
      pitch, Features, Install (one-liner + size + first-run note),
      Privacy/data section, Status, footer. Drop "temporary name";
      settle the product name and GitHub org/repo first, since every
      URL below derives from it.
- [ ] Decide on a `CHANGELOG.md` — OpenDialogue has none; adding one is
      an improvement, not a copy. If skipped, rely on tag + GitHub
      Release notes like the original.
- [ ] Extend `.gitignore` to OpenDialogue's: `/target`, `/dist/`,
      `/.cargo/`, `/vendor-libs`, `*.log`, `.DS_Store` (keep
      `progress.md` only if Spotlight uses one).

### Release pipeline (mirror 1:1, rename `opendialogue` → `spotlight`)
- [ ] `scripts/package-release.sh`: sed version from `Cargo.toml`
      `version =`, `cargo build --release`, stage
      `dist/spotlight-$VERSION-linux-x86_64/` with the `spotlight`
      binary, `packaging/*`, root `install.sh`, `README.md`, `LICENSE`;
      `strip`; `tar -czf`; `sha256sum` sidecar. Adapt the file list:
      Spotlight has no capsule/watcher — stage `spotlight.service` and
      a new `packaging/spotlight.desktop` instead, and fix
      `spotlight.service` now (no `%h/muse-exp/…` path; use the
      installed prefix, e.g. `%h/.local/bin/spotlight`, or a
      `__BIN__`-style placeholder substituted by the installer like
      OpenDialogue's `.desktop` files).
- [ ] `.github/workflows/release.yml`: copy the shape — tag `v*` +
      `workflow_dispatch` triggers, `contents: write`, `ubuntu-24.04`,
      45 min timeout, apt list trimmed to Spotlight's GPUI deps
      (keep `xvfb` and `xvfb-run -a cargo test --release` if tests
      need a display), `dtolnay/rust-toolchain@stable`,
      `Swatinem/rust-cache@v2`, `./scripts/package-release.sh`,
      `actions/upload-artifact@v4` (`if-no-files-found: error`), and
      `softprops/action-gh-release@v2` gated on tags with
      `fail_on_unmatched_files: true`.
- [ ] `packaging/install.sh`: copy the two-mode design — local-tarball
      install (`--prefix` default `~/.local`, flags:
      `--skip-models` has no analogue; consider `--no-service` or keep
      the flag shape for parity) **and** the standalone bootstrap that
      resolves the latest release via the GitHub API, extracts, and
      re-runs. Fix the original's drift at copy time: generate or
      avoid the hardcoded fallback asset URL (prefer failing with a
      clear message, or bump it in the same commit as a version bump).
- [ ] Version discipline (the lesson of §5): bump `Cargo.toml` only,
      then tag `v<version>`; sweep the hand-written copies in the same
      change — site JSON-LD `softwareVersion`, `llms.txt` "Current
      release", installer fallback URL, README/site download-size
      claims, `sitemap.xml` `lastmod`.
- [ ] Accept (or consciously improve) "no signing": SHA-256 sidecar
      only is the OpenDialogue posture.

### Website (mirror 1:1, rename `opendialogue` → `spotlight`)
- [ ] Create the site as hand-written files under `docs/` — no
      generator, no build: `docs/index.html` (inline CSS/JS), self-hosted
      fonts in `docs/fonts/*.woff2`, `docs/shots/` screenshots,
      `docs/bg/` tile art if wanted, `docs/og.jpg` (1200x630),
      `docs/favicon.svg`, `docs/apple-touch-icon.png`.
      **Warning:** everything in `docs/` becomes public — move
      `visual-spec.md` out (or accept publishing it).
- [ ] `docs/index.html` essentials: canonical/OG/Twitter to the new
      domain, JSON-LD `SoftwareApplication` + `WebSite` + `FAQPage`,
      install terminal card with the `curl … | sh` one-liner and copy
      button, Download CTA → `…/releases/latest`, live GitHub star
      count, `prefers-reduced-motion` handling. Decide on analytics:
      PostHog snippet with `POSTHOG_KEY` var (events install_copied,
      download_clicked, github_clicked, faq_opened), or omit entirely —
      do not copy OpenDialogue's key.
- [ ] `docs/robots.txt` (allow-all incl. AI crawlers + sitemap line),
      `docs/sitemap.xml` (homepage URL + `lastmod`), `docs/llms.txt`
      (what-it-is / install / FAQ / links, with current-release line).
- [ ] Optional, as shipped upstream: `docs/admin.html` unlinked
      `noindex` analytics dashboard (same fonts, credentials typed
      into the page). Skip unless PostHog is adopted.
- [ ] `.github/workflows/deploy-site.yml` ("Deploy site"): push-to-main
      with `paths: ["docs/**", …]`, concurrency group, checkout@v4 +
      `cloudflare/wrangler-action@v3` running
      `pages deploy docs --project-name=spotlight --branch=main`
      with `CLOUDFLARE_API_TOKEN` / `CLOUDFLARE_ACCOUNT_ID` secrets.
- [ ] Cloudflare side (out of repo, do once): create Pages project
      `spotlight`, attach the custom domain (e.g.
      `spotlight.stepwise.studio`), add the two secrets to the GitHub
      repo. No `wrangler.toml`/`CNAME` needed — OpenDialogue has none.

### Publish sequence (the whole flow, end to end)
1. Bump `version` in `Cargo.toml`; sweep version copies (§6 above).
2. Commit; push `main` → site redeploys only if `docs/**` changed.
3. Tag `v<version>` and push the tag → Release workflow tests, packages
   (`spotlight-<version>-linux-x86_64.tar.gz` + `.sha256`), publishes the
   GitHub Release.
4. Verify: `curl -fsSL …/packaging/install.sh | sh` installs the new
   release; site Download button lands on `/releases/latest`.

## 7. Unresolved

- Live state was not verified: whether the GitHub repo actually has
  releases for v0.1.0/v0.1.1, whether the Cloudflare Pages project
  `opendialogue` and the custom domain are live, and whether the two
  Cloudflare secrets exist. Only repo files were inspected.
- Whether `docs/benchmarks.md` / `system-design.*` being publicly
  deployed is intentional was not determined (no statement in-repo).
- `docs/admin.html` middle sections (exact PostHog dashboard queries)
  were read at the head and tail only; its KPI/chart/breakdown purpose
  is clear, exact query definitions were not catalogued.
- `src/*.rs` application code was inventoried by path only; this
  blueprint covers shipping (site, release, packaging, polish), not
  app internals. `capsule/extension.js` beyond `metadata.json` was
  not read line-by-line.
