# Task F — overall product inspection (spotlight-ubuntu)

Read-only audit. Files read in full: `src/main.rs` (373 lines),
`src/view.rs` (432), `src/providers.rs` (896), `docs/visual-spec.md`,
plus GPUI/gpui-kit/gpui-component/gpui-base crate sources under
`~/.cargo/registry/src/index.crates.io-*/` to verify suspects.
No code was changed and no tests were run (read-only; a build would
write into `target/`).

## Ranked defects

### P0-1. Most glyph icons render blank: wrong asset bundle

- `src/main.rs:208` registers `gpui_kit::assets::Assets`. In
  gpui-kit-assets 0.13 that is the *default* bundle only: `build.rs`
  embeds just the paths listed in `default-icons.txt` (the
  `#[include = …]` list for `Assets`), while `AllAssets` embeds
  `icons/**/*.svg`.
- `src/view.rs:56-80` `kind_icon` returns "icons/zap.svg" (Sys
  fallback, incl. sleep), lock, camera, terminal, power,
  rotate-ccw, log-out, wifi, bluetooth, layout-grid and calculator.
  Verified against `default-icons.txt`: only moon, settings,
  search, folder, file and globe are in the default bundle; all
  the others are NOT. The files exist in the full catalog, so
  `svg().path(…)` (`view.rs:118-122`) loads nothing and GPUI
  paints an empty tile. This exactly matches the report:
  moon/gear(settings)/search render; zap/lock/camera/terminal
  blank. App fallback tiles (layout-grid, view.rs:69) and the
  calculator tile (view.rs:77) are blank too.
- Fix: `.with_assets(gpui_kit::assets::AllAssets)` at main.rs:208
  (export verified: gpui-kit lib.rs:179 re-exports
  `gpui_kit_assets as assets`, native_assets pub-uses `AllAssets`),
  or compose `Assets` with `icon_assets!(…)` listing the ~11
  needed names to keep the binary small.

### P0-2. Up/Down arrows never move the selection

- Bindings: main.rs:221-225 binds up/down/escape in context
  "Spotlight"; view.rs:418 sets `.key_context("Spotlight")` on the
  root div; handlers view.rs:424-429.
- The focused Input element carries the deeper key context "Input"
  (gpui-base `src/input/base/state.rs:5744` `.key_context(CONTEXT)`,
  CONTEXT="Input" :169), where up/down are bound to MoveUp/MoveDown
  (state.rs:224-225). GPUI keymap precedence sorts by context
  depth first (gpui-fast `keymap.rs` `resolve_bindings_for_input`:
  `depth_b.cmp(depth_a).then(ix_b.cmp(ix_a))`), so Input wins.
- The Input up/down handlers (`input/base/movement.rs:396-410`,
  `up`/`down`) do NOT call `cx.propagate()`, so GPUI dispatch
  stops and the Spotlight SelectUp/SelectDown bindings are never
  dispatched (dispatch loop in gpui-fast `window.rs`
  `dispatch_key_event`: returns when `!cx.propagate_event`).
  Arrows only move the text caret (to line start/end).
- Escape works by luck of a different path: Input's `escape()`
  (state.rs:2678ff) ends with `cx.propagate()` when
  `clean_on_escape` is false (the default; the view never sets
  it), so dispatch continues to CloseLauncher. But if IME
  composing, a hover popover, touch selection or multi-cursor is
  active, the first Escape is consumed by the input and the
  launcher does not close.
- Enter is fine functionally (PressEnter event subscription,
  view.rs:165), except the pattern ignores `secondary`/`shift`
  flags (gpui-base `InputEvent::PressEnter { secondary, shift }`,
  state.rs:147), so Shift+Enter/Ctrl+Enter also launch.
- Fix: rebind the same keys in the "Input" context *after*
  `gpui_kit::init(cx)` (main.rs:210 registers the Input bindings;
  main.rs:221 bind_keys runs later, so at equal depth the later
  binding index wins): add `KeyBinding::new("up", SelectUp,
  Some("Input"))` and the down equivalent, keeping the Spotlight
  ones. Alternatively intercept on_key_down in capture phase.
  Decide and document two-stage Escape (clear selection first,
  then close) or force close.

### P0-3. Results 9+ are unreachable: no scroll, selection capped

- `providers.rs` builds up to 1 calc + 6 apps (`take(6)`,
  :601) + 6 files (:618) + 5 sys (:639) + 1 web fallback (:643)
  = 19 hits.
- `view.rs:18` `MAX_ROWS = 8`; `visible()` = min(len, 8)
  (:248-250); render `.take(MAX_ROWS)` (:310);
  `move_selection` wraps within `visible()` (:252-260) — so
  arrow keys wrap 1..8 and never reach hits 9-19.
- The list container is `overflow_hidden()` with `flex_1().min_h_0()`
  (view.rs:399); there is no scroll element, ScrollHandle, or
  wheel handler anywhere in view.rs. Mouse hover/click also only
  cover rendered rows.
- `docs/visual-spec.md:18` says "Max visible rows 8, then scroll"
  — the scroll half is unimplemented.
- Fix: keep all hits, add a scroll offset + `overflow_y_scroll`
  with a ScrollHandle (or manual offset state), select over
  `hits.len()`, scroll the selected row into view on every
  `move_selection`, and keep `desired_height` based on
  `visible()` (already correct). Simpler acceptable variant:
  merge-rank and cap total hits at 8 in `build_hits`.

### P0-4. Search input clipped / wrong chrome inside the 56px header

- view.rs:381-387: `Input::new(&self.input).h_full().text_size(px(17.0))`
  inside `div().flex_1().min_w_0()` (no height) in an
  `items_center` 56px header (view.rs:364-373).
- gpui-component Input defaults are `appearance: true`,
  `bordered: true` (input/input.rs:352,357): the stock input
  paints its own background, border and focus ring inside the
  borderless panel header. Medium size adds `input_py` = 8px top+
  bottom (sizing.rs:158-166) and `input_h` h_8 (sizing.rs:281ff),
  and the render forces `.line_height(LINE_HEIGHT)` with
  LINE_HEIGHT = 1.25rem = 20px (input.rs:681,928) *before*
  `refine_style` (:951) applies the caller's 17px text — 17px
  type in a 20px line box, plus 16px of vertical padding and a
  border, inside a wrapper whose height is auto (h_full of an
  auto-height flex item collapses to content). Descenders/
  baselines sit at the bottom edge of the input's own box; this
  is the clipping the user sees. Exact pixel culprit (line box vs
  wrapper collapse vs font fallback) needs a screenshot to
  confirm — see Unresolved.
- Fix: `Input::new(…).appearance(false).bordered(false)` (or
  `.focus_bordered(false)`), drop `h_full()` or give the wrapper
  an explicit `h(px(56.0))`, zero the vertical padding via the
  style refinement (`.py(px(0.0))` — caller refinement is applied
  last at input.rs:951), and set an explicit line height that
  fits 17px type (e.g. `.line_height(px(28.0))` through Styled).
  Re-check visually at 100/125/150% display scale.

### P1-5. Window::resize vs is_resizable=false — suspect refuted in GPUI, fragile at the compositor

- Suspect (1) as stated is wrong for GPUI itself: main.rs:148 sets
  `is_resizable = false`, but `Window::resize` (gpui-fast
  window.rs:3550) calls the platform resize unconditionally; only
  interactive drag-resize `start_window_resize` is gated on the
  flag (:3132). The Wayland platform resize (gpui-fast-linux
  wayland/window.rs:1800) calls `xdg_surface.set_window_geometry`
  (:433-438) with the 20px shadow inset accounted for, then
  spawns the buffer resize. `is_resizable` is not passed to the
  Wayland window at all.
- Remaining risk is real but outside GPUI: on Wayland the
  compositor (Mutter) owns toplevel size — it may answer a resize
  with a configure of a different size, and GPUI adopts the
  compositor size (wayland/window.rs:1155). The app has no
  fallback and no logging, so if growth appears ignored that is
  compositor behaviour, not the flag. Verify with
  `WAYLAND_DEBUG=client` when reproducing (the spec already
  verified the initial 720x56 compact rect this way,
  visual-spec.md:40-41). Setting `is_resizable = true` would only
  re-enable user drag-resize, which a launcher does not want.
- Related smaller defects: height changes are instant jumps with
  no animation (view.rs:224-234; motion is TODO in visual-spec
  :32-33); and `desired_height` budgets LIST_PAD_V=12px total
  (view.rs:27,41) while the rendered list has only `pt(px(6.0))`
  and no bottom padding (view.rs:297) — 6px of slack hides at the
  bottom inside the overflow-hidden container (:399), so the
  last row sits tight against the footer divider.

### P1-6. Toggle/focus behaviour (suspect 4): recreate works, focus-loss missing

- Toggle destroys and recreates the window every time
  (main.rs:126-129 `window.remove_window()`, then open at
  :166-168) rather than hide/show. New windows get `focus: true`
  (main.rs:150) and the view focuses the input (view.rs:172-173),
  so raise/focus on open is handled by recreation. Cost: full
  window + first-frame rebuild per open, visible flicker, and
  the 40ms socket poll adds latency (main.rs:228-231).
- There is NO close-on-focus-loss: no on_focus_out / inactive
  handler in view.rs. Clicking away leaves the launcher floating
  over other windows until toggled again.
- Stale-handle path exists (main.rs:137-138 falls through to open
  fresh) and slot bookkeeping after close (view.rs:262-267) is
  consistent. Rapid double-toggle is serialised by the single
  poll loop awaiting each toggle.
- Fix: add focus-loss close (or hide/show with `activate_window`
  on toggle instead of destroy/recreate); keep recreation only
  if flicker is acceptable.

### P1-7. Empty-query shrink path (suspect 6): code correct, UX abrupt

- Shrink path verified: any InputEvent except PressEnter triggers
  `rebuild` (view.rs:163-171) → `apply_height` computes compact
  height when `q.trim().is_empty()` (view.rs:225-226;
  `desired_height(true, _)` = HEADER_H + 2*inset, view.rs:36-44)
  and resizes when the delta exceeds 0.5px (:229-233). Clearing
  the text therefore shrinks to the 56px panel in code; any
  failure to shrink on screen is the compositor-resize question
  in P1-5, not missing logic.
- Side effects worth fixing with it: rebuild also fires on Focus
  and Blur events (InputEvent has only Change/PressEnter/Focus/
  Blur) and unconditionally resets `selected = 0` (:215), so
  refocusing the input loses the selection; typing the first
  character jumps the window 96px → ~194px in one frame.

### P1-8. Index scan cost, caps and stale-index UX (suspect 8)

- Scan runs once at daemon start on a worker thread (main.rs:
  188-201; providers.rs:44-48,50-86) and is NEVER refreshed: no
  rescan on toggle, no mtime/watch. Apps or files installed while
  the daemon runs are invisible until restart. There is also no
  "/usr/local/share/applications" in the app dirs (providers.rs:
  53-62).
- Walk caps: depth > 5 stops (providers.rs:89), file count cap
  60,000 checked at :89/:96 — depth-first sorted order means the
  cap silently keeps alphabetically-early trees and drops the
  rest. `SKIP_DIRS` (providers.rs:38-41) contains
  ".local/share/Trash", which can never equal a single directory
  name at the check site (:104) — dead entry (dot-dirs are
  already skipped by `starts_with('.')` there).
- Per-keystroke cost on the UI thread: `build_hits` fuzzy-scores
  every file (up to 60k) on every InputEvent (providers.rs:
  605-617; view.rs:212-218). `fuzzy_score` allocates two lowered
  `Vec<char>` per call and lowercases again for the substring
  bonus (providers.rs:267-294) — up to ~180k allocations per
  keystroke burst. This is a plausible source of typing jank.
- Scan cost itself is dominated by icon resolution: a missing
  icon costs ~56 exists() stats (scalable pass, providers.rs:
  222-232) plus up to ~896 (size pass, :233-247) per app, all
  before the index is usable.
- Stale/empty UX: while scanning, `indexing` text exists
  (view.rs:288-295) but is only rendered inside the results list,
  which is hidden for an empty query (compact, view.rs:362,397)
  — on first open the user sees a bare search box with no hint
  and no indexing state. Typing during the scan silently returns
  only calc/sys/web hits. The 250ms poll (view.rs:192-208) does
  rebuild when the scan lands.
- Icon decode also runs synchronously in `rebuild` via
  `ensure_icons` (view.rs:216,237-246); `decode_icon`
  (view.rs:127-136) misdetects XPM (resolved at providers.rs:249)
  as PNG, and decodes full-size SVGs for a 28px tile.
- Fix: precompute lowercased names in the index; debounce or
  move matching off the UI thread; rescan lazily (e.g. when the
  daemon has been up > N minutes or on toggle); show the
  indexing/empty hint in compact mode too; cap or parallelise
  icon resolution and cache negative results.

### P2-9. Gaps vs docs/visual-spec.md (suspect 9)

Implemented faithfully: 720px panel width (view.rs:23,34; main.rs:
159-164), 16px radius (main.rs:219; view.rs:391), 56px header,
52px two-line rows, selected-row rgba(255,255,255,0.10)
(view.rs:323), 1px borders, panel bg (view.rs:394, hsla 0.10@0.82
vs spec rgb(28,28,30)@0.82-0.92 — close), centred/top-anchored
placement (main.rs:160-164), height formula (view.rs:36-44).

Missing or off-spec:
- Scroll after 8 rows — missing (P0-3; spec :18).
- Footer keycaps (spec :21) — plain text "↑↓ navigate ↵ open
  esc close" (view.rs:412), no keycap styling, and it does not
  name the selected item's action (spec "worth stealing" :47).
- Top highlight 1px inset rgba(255,255,255,0.18) (spec :26) —
  absent; only the uniform border (view.rs:393).
- Motion: open fade+scale, ~180ms height growth (spec :32-33) —
  absent, instant resize.
- Tahoe browse icons + Alt+1..4, right-aligned accessories,
  clipboard view (spec :45-49) — absent; no alt-1..4 bindings
  anywhere (main.rs:221-225 binds only escape/up/down). Row
  subtitles are fixed strings ("Application", the full file
  path) (providers.rs:658-662,622).
- Placeholder at white 30% (spec :16) — not set in code; the
  Input paints theme placeholder colours (view.rs:160 sets only
  the placeholder text).
- Header icon gap is 12px (view.rs:368), spec says 10px (:15).
- Destructive sys actions (sleep/lock/logout/reboot/poweroff,
  providers.rs:751-773) execute immediately on Enter with no
  confirmation step.
- Font: theme sets "SF Pro"/"SF Mono" (main.rs:217-218), which
  stock Ubuntu almost certainly lacks — silent fallback metrics
  will differ from every spec measurement.

### P2-10. Smaller defects found in passing

- Row element ids are `kind:title` (view.rs:315) with no index —
  two files with the same name in different folders collide.
- Selected row gains a 1px border only when selected
  (view.rs:322-326) — 1-2px content shift on selection change.
- `rebuild` resets selection to 0 on every InputEvent incl.
  Focus/Blur (view.rs:163-171,215).
- `calc` gate: the per-char allowlist re-evaluates
  `lower.starts_with("sqrt")`/`starts_with('p')` per character
  (providers.rs:317-320); the parser rejects unknown idents, so
  this is wasteful rather than wrong.
- `clean_exec` splits on whitespace before quote handling
  (providers.rs:157-163), partially undoing `split_exec`
  (:166-191) for quoted Exec args.
- `parse_desktop` Name guard `!k.contains('_')` is dead code —
  the match arm `"Name"` already excludes `Name[xx_XX]` keys
  (providers.rs:137).
- No tests were run for this audit (read-only). The existing
  tests at providers.rs:815-896 include machine-dependent icon
  assertions (`resolve_icon("google-chrome")`, :851) that will
  fail on machines without Chrome.

## Verdicts on the nine named suspects

1. Resize vs is_resizable=false — REFUTED in GPUI (P1-5); residual
   compositor risk only.
2. Input clipped in 56px header — CONFIRMED as code facts (P0-4);
   exact pixel mechanism needs a screenshot.
3. Blank sys glyphs — CONFIRMED, root cause is the asset bundle
   (P0-1), not svg() usage; svg() calls are correct.
4. Toggle raise/focus — works by destroy/recreate (main.rs:126-168,
   :150; view.rs:172-173); missing focus-loss close (P1-6).
5. >8 results unreachable — CONFIRMED (P0-3).
6. Empty-query shrink — code path CORRECT (P1-7); visual failure,
   if any, is P1-5 compositor behaviour.
7. Escape/Enter/arrows vs InputState — arrows BROKEN (P0-2);
   Escape works via Input's propagate fallback except when the
   input consumes it (IME/selection/multi-cursor); Enter works,
   Shift/Ctrl+Enter also launch.
8. Index scan cost/caps/stale UX — CONFIRMED problems (P1-8):
   one-shot scan, 60k/depth-5 silent truncation, ~950-stat icon
   misses, per-keystroke 60k fuzzy scan on UI thread, indexing
   hint invisible in compact mode.
9. Missing vs visual-spec — scroll, keycap footer, top highlight,
   motion, Alt+1..4/browse/clipboard/accessories, placeholder
   30% (P2-9).

## Acceptance checklist for "finished product" (OpenDialogue-grade)

Build and behaviour:
- [ ] All sys/file/calc/app-fallback tiles render their glyph
      (zap, lock, camera, terminal, power, rotate-ccw, log-out,
      wifi, bluetooth, layout-grid, calculator) — P0-1 fixed and
      verified by screenshot.
- [ ] Up/Down move the selection through ALL hits (19 max),
      wrap-around behaviour decided and consistent; selection
      stays visible (scrolls into view); mouse hover/click/wheel
      agree with keyboard selection — P0-2, P0-3 fixed.
- [ ] Typing in the 56px header: text fully visible, baseline
      centred, no clipped descenders, no inner bordered box;
      placeholder legible at spec white-30% — P0-4 fixed,
      checked at 100/125/150% scale.
- [ ] Grow on first character and shrink on clearing text both
      observed on the real compositor (WAYLAND_DEBUG=client
      shows client-requested sizes accepted); no jump-cut list
      rows or footer clipping at any hit count 0..19.
- [ ] Escape closes from every state (IME composing, text
      selected, multi-cursor) or the two-stage behaviour is
      intentional and documented; Shift+Enter does not launch;
      Enter with zero hits is a safe no-op or web fallback —
      decided and tested.
- [ ] Toggle: open is flicker-light (ideally hide/show, not
      recreate), input focused and ready to type immediately,
      second toggle raises/closes predictably, clicking away
      dismisses (or documented not to), WM-closed window recovers.
- [ ] Index: a newly installed app and a new file appear without
      daemon restart (rescan trigger works); indexing state is
      visible in compact mode; typing stays responsive (no
      per-keystroke jank) with a 60k-file home; scan completes in
      a bounded, measured time.
- [ ] Destructive actions (sleep/lock/logout/reboot/poweroff)
      require an explicit confirmation step.
- [ ] `cargo test` passes on a clean Ubuntu machine (no
      machine-specific icon assertions).

Visual-spec parity:
- [ ] Footer shows real keycaps and names the selected item's
      primary action; top inset highlight present; open/height
      motion implemented (~160-180ms) or explicitly waived.
- [ ] Alt+1..4 category browse (or waived), right-side row
      accessories, placeholder/gap/border tokens match
      visual-spec values within tolerance.
- [ ] Font stack resolved: either ship/embed the intended font
      or re-measure the spec against the actual Ubuntu fallback.

## Unresolved (needs runtime evidence)

- Exact pixel mechanism of the input clipping (P0-4): line-box
  vs auto-height wrapper vs fallback-font metrics — needs a
  screenshot or a headless render capture.
- Whether Mutter honours programmatic Window::resize growth for
  this window in practice (P1-5) — needs WAYLAND_DEBUG=client
  trace during typing; GPUI code does not block it.
- Whether `focus.focus(window, cx)` at view.rs:173 reliably lands
  before the first frame (focus during window construction) —
  needs a keystroke-after-open runtime check.
- Typing latency with a real ~60k-file index (P1-8) — estimated
  from allocation counts, not measured.
- Test suite status — not run (read-only task).

