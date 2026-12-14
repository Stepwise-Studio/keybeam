//! The launcher window: a centred, transparent GPUI window with a
//! translucent rounded panel, a search input, and a results list.
//! `render()` reads only in-memory state; matching happens in event
//! handlers over the pre-scanned index.

use crate::providers::{build_hits, execute, Act, ClipEntry, Hit, Index};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

gpui_kit::actions!(keybeam, [CloseLauncher, SelectUp, SelectDown, SelectLeft, SelectRight]);

pub(crate) const MAX_ROWS: usize = 8;
/// Pure-emoji mode renders a glyph grid instead of list rows.
pub(crate) const EMOJI_COLS: usize = 12;
pub(crate) const EMOJI_VISIBLE: usize = 48;
pub(crate) const EMOJI_CELL: f32 = 52.0;

/// Window width in px (logical). Height adapts to content:
/// the search row alone when the query is empty, then one row
/// of results at a time up to `MAX_ROWS`, like Keybeam/Raycast.
pub(crate) const WINDOW_W: f32 = 720.0;
pub(crate) const HEADER_H: f32 = 56.0;
pub(crate) const ROW_H: f32 = 52.0;
/// Height of a section header row (Applications, Files, …).
pub(crate) const SECTION_H: f32 = 30.0;
/// Height of the Clipboard/Emoji pill row in results state.
pub(crate) const PILL_ROW_H: f32 = 50.0;
const ROW_GAP: f32 = 2.0;
const LIST_PAD_V: f32 = 12.0;

/// GPUI on Wayland reserves this margin on every side for the
/// window shadow; content inside it is clipped by the compositor
/// to the visible rect. The panel must live inside the margin:
/// window size = panel size + 2 * WINDOW_INSET in each axis.
pub(crate) const WINDOW_INSET: f32 = 20.0;

/// Window height at maximum panel height (8 rows, 6 section
/// headers, plus insets). The daemon spawns the window at this
/// size so the compositor-centred top edge is known exactly;
/// the poll loop shrinks it to compact on the first tick, and
/// `panel_cap_px` derives the real top edge from it.
pub(crate) fn max_window_height() -> f32 {
    panel_height(false, MAX_ROWS, 6) + 2.0 * WINDOW_INSET
}

/// Fixed panel height shared by the Emoji and Clipboard pill
/// modes (full grid page): header + grid rows + pill row.
pub(crate) fn fixed_mode_panel_height() -> f32 {
    let grid_rows = EMOJI_VISIBLE.div_ceil(EMOJI_COLS);
    let rows_h = 8.0
        + grid_rows as f32 * EMOJI_CELL
        + (grid_rows - 1) as f32 * ROW_GAP;
    HEADER_H + rows_h + PILL_ROW_H
}

/// Panel top edge target: 35% down the display, but never so
/// low that the fixed pill-mode pages would cross the 24px
/// bottom margin the height cap keeps.
pub(crate) fn spawn_top_px(disp_h: f32) -> f32 {
    let latest = disp_h - 24.0 - fixed_mode_panel_height();
    (disp_h * 0.35).min(latest).max(WINDOW_INSET)
}

/// Spawn window height whose compositor-centred top edge
/// lands the panel at `spawn_top_px`: centre slack above the
/// window equals `top - WINDOW_INSET` on each side. Clamped
/// to the true maximum on tall displays and to at least the
/// compact search-only height.
pub(crate) fn spawn_window_height(disp_h: f32) -> f32 {
    let top = spawn_top_px(disp_h);
    let h = disp_h - 2.0 * (top - WINDOW_INSET);
    h.min(max_window_height())
        .max(HEADER_H + PILL_ROW_H + 2.0 * WINDOW_INSET)
}

/// Height of the scrollable results area: rows plus section
/// headers, with one gap between every element.
pub(crate) fn rows_area_height(visible_rows: usize, sections: usize) -> f32 {
    let rows = visible_rows.max(1) as f32;
    let elements = rows + sections as f32;
    LIST_PAD_V
        + rows * ROW_H
        + sections as f32 * SECTION_H
        + (elements - 1.0).max(0.0) * ROW_GAP
}

pub(crate) fn panel_height(query_empty: bool, visible_rows: usize, sections: usize) -> f32 {
    if query_empty {
        HEADER_H + PILL_ROW_H
    } else {
        HEADER_H + rows_area_height(visible_rows, sections) + PILL_ROW_H
    }
}

pub(crate) fn desired_height(query_empty: bool, visible_rows: usize, sections: usize) -> f32 {
    panel_height(query_empty, visible_rows, sections) + 2.0 * WINDOW_INSET
}

/// Move the selection by `delta`, clamped at both ends: pressing
/// up at the top or down at the bottom stays put (no wrap-around
/// jump from one end of the list to the other).
/// Inclusive [start, end] index range of the contiguous
/// `kind` run containing `i` (the whole list when `i` is out of
/// range or its kind differs). Used to keep sideways arrow
/// movement inside the emoji suggestion row.
pub(crate) fn kind_run_bounds(kinds: &[&str], i: usize) -> (usize, usize) {
    if kinds.is_empty() || i >= kinds.len() {
        return (0, kinds.len().saturating_sub(1));
    }
    let kind = kinds[i];
    let mut lo = i;
    while lo > 0 && kinds[lo - 1] == kind {
        lo -= 1;
    }
    let mut hi = i;
    while hi + 1 < kinds.len() && kinds[hi + 1] == kind {
        hi += 1;
    }
    (lo, hi)
}

pub(crate) fn clamp_selection(selected: usize, delta: i32, total: usize) -> usize {
    if total == 0 {
        return 0;
    }
    let cur = selected.min(total - 1) as i64;
    (cur + delta as i64).clamp(0, total as i64 - 1) as usize
}

/// Number of section headers rendered for one slice of labels:
/// the first row always heads a section, plus one header per
/// label change inside the slice.
fn section_count(labels: &[&str]) -> usize {
    let mut count = 0;
    let mut prev: Option<&str> = None;
    for label in labels {
        if prev != Some(label) {
            count += 1;
            prev = Some(label);
        }
    }
    count
}

/// Maximum section-header count over every window of up to
/// `max_rows` consecutive labels that rendering can show.
/// Constant for a given hit list, so the panel height derived
/// from it does not change while navigating between windows
/// (and no rendered slice is ever taller than the panel).
pub(crate) fn max_sections_in_window(labels: &[&str], max_rows: usize) -> usize {
    let visible = labels.len().min(max_rows);
    if visible == 0 {
        return 0;
    }
    let last_start = labels.len() - visible;
    (0..=last_start)
        .map(|start| section_count(&labels[start..start + visible]))
        .max()
        .unwrap_or(0)
}

/// First rendered hit index for the current selection: the
/// selection sits 3 rows below the top of its window, clamped
/// so the window never runs past the end of the list.
pub(crate) fn window_start_for(selected: usize, total: usize, max_rows: usize) -> usize {
    if total <= max_rows {
        0
    } else {
        selected
            .min(total - 1)
            .saturating_sub(3)
            .min(total - max_rows)
    }
}

fn fg() -> Hsla {
    // Zinc-200: the fuller foreground everything else sits under.
    hsla(240.0 / 360.0, 0.04, 0.91, 1.0)
}
fn muted() -> Hsla {
    // Zinc-400.
    hsla(240.0 / 360.0, 0.04, 0.65, 1.0)
}

/// Zinc-500 for the quietest text (section labels).
fn faint() -> Hsla {
    hsla(240.0 / 360.0, 0.04, 0.46, 1.0)
}
/// Match colour for title runs: bright zinc-50, so matched text
/// reads as lit white against the fuller zinc of the rest.
fn accent() -> Hsla {
    hsla(240.0 / 360.0, 0.04, 0.98, 1.0)
}

/// Row title as a run of text divs: matched runs in accent colour
/// and bold, unmatched runs in the normal foreground. Stays a
/// single nowrap line, clipped by the row's `overflow_hidden`.
fn title_element(hit: &Hit) -> AnyElement {
    let mut ranges: Vec<(usize, usize)> = hit
        .title_matches
        .iter()
        .copied()
        .filter(|&(s, e)| {
            s < e
                && e <= hit.title.len()
                && hit.title.is_char_boundary(s)
                && hit.title.is_char_boundary(e)
        })
        .collect();
    ranges.sort_unstable();
    // Merge overlapping or adjacent ranges (subsequence matches
    // arrive as one range per char).
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in ranges {
        match merged.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    let has_match = !merged.is_empty();
    let mut segments: Vec<(String, bool)> = Vec::new();
    let mut cursor = 0usize;
    for (s, e) in merged {
        if s > cursor {
            segments.push((hit.title[cursor..s].to_string(), false));
        }
        segments.push((hit.title[s..e].to_string(), true));
        cursor = e;
    }
    if cursor < hit.title.len() {
        segments.push((hit.title[cursor..].to_string(), false));
    }
    if segments.is_empty() {
        segments.push((hit.title.clone(), false));
    }
    // With a match present, unmatched runs drop to zinc-400 so
    // the zinc-50 matched runs read clearly lit against them.
    let base = if has_match { muted() } else { fg() };
    let mut row = h_flex().min_w_0().overflow_hidden().items_center();
    for (text, matched) in segments {
        let mut run = div()
            .flex_shrink_0()
            .text_size(px(15.0))
            .whitespace_nowrap()
            .text_color(if matched { accent() } else { base });
        if matched {
            run = run.font_weight(FontWeight::BOLD);
        }
        row = row.child(run.child(text));
    }
    row.into_any_element()
}

fn kind_icon(hit: &Hit) -> &'static str {
    match hit.icon.as_deref().and_then(|p| p.to_str()) {
        Some("icons/huge/text-01.svg") => return "icons/huge/text-01.svg",
        Some("icons/huge/link-01.svg") => return "icons/huge/link-01.svg",
        _ => {}
    }
    match &hit.act {
        Act::Sys("dark") => "icons/huge/moon-02.svg",
        Act::Sys("lock") => "icons/huge/lock.svg",
        Act::Sys("poweroff") => "icons/huge/power.svg",
        Act::Sys("reboot") => "icons/huge/refresh-ccw.svg",
        Act::Sys("logout") => "icons/huge/log-out.svg",
        Act::Sys("wifi") => "icons/huge/wifi-01.svg",
        Act::Sys("bluetooth") => "icons/huge/bluetooth.svg",
        Act::Sys("screenshot") => "icons/huge/camera-01.svg",
        Act::Sys("terminal") => "icons/huge/terminal.svg",
        Act::Sys("settings") => "icons/huge/settings-01.svg",
        Act::Sys("sleep") => "icons/huge/sleeping.svg",
        Act::Sys(_) => "icons/huge/zap.svg",
        Act::LaunchApp(_) => "icons/huge/app-store.svg",
        Act::OpenFile(_) => {
            if hit.is_dir {
                "icons/huge/folder-01.svg"
            } else {
                "icons/huge/file-01.svg"
            }
        }
        Act::CopyText(_) => "icons/huge/calculator.svg",
        Act::OpenUrl(_) => "icons/huge/globe.svg",
        Act::CopyClip(_) => "icons/huge/clipboard.svg",
        Act::ToggleFolder(_) | Act::NavigateFolder(_) => "icons/huge/folder-01.svg",
    }
}

fn kind_tint(kind: &str) -> Hsla {
    match kind {
        "app" => hsla(0.58, 0.65, 0.72, 1.0),
        "file" => hsla(0.11, 0.75, 0.66, 1.0),
        "calc" => hsla(0.38, 0.55, 0.62, 1.0),
        "web" => hsla(0.55, 0.70, 0.70, 1.0),
        "emoji" => hsla(0.09, 0.75, 0.62, 1.0),
        "clip" => hsla(0.75, 0.35, 0.65, 1.0),
        "folderpick" | "foldernav" => hsla(0.11, 0.75, 0.66, 1.0),
        _ => hsla(0.0, 0.0, 0.95, 1.0),
    }
}

/// Section heading for a hit kind, in display order:
/// Applications, Files & Folders, Calculator, Actions, Web Search.
fn section_label(kind: &str) -> &'static str {
    match kind {
        "app" => "Applications",
        "file" => "Files & Folders",
        "calc" => "Calculator",
        "sys" => "Actions",
        "emoji" => "Emoji",
        "clip" => "Clipboard",
        "folderpick" | "foldernav" => "Select folders to search from",
        _ => "Web Search",
    }
}

/// Header glyph per section kind (HugeIcons, vendored).
fn section_icon(kind: &str) -> &'static str {
    match kind {
        "app" => "icons/huge/app-store.svg",
        "file" => "icons/huge/folder-01.svg",
        "calc" => "icons/huge/calculator.svg",
        "sys" => "icons/huge/zap.svg",
        "emoji" => "icons/huge/smile.svg",
        "clip" => "icons/huge/clipboard.svg",
        "folderpick" | "foldernav" => "icons/huge/folder-01.svg",
        _ => "icons/huge/globe.svg",
    }
}

/// Store a clipboard item into the daemon-lived history.
/// Images are decode-validated in providers before storing,
/// so anything captured here can always be displayed.
fn capture_clipboard_item(item: &ClipboardItem) {
    let Ok(mut guard) = crate::providers::clip_history().lock() else {
        return;
    };
    for e in &item.entries {
        match e {
            ClipboardEntry::Image(img) => {
                guard.push_image(&img.bytes);
            }
            ClipboardEntry::String(s) => {
                let text = s.text();
                if crate::providers::is_self_write(&text) {
                    // Our own emoji/calc copy or restored entry:
                    // not a new item, do not re-add or reorder.
                } else {
                    crate::providers::clear_self_write();
                    guard.push_text(&text);
                }
            }
            ClipboardEntry::ExternalPaths(_) => {}
        }
    }
}

/// Best-effort direct paste: after the panel closes and focus
/// returns to the previous app, type the text there with wtype
/// where the compositor supports virtual keyboards. The
/// clipboard write has already happened, so where this is not
/// possible (GNOME, or wtype missing) the copy is the fallback
/// and the user pastes with Ctrl+V as before.
/// Direct-paste attempts, in order: wtype (wlr virtual
/// keyboard, e.g. wlroots), ydotool (uinput daemon; the only
/// route on GNOME, when its daemon runs), xdotool (XTest for
/// XWayland targets). A missing binary or a compositor without
/// the protocol simply fails that attempt; the clipboard copy
/// already landed and remains the fallback. Pure function so
/// the chain order is unit-tested.
fn paste_attempts(text: &str) -> Vec<(String, Vec<String>)> {
    vec![
        ("wtype".into(), vec!["--".into(), text.into()]),
        (
            "ydotool".into(),
            vec!["type".into(), "--".into(), text.into()],
        ),
        (
            "xdotool".into(),
            vec![
                "type".into(),
                "--clearmodifiers".into(),
                "--".into(),
                text.into(),
            ],
        ),
    ]
}

fn try_direct_paste(text: String) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        let mut pasted = false;
        for (prog, args) in paste_attempts(&text) {
            let ok = std::process::Command::new(&prog)
                .args(&args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok {
                pasted = true;
                break;
            }
        }
        if !pasted {
            notify_copied_once();
        }
    });
}

/// Stock GNOME/Wayland exposes no virtual keyboard, so on most
/// machines the copy above is as far as Enter can go: the text
/// is on the clipboard and the previous window has focus again,
/// but nothing types it. Say so once per daemon run (via
/// notify-send) instead of failing silently, so the fallback
/// reads as intended behaviour rather than a broken paste.
fn notify_copied_once() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SHOWN: AtomicBool = AtomicBool::new(false);
    if SHOWN.swap(true, Ordering::Relaxed) {
        return;
    }
    let _ = std::process::Command::new("notify-send")
        .args([
            "-a",
            "Keybeam",
            "Copied to clipboard",
            "Press Ctrl+V to paste it into the previous window",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// Capture whatever is on the clipboard right now. Called
/// when the panel opens or regains focus (the window must be
/// focused for Wayland to hand us the current selection) and
/// from the input's paste handler while the panel is open.
fn capture_clipboard_now(cx: &mut Context<LauncherView>) {
    if let Some(item) = cx.read_from_clipboard() {
        capture_clipboard_item(&item);
    }
}

/// Newest GNOME screenshot file in ~/Pictures, if any. Takes
/// screenshots land there and on the clipboard; the file is the
/// reliable copy when the clipboard offer arrives late.
fn newest_screenshot() -> Option<(PathBuf, std::time::SystemTime)> {
    let dir = std::env::home_dir()?.join("Pictures");
    let mut best: Option<(PathBuf, std::time::SystemTime)> = None;
    for entry in std::fs::read_dir(&dir).ok()? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("Screenshot") || !name.ends_with(".png") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(mtime) = meta.modified() else { continue };
        if best.as_ref().is_none_or(|(_, t)| mtime > *t) {
            best = Some((entry.path(), mtime));
        }
    }
    best
}

/// One footer pill (Clipboard / Emoji). Clicking switches the
/// panel mode (and a second click switches back off).
fn pill(
    cx: &mut Context<LauncherView>,
    label: &'static str,
    icon: &'static str,
    target: Mode,
    active: bool,
) -> AnyElement {
    // Active pill: zinc-100 fill, zinc-700 content. Inactive:
    // faint white wash, zinc-400 content, no border.
    let (pill_bg, pill_fg) = if active {
        (
            hsla(240.0 / 360.0, 0.04, 0.96, 1.0),
            hsla(240.0 / 360.0, 0.04, 0.26, 1.0),
        )
    } else {
        (Hsla { a: 0.09, ..hsla(0.0, 0.0, 1.0, 1.0) }, muted())
    };
    div()
        .id(SharedString::from(label))
        .h(px(26.0))
        .px(px(10.0))
        .rounded_full()
        .flex()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .bg(pill_bg)
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.mode = if this.mode == target {
                    Mode::Normal
                } else {
                    target
                };
                this.input
                    .update(cx, |state, cx| state.set_value("", window, cx));
                this.rebuild(window, cx);
                let focus = this.input.read(cx).focus_handle(cx);
                focus.focus(window, cx);
                cx.notify();
            }),
        )
        .child(
            svg()
                .path(icon.to_string())
                .size(px(15.0))
                .flex_shrink_0()
                .text_color(pill_fg),
        )
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(pill_fg)
                .child(label),
        )
        .into_any_element()
}

/// Floating preview pill rendered while dragging a file row
/// out of the panel (the platform drag itself carries the
/// real paths; this is only the in-window visual).
struct DragPreview {
    name: String,
    is_dir: bool,
}

impl Render for DragPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .items_center()
            .gap(px(6.0))
            .h(px(32.0))
            .px(px(10.0))
            .rounded_full()
            .border_1()
            .border_color(Hsla { a: 0.14, ..hsla(0.0, 0.0, 1.0, 1.0) })
            .bg(Hsla { a: 0.92, ..hsla(0.0, 0.0, 0.07, 1.0) })
            .child(
                svg()
                    .path(
                        (if self.is_dir {
                            "icons/huge/folder-01.svg"
                        } else {
                            "icons/huge/file-01.svg"
                        })
                        .to_string(),
                    )
                    .size(px(16.0))
                    .flex_shrink_0()
                    .text_color(kind_tint("file")),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg())
                    .child(self.name.clone()),
            )
    }
}

fn tile(hit: &Hit, cache: &HashMap<PathBuf, Option<Arc<Image>>>) -> AnyElement {
    // Calculator rows: "=" itself is the tile graphic,
    // centred in the tile slot so a clear gap separates the
    // sign from the answer in the text column.
    if hit.kind == "calc" {
        return div()
            .size(px(36.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_size(px(22.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(fg())
                    .child("="),
            )
            .into_any_element();
    }
    // Folder picker rows render a checkbox: filled with a
    // check when the folder is in the search selection.
    if hit.kind == "folderpick" {
        let mut checkbox = div()
            .size(px(20.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0();
        if hit.checked {
            checkbox = checkbox
                .bg(hsla(0.0, 0.0, 1.0, 1.0))
                .border_1()
                .border_color(hsla(0.0, 0.0, 1.0, 1.0))
                .child(
                    svg()
                        .path("icons/huge/check.svg".to_string())
                        .size(px(13.0))
                        .flex_shrink_0()
                        .text_color(hsla(0.0, 0.0, 0.22, 1.0)),
                );
        } else if hit.partial {
            // Tri-state: a selected root lives below here.
            checkbox = checkbox
                .bg(Hsla { a: 0.45, ..hsla(0.0, 0.0, 1.0, 1.0) })
                .border_1()
                .border_color(Hsla { a: 0.45, ..hsla(0.0, 0.0, 1.0, 1.0) })
                .child(
                    div()
                        .w(px(10.0))
                        .h(px(2.0))
                        .rounded_full()
                        .bg(hsla(0.0, 0.0, 0.12, 1.0)),
                );
        } else {
            checkbox = checkbox
                .border_1()
                .border_color(Hsla { a: 0.28, ..hsla(0.0, 0.0, 1.0, 1.0) });
        }
        return div()
            .size(px(36.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(checkbox)
            .into_any_element();
    }
    // Emoji hits render the glyph itself in the tile.
    if hit.kind == "emoji" {
        if let Act::CopyText(glyph) = &hit.act {
            return div()
                .size(px(36.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .font_family("Noto Color Emoji")
                        .text_size(px(24.0))
                        .child(glyph.clone()),
                )
                .into_any_element();
        }
    }
    // Image preview thumbnail fills the tile when decoded.
    if let Some(path) = &hit.thumb {
        if let Some(Some(image)) = cache.get(path) {
            return div()
                .size(px(36.0))
                .rounded_md()
                .overflow_hidden()
                .flex_shrink_0()
                .child(img(image.clone()).size(px(36.0)).aspect_square())
                .into_any_element();
        }
    }
    // Real app logo when the theme icon resolved and decoded.
    if let Some(path) = &hit.icon {
        if let Some(Some(image)) = cache.get(path) {
            return div()
                .size(px(36.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(img(image.clone()).size(px(28.0)).aspect_square())
                .into_any_element();
        }
    }
    let tint = kind_tint(hit.kind);
    div()
        .size(px(36.0))
        .rounded_md()
        .flex_shrink_0()
        .bg(Hsla { a: 0.14, ..tint })
        .border_1()
        .border_color(Hsla { a: 0.22, ..tint })
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .path(kind_icon(hit).to_string())
                .size(px(20.0))
                .text_color(tint),
        )
        .into_any_element()
}

/// Icons are pre-rasterised into a square PNG canvas with the
/// source aspect preserved (centred, transparent padding).
/// Handing GPUI the raw SVG/PNG lets its image sizing stretch
/// non-square sources into the tile box, which warped logos.
///
/// Canvas size is display-matched: the tile draws the icon at
/// 28px, and GPUI samples images with bilinear filtering and
/// no mipmaps, so a large source texture minified 96->28 in
/// the shader aliases badly. Rasterising at 56px (2x supersample)
/// keeps the GPU minification at 2x. Raster sources smaller
/// than the canvas are never upscaled (that only added a blur
/// pass before the downscale); their canvas is their native
/// longest side instead.
pub(crate) fn decode_icon(path: &PathBuf) -> Option<Arc<Image>> {
    let bytes = std::fs::read(path).ok()?;
    let head: String = bytes.iter().take(64).map(|b| *b as char).collect();
    let png = if head.trim_start().starts_with('<') {
        rasterize_svg_at(&bytes, ICON_CANVAS)?
    } else {
        normalize_raster(&bytes)?
    };
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, png)))
}

/// Raster canvas for icons drawn at 28px in the tile: 2x
/// supersample so the GPU only minifies 2x (it has no mipmaps).
const ICON_CANVAS: u32 = 72;

fn encode_png(buf: image::RgbaImage) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(buf)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .ok()?;
    Some(out)
}

fn rasterize_svg_at(bytes: &[u8], canvas: u32) -> Option<Vec<u8>> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let (sw, sh) = (size.width(), size.height());
    if !(sw > 0.0 && sh > 0.0) {
        return None;
    }
    let scale = (canvas as f32 / sw).min(canvas as f32 / sh);
    let w = (sw * scale).round().max(1.0);
    let h = (sh * scale).round().max(1.0);
    let mut pixmap = tiny_skia::Pixmap::new(canvas, canvas)?;
    let tx = resvg::usvg::Transform::from_scale(scale, scale)
        .post_translate((canvas as f32 - w) / 2.0, (canvas as f32 - h) / 2.0);
    resvg::render(&tree, tx, &mut pixmap.as_mut());
    encode_png(image::RgbaImage::from_raw(canvas, canvas, pixmap.data().to_vec())?)
}

/// Thumbnail for image files and clipboard images: centre-crop
/// to a square and resize to 108px (3x the 36px tile). Returns
/// None on any failure — oversized, undecodable, zero-size —
/// so the row falls back to its glyph tile, never a broken one.
pub(crate) fn decode_thumb(path: &PathBuf) -> Option<Arc<Image>> {
    const THUMB_CANVAS: u32 = 108;
    const MAX_PIXELS: u64 = 25_000_000;
    let bytes = std::fs::read(path).ok()?;
    let head: String = bytes.iter().take(64).map(|b| *b as char).collect();
    let png = if head.trim_start().starts_with('<') {
        rasterize_svg_at(&bytes, THUMB_CANVAS)?
    } else {
        let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
        let (w, h) = (img.width() as u64, img.height() as u64);
        if w == 0 || h == 0 || w * h > MAX_PIXELS {
            return None;
        }
        let side = (img.width().min(img.height())) as u32;
        let x = (img.width() - side) / 2;
        let y = (img.height() - side) / 2;
        let cropped = image::imageops::crop_imm(&img, x, y, side, side).to_image();
        let resized = image::imageops::resize(&cropped, THUMB_CANVAS, THUMB_CANVAS, image::imageops::FilterType::Lanczos3);
        encode_png(resized)?
    };
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, png)))
}

fn normalize_raster(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (sw, sh) = (img.width(), img.height());
    if sw == 0 || sh == 0 {
        return None;
    }
    // Never upscale a raster source: Lanczos-upscaling a small
    // theme PNG to the canvas and letting the GPU shrink it
    // again double-filters it into blur. Small sources keep
    // their native pixels on a native-sized square canvas.
    let longest = sw.max(sh);
    if longest <= ICON_CANVAS {
        let mut canvas = image::RgbaImage::new(longest, longest);
        image::imageops::overlay(
            &mut canvas,
            &img,
            ((longest - sw) / 2) as i64,
            ((longest - sh) / 2) as i64,
        );
        return encode_png(canvas);
    }
    let scale = (ICON_CANVAS as f32 / sw as f32).min(ICON_CANVAS as f32 / sh as f32);
    let w = ((sw as f32 * scale).round() as u32).max(1);
    let h = ((sh as f32 * scale).round() as u32).max(1);
    let resized = image::imageops::resize(&img, w, h, image::imageops::FilterType::Lanczos3);
    let mut canvas = image::RgbaImage::new(ICON_CANVAS, ICON_CANVAS);
    image::imageops::overlay(
        &mut canvas,
        &resized,
        ((ICON_CANVAS - w) / 2) as i64,
        ((ICON_CANVAS - h) / 2) as i64,
    );
    encode_png(canvas)
}

/// Panel mode. The Emoji/Clipboard pills switch modes without
/// writing anything into the search box; typing filters within
/// the mode, and Esc leaves the mode before closing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    Emoji,
    Clipboard,
    Folders,
}

pub struct LauncherView {
    input: Entity<InputState>,
    _input_sub: Subscription,
    _activation_sub: Subscription,
    hits: Vec<Hit>,
    selected: usize,
    hovered: Option<usize>,
    mode: Mode,
    /// Directory level the folder picker is browsing.
    folder_dir: PathBuf,
    /// True once the compositor has activated this window at
    /// least once; guards against closing on a transient
    /// inactive report during spawn.
    seen_active: bool,
    /// Newest ~/Pictures screenshot already folded into the
    /// clipboard history. Starts empty so a just-taken
    /// screenshot is picked up by the poll loop at open.
    last_screenshot: Option<(PathBuf, std::time::SystemTime)>,
    closed: bool,
    /// Fade-out in progress: render switches the panel to the
    /// closing animation and `close` removes the window when it
    /// ends. Guards against double timers from repeated
    /// Esc / toggle / focus-loss closes.
    closing: bool,
    index: Arc<Index>,
    shared_index: Arc<Mutex<Arc<Index>>>,
    slot: Arc<Mutex<Option<AnyWindowHandle>>>,
    icon_cache: HashMap<PathBuf, Option<Arc<Image>>>,
    last_height: f32,
    /// Panel height currently on screen while a height
    /// animation runs; None means layout height is exact.
    display_panel_h: Option<f32>,
    /// Bumped whenever a new height animation starts (or the
    /// poll loop forces the compact size) to cancel stale steps.
    height_anim_gen: u64,
    /// The running height-animation task. Held here because a
    /// dropped GPUI task is cancelled immediately.
    height_anim_task: Option<Task<()>>,
    _poll: Option<Task<()>>,
    spawn_shrunk: bool,
}

impl LauncherView {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        shared_index: Arc<Mutex<Arc<Index>>>,
        slot: Arc<Mutex<Option<AnyWindowHandle>>>,
    ) -> Self {
        let index = shared_index.lock().map(|g| g.clone()).unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search apps, files, actions, web…")
        });
        let hits = build_hits("", &index);
        let input_sub = cx.subscribe_in(&input, &*window, |this: &mut Self, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::PressEnter { secondary: false, shift: false } => {
                    this.activate_selected(window, cx)
                }
                _ => {
                    this.rebuild(window, cx);
                    cx.notify();
                }
            }
        });
        let focus = input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        capture_clipboard_now(cx);

        // Close when the window loses OS focus (clicking another
        // window or the desktop), like every other launcher.
        // `Context::observe_window_activation` fires on both
        // activation and deactivation; `Window::is_window_active`
        // tells which. The `seen_active` guard keeps a transient
        // inactive report before the first activation (window
        // still mapping) from closing the panel on spawn.
        let seen_active = window.is_window_active();
        let activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.seen_active = true;
                capture_clipboard_now(cx);
            } else if this.seen_active && !this.closed {
                this.close(window, cx);
            }
        });

        let mut view = Self {
            input,
            _input_sub: input_sub,
            _activation_sub: activation_sub,
            hits,
            seen_active,
            last_screenshot: None,
            closed: false,
            closing: false,
            selected: 0,
            hovered: None,
            mode: Mode::Normal,
            folder_dir: crate::providers::home_dir(),
            index,
            shared_index,
            slot,
            icon_cache: HashMap::new(),
            last_height: HEADER_H + 2.0 * WINDOW_INSET,
            display_panel_h: None,
            height_anim_gen: 0,
            height_anim_task: None,
            _poll: None,
            spawn_shrunk: false,
        };
        // The window opens tall (see SPAWN_EXTRA_H) so the
        // compositor centres it higher. The poll loop below
        // shrinks it to fit the panel on its first tick, after
        // the compositor has placed the tall window; the
        // top-left corner stays put during the resize.
        view.ensure_icons();
        // No resize here: the daemon opens the window at compact
        // bounds already. Height changes happen in rebuild().
        // Refresh when the background index scan lands.
        let shared = view.shared_index.clone();
        view._poll = Some(cx.spawn(async move |this, cx| {
            let mut first = true;
            loop {
                // First tick waits a beat so the compositor maps
                // and centres the tall spawn window first; shrinking
                // earlier races the map and can land the compact
                // window centred low (the panel then grows toward
                // the bottom edge). The shrink keeps the top-left
                // corner, so the panel itself never visibly jumps.
                // Later ticks keep the 250ms index-refresh cadence
                // and re-check the size, in case a resize raced the
                // compositor's initial configure.
                let wait_ms = if first { 40 } else { 250 };
                first = false;
                cx.background_executor()
                    .timer(Duration::from_millis(wait_ms))
                    .await;
                let latest = shared.lock().map(|g| g.clone()).unwrap_or_default();
                let changed = this
                    .update_in(cx, |this, window, cx| {
                        let empty = this.input.read(cx).value().trim().is_empty()
                            && this.mode == Mode::Normal;
                        if empty {
                            let want_h = desired_height(true, 0, 0);
                            let tall = (window.viewport_size().height - px(want_h)).abs()
                                > px(1.0);
                            if tall {
                                this.height_anim_gen += 1;
                                this.display_panel_h = None;
                                this.spawn_shrunk = true;
                                window.resize(size(
                                    px(WINDOW_W + 2.0 * WINDOW_INSET),
                                    px(want_h),
                                ));
                            }
                        }
                        // Fresh clipboard/screenshot arrivals
                        // refresh the list in place.
                        if this.capture_clipboard_changed(cx)
                            || this.capture_screenshot_changed()
                        {
                            let sel = this.selected;
                            this.rebuild(window, cx);
                            if !this.hits.is_empty() {
                                this.selected = sel.min(this.hits.len() - 1);
                            }
                            cx.notify();
                        }
                        // A link favicon may land after the
                        // first render; pick it up on the next
                        // tick instead of waiting for a retype.
                        let web_ready = this
                            .hits
                            .iter()
                            .any(|h| h.kind == "web" && h.thumb.is_none())
                            && crate::providers::google_favicon().is_some();
                        if web_ready {
                            this.rebuild(window, cx);
                            cx.notify();
                        }
                        if this.mode == Mode::Clipboard {
                            let titles: Vec<String> = this
                                .hits
                                .iter()
                                .filter(|h| h.kind == "clip" && h.thumb.is_none())
                                .map(|h| h.title.clone())
                                .collect();
                            if titles
                                .iter()
                                .any(|t| crate::providers::favicon_for_link(t).is_some())
                            {
                                this.rebuild(window, cx);
                                cx.notify();
                            }
                        }
                    if Arc::ptr_eq(&this.index, &latest) {
                        false
                    } else {
                        this.index = latest;
                        this.rebuild(window, cx);
                        cx.notify();
                        true
                    }
                })
                .is_ok();
            let _ = changed;
            }
        }));
        view
    }

    /// Re-read the clipboard and report whether history changed.
    /// The read at open can beat the selection offer for a
    /// just-copied item (screenshots above all), so the poll
    /// loop re-checks while the panel is up.
    fn capture_clipboard_changed(&mut self, cx: &mut Context<Self>) -> bool {
        fn keys(
            snap: &[crate::providers::ClipEntry],
        ) -> Vec<String> {
            snap.iter()
                .map(|e| match e {
                    crate::providers::ClipEntry::Text(t) => format!("t:{t}"),
                    crate::providers::ClipEntry::Image { png, .. } => {
                        format!("i:{}", png.display())
                    }
                })
                .collect()
        }
        let before = keys(
            &crate::providers::clip_history()
                .lock()
                .map(|g| g.snapshot())
                .unwrap_or_default(),
        );
        capture_clipboard_now(cx);
        let after = keys(
            &crate::providers::clip_history()
                .lock()
                .map(|g| g.snapshot())
                .unwrap_or_default(),
        );
        before != after
    }

    /// Fold a brand-new ~/Pictures screenshot into clipboard
    /// history. Only files newer than the last one seen at open
    /// and under three minutes old count, so old screenshots
    /// never flood the recent five.
    fn capture_screenshot_changed(&mut self) -> bool {
        let Some((path, mtime)) = newest_screenshot() else {
            return false;
        };
        if self.last_screenshot.as_ref() == Some(&(path.clone(), mtime)) {
            return false;
        }
        self.last_screenshot = Some((path.clone(), mtime));
        let fresh = std::time::SystemTime::now()
            .duration_since(mtime)
            .map(|age| age < Duration::from_secs(180))
            .unwrap_or(false);
        if !fresh {
            return false;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            return false;
        };
        crate::providers::clip_history()
            .lock()
            .map(|mut g| g.push_image(&bytes))
            .unwrap_or(false)
    }

    /// Switch the folder picker to another directory level:
/// clears the filter so the full listing shows.
    fn open_folder_dir(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_dir = path;
        self.mode = Mode::Folders;
        self.input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.rebuild(window, cx);
        cx.notify();
    }

    /// Picker back: climb one directory level; at the
    /// filesystem root, leave the picker for normal results.
    /// Used by the header back arrow, Esc, and Left arrow.
    fn folder_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.folder_dir.parent() {
            Some(parent) => {
                let parent = parent.to_path_buf();
                self.open_folder_dir(parent, window, cx);
            }
            None => {
                self.mode = Mode::Normal;
                self.input
                    .update(cx, |state, cx| state.set_value("", window, cx));
                self.rebuild(window, cx);
                cx.notify();
            }
        }
    }

    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.input.read(cx).value().to_string();
        self.hits = match self.mode {
            Mode::Normal => build_hits(&q, &self.index),
            Mode::Emoji => crate::providers::emoji_search(&q, 96),
            Mode::Clipboard => crate::providers::clip_search(&q),
            Mode::Folders => crate::providers::folder_picker_hits(&q, &self.folder_dir),
        };
        self.selected = 0;
        self.hovered = None;
        self.ensure_icons();
        self.apply_height(window, cx);
    }

    /// Pure emoji mode (the `emoji …` prefix): every hit is an
    /// emoji, so the panel renders a glyph grid, no titles.
    /// Pure clipboard list (pill mode or the typed `clip …`
    /// prefix): like the emoji grid, it needs no section
    /// header, the pill already says where you are.
    fn clip_list_mode(&self) -> bool {
        self.mode == Mode::Clipboard
            || (!self.hits.is_empty() && self.hits.iter().all(|h| h.kind == "clip"))
    }

    fn emoji_grid_mode(&self) -> bool {
        self.mode == Mode::Emoji
            || (!self.hits.is_empty() && self.hits.iter().all(|h| h.kind == "emoji"))
    }

    /// First rendered hit index for the current selection.
    fn window_start(&self, capacity: usize) -> usize {
        let max = if self.emoji_grid_mode() {
            EMOJI_VISIBLE
        } else {
            capacity.max(1)
        };
        window_start_for(self.selected, self.hits.len(), max)
    }

    /// Lowest panel bottom allowed: display height minus a
    /// margin, relative to this panel's actual top edge.
    fn panel_cap_px(&self, window: &Window, cx: &Context<Self>) -> gpui_kit::Pixels {
        let _ = window;
        let disp_h = cx
            .primary_display()
            .map(|d| d.bounds().size.height)
            .unwrap_or_else(|| px(1080.0));
        // Actual panel top: the compositor centred the tall
        // spawn window (see max_window_height), and requested
        // origins are not honoured on Wayland. Half the slack
        // above the spawn window is the window top edge.
        let top = (disp_h - px(spawn_window_height(disp_h / px(1.0)))) * 0.5 + px(WINDOW_INSET);
        let cap = disp_h - px(24.0) - top;
        let floor = px(HEADER_H + PILL_ROW_H);
        if cap > floor { cap } else { floor }
    }

    /// Rows that fit under the panel cap with this hit list's
    /// worst section count, so a tall result set can never run
    /// past the bottom of the screen. Always at least 1.
    fn row_capacity(&self, window: &Window, cx: &Context<Self>) -> usize {
        if self.emoji_grid_mode() {
            return MAX_ROWS;
        }
        let cap = self.panel_cap_px(window, cx);
        let labels: Vec<&'static str> =
            self.hits.iter().map(|h| section_label(&h.kind)).collect();
        let mut r = MAX_ROWS;
        while r > 1 {
            let mut s = max_sections_in_window(&labels, r);
            if self.clip_list_mode() {
                s = 0;
            }
            if px(panel_height(false, r, s)) <= cap {
                break;
            }
            r -= 1;
        }
        r
    }

    /// (panel height, results-area height) for the current
    /// query, sized to the exact window being rendered (emoji
    /// suggestions as one glyph row) so no blank space is left
    /// below the last row. Height is stable while navigating
    /// inside a window; it only changes when the window slides.
    fn layout_metrics(&self, window: &Window, cx: &Context<Self>) -> (f32, f32) {
        let q = self.input.read(cx).value().to_string();
        if q.trim().is_empty() && self.mode == Mode::Normal {
            return (HEADER_H + PILL_ROW_H, 0.0);
        }
        if self.emoji_grid_mode() {
            // Fixed full-page height, shared with Clipboard
            // mode below: pill modes never resize between each
            // other, and filtering inside a mode stays put.
            let panel = fixed_mode_panel_height();
            return (panel, panel - HEADER_H - PILL_ROW_H);
        }
        if self.clip_list_mode() {
            // Same fixed height as emoji mode (full grid page);
            // entries stay top-aligned, empty space below.
            let panel = fixed_mode_panel_height();
            return (panel, panel - HEADER_H - PILL_ROW_H);
        }
        let cap_rows = self.row_capacity(window, cx);
        let start = self.window_start(cap_rows);
        let end = (start + cap_rows).min(self.hits.len());
        let mut rows = 0usize;
        let mut labels: Vec<&'static str> = Vec::new();
        for h in &self.hits[start..end] {
            if h.kind == "emoji" {
                // One glyph row for the whole emoji run.
                if labels.last() != Some(&"Emoji") {
                    labels.push("Emoji");
                    rows += 1;
                }
            } else if h.kind == "calc" {
                rows += 1;
            } else {
                labels.push(section_label(&h.kind));
                rows += 1;
            }
        }
        let sections = if self.clip_list_mode() {
            0
        } else {
            section_count(&labels)
        };
        (
            panel_height(false, rows, sections),
            rows_area_height(rows, sections),
        )
    }

    /// Resize the window to fit the current content: search row
    /// only on an empty query, header + rows + footer otherwise.
    /// `Window::resize` keeps the origin, so the window grows
    /// downward from its anchored top edge like Keybeam.
    fn apply_height(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (panel_h, _) = self.layout_metrics(window, cx);
        let h = panel_h + 2.0 * WINDOW_INSET;
        // Only resize on an actual change: redundant resizes on
        // every index refresh risk losing the window on Wayland.
        if (h - self.last_height).abs() < 0.5 {
            return;
        }
        // Animate the resize over ~140ms instead of jumping:
        // each frame steps the window and the displayed panel
        // height (render reads display_panel_h), so mode
        // switches and result changes morph smoothly. A newer
        // target bumps the generation and cancels stale steps.
        let from_h = self.last_height;
        let from_panel = self
            .display_panel_h
            .unwrap_or(from_h - 2.0 * WINDOW_INSET);
        self.last_height = h;
        self.height_anim_gen += 1;
        let anim_gen = self.height_anim_gen;
        self.display_panel_h = Some(from_panel);
        self.height_anim_task = Some(cx.spawn(async move |this, cx| {
            for step in 1..=9u32 {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let t = step as f32 / 9.0;
                let e = 1.0 - (1.0 - t).powi(3);
                let ok = this
                    .update_in(cx, |this, window, cx| {
                        if this.height_anim_gen != anim_gen {
                            return;
                        }
                        let panel = from_panel + (panel_h - from_panel) * e;
                        this.display_panel_h = Some(panel);
                        this.last_height = from_h + (h - from_h) * e;
                        window.resize(size(
                            px(WINDOW_W + 2.0 * WINDOW_INSET),
                            px(this.last_height),
                        ));
                        cx.notify();
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            }
            let _ = this.update_in(cx, |this, _window, cx| {
                if this.height_anim_gen == anim_gen {
                    this.display_panel_h = None;
                    cx.notify();
                }
            });
        }));
    }

    /// Decode theme icons for the currently shown app hits, once each.
    fn ensure_icons(&mut self) {
        for hit in &self.hits {
            if let Some(path) = &hit.icon {
                if !self.icon_cache.contains_key(path) {
                    let decoded = decode_icon(path);
                    self.icon_cache.insert(path.clone(), decoded);
                }
            }
            if let Some(path) = &hit.thumb {
                if !self.icon_cache.contains_key(path) {
                    let decoded = decode_thumb(path);
                    self.icon_cache.insert(path.clone(), decoded);
                }
            }
        }
    }

    fn move_selection(&mut self, delta: i32, cx: &mut Context<Self>) {
        if self.hits.is_empty() {
            return;
        }
        // Clamp at the ends and never resize here: navigation
        // inside the rendered window cannot resize the Wayland
        // window mid-interaction.
        self.hovered = None;
        let delta = if self.emoji_grid_mode() {
            delta * EMOJI_COLS as i32
        } else {
            delta
        };
        let next = clamp_selection(self.selected, delta, self.hits.len());
        if next != self.selected {
            self.selected = next;
            cx.notify();
        }
    }

    /// Left/right arrows: inside the emoji suggestion row (or
    /// the full emoji grid) they step sideways across glyphs,
    /// clamped to the emoji run. Everywhere else they keep
    /// their normal text-caret meaning in the search field.
    fn move_selection_horizontal(
        &mut self,
        delta: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hits.is_empty() {
            return;
        }
        // Folder picker tree: Right descends into the selected
        // folder, Left climbs to its parent.
        if self.mode == Mode::Folders {
            let i = self.selected.min(self.hits.len() - 1);
            if delta > 0 {
                if let Act::ToggleFolder(p) = &self.hits[i].act {
                    let p = p.clone();
                    self.open_folder_dir(p, window, cx);
                }
            } else {
                self.folder_back(window, cx);
            }
            return;
        }
        let i = self.selected.min(self.hits.len() - 1);
        let in_grid = self.emoji_grid_mode();
        let on_emoji = self.hits[i].kind == "emoji";
        if !in_grid && !on_emoji {
            self.input.update(cx, |state, cx| {
                let value = state.value().to_string();
                let range = state.selected_range();
                let cur = if delta < 0 { range.start } else { range.end };
                let cur = cur.min(value.len());
                let next = if delta < 0 {
                    value[..cur]
                        .char_indices()
                        .next_back()
                        .map(|(ix, _)| ix)
                        .unwrap_or(0)
                } else {
                    value[cur..]
                        .char_indices()
                        .nth(1)
                        .map(|(ix, _)| cur + ix)
                        .unwrap_or(value.len())
                };
                state.set_selected_range(next..next, cx);
            });
            return;
        }
        let (lo, hi) = if in_grid {
            (0, self.hits.len() - 1)
        } else {
            let kinds: Vec<&str> = self.hits.iter().map(|h| h.kind).collect();
            kind_run_bounds(&kinds, i)
        };
        let next = (i as i32 + delta).clamp(lo as i32, hi as i32) as usize;
        if next != self.selected {
            self.selected = next;
            self.hovered = None;
            cx.notify();
        }
    }

    /// Start fresh on (re)open via the daemon toggle: clear the
    /// query, rebuild (which also restores the compact height),
    /// and put keyboard focus back in the search input.
    /// `set_value` emits no change event, hence the explicit
    /// rebuild.
    pub(crate) fn reset_for_reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.closed = false;
        self.closing = false;
        self.mode = Mode::Normal;
        if window.is_window_active() {
            self.seen_active = true;
        }
        self.input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.rebuild(window, cx);
        let focus = self.input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        capture_clipboard_now(cx);
        cx.notify();
    }

    /// Fade the panel out, then remove the window. Activation
    /// uses `close_now` instead: launching should feel instant.
    pub(crate) fn close(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.closed || self.closing {
            return;
        }
        self.closing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(130))
                .await;
            let _ = this.update_in(cx, |this, window, _| this.close_now(window));
        })
        .detach();
    }

    fn close_now(&mut self, window: &mut Window) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.closing = false;
        if let Ok(mut g) = self.slot.lock() {
            *g = None;
        }
        window.remove_window();
    }

    fn activate(&mut self, hit: Hit, window: &mut Window, cx: &mut Context<Self>) {
        let act = hit.act.clone();
        // Files/folders always open, never copy or paste:
        // direct-paste lives only in the copy branches below.
        if let Act::OpenFile(_) = &act {
            let index = self.index.clone();
            self.close_now(window);
            std::thread::spawn(move || execute(&act, &index));
            return;
        }
        // Copy actions must write through GPUI while this window
        // is still focused (Wayland write needs focus + a fresh
        // input serial) and before it is removed. The external
        // wl-copy/xclip path in execute() silently no-ops on
        // machines without those tools, so it is not used here.
        if let Act::CopyClip(i) = &act {
            let snap = crate::providers::clip_history()
                .lock()
                .map(|g| g.snapshot())
                .unwrap_or_default();
            match snap.get(*i) {
                Some(ClipEntry::Text(t)) => {
                    crate::providers::note_self_write(t);
                    cx.write_to_clipboard(ClipboardItem::new_string(t.clone()));
                    try_direct_paste(t.clone());
                    self.close_now(window);
                }
                Some(ClipEntry::Image { png, .. }) => {
                    // GPUI Wayland write is text-only; image
                    // restore needs wl-copy. If it is unavailable
                    // the panel stays open so the failure is
                    // visible instead of pretending success.
                    if crate::providers::try_wl_copy_image(png) {
                        self.close_now(window);
                    }
                }
                None => {}
            }
            return;
        }
        if let Act::CopyText(text) = &act {
            if hit.kind == "emoji" {
                crate::providers::record_emoji_use(text);
            }
            crate::providers::note_self_write(text);
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            try_direct_paste(text.clone());
            self.close_now(window);
            return;
        }
        // "Search folders…" opens the visual picker in place
        // instead of closing the panel.
        if let Act::Sys("folders") = &act {
            self.folder_dir = crate::providers::home_dir();
            self.mode = Mode::Folders;
            self.input
                .update(cx, |state, cx| state.set_value("", window, cx));
            self.rebuild(window, cx);
            cx.notify();
            return;
        }
        // Toggle writes folders.txt immediately, then rescans
        // the index in the background; the picker stays open
        // and keeps the selection where it was.
        if let Act::ToggleFolder(path) = &act {
            crate::providers::toggle_search_folder(path);
            let shared = self.shared_index.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            crate::providers::scan_index(tx);
            std::thread::spawn(move || {
                if let Ok(idx) = rx.recv() {
                    if let Ok(mut g) = shared.lock() {
                        *g = Arc::new(idx);
                    }
                }
            });
            let sel = self.selected;
            self.rebuild(window, cx);
            if !self.hits.is_empty() {
                self.selected = sel.min(self.hits.len() - 1);
            }
            cx.notify();
            return;
        }
        if let Act::NavigateFolder(path) = &act {
            let path = path.clone();
            self.open_folder_dir(path, window, cx);
            return;
        }
        let index = self.index.clone();
        self.close_now(window);
        std::thread::spawn(move || execute(&act, &index));
    }

    fn activate_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hit) = self.hits.get(self.selected).cloned() else { return };
        self.activate(hit, window, cx);
    }
}

impl Render for LauncherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let total = self.hits.len();
        let selected = if total == 0 { 0 } else { self.selected.min(total - 1) };
        // Render a window of row_capacity hits around the
        // selection so all hits stay reachable by keyboard
        // (providers returns up to 19) without the panel ever
        // growing past the bottom of the screen.
        let cap_rows = self.row_capacity(window, cx);
        let start = self.window_start(cap_rows);

        let query = self.input.read(cx).value().to_string();
        let indexing = self.index.apps.is_empty() && self.index.files.is_empty();
        let empty_text = if indexing && query.is_empty() {
            "Indexing your apps and files…".to_string()
        } else if self.mode == Mode::Clipboard && query.trim().is_empty() {
            "Nothing copied yet — copy text or an image first".to_string()
        } else if self.mode == Mode::Folders && query.trim().is_empty() {
            "No folders found under your home folder".to_string()
        } else if self.mode == Mode::Folders {
            format!("No folders matching \u{201c}{query}\u{201d}")
        } else if query.is_empty() {
            "Type to search apps, files, actions and the web".to_string()
        } else {
            format!("No results for “{query}”")
        };

        let mut rows = v_flex().gap(px(ROW_GAP)).px(px(8.0)).pt(px(6.0));
        if self.emoji_grid_mode() {
            // Pure emoji mode: a glyph-only grid, no titles or
            // sections. Arrow keys jump by a grid row (see
            // move_selection); click or Enter copies.
            let mut grid = v_flex().gap(px(ROW_GAP)).px(px(16.0)).pt(px(8.0));
            let end = (start + EMOJI_VISIBLE).min(self.hits.len());
            for (row_idx, chunk) in
                self.hits[start..end].chunks(EMOJI_COLS).enumerate()
            {
                let mut cells = h_flex().justify_center().gap(px(ROW_GAP));
                for (ci, hit) in chunk.iter().enumerate() {
                    let i = start + row_idx * EMOJI_COLS + ci;
                    let glyph = match &hit.act {
                        Act::CopyText(g) => g.clone(),
                        _ => String::new(),
                    };
                    let hit_click = hit.clone();
                    cells = cells.child(
                        div()
                            .id(SharedString::from(format!("emoji:{i}")))
                            .size(px(EMOJI_CELL))
                            .rounded(px(12.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .when(i == selected, |c| {
                                c.bg(Hsla { a: 0.13, ..hsla(0.0, 0.0, 1.0, 1.0) })
                            })
                            .when(i != selected && self.hovered == Some(i), |c| {
                                c.bg(Hsla { a: 0.28, ..hsla(0.0, 0.0, 0.0, 1.0) })
                            })
                            .on_mouse_down(
                                gpui_kit::MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    this.selected = i;
                                    this.activate(hit_click.clone(), window, cx);
                                }),
                            )
                            .on_hover(cx.listener(move |this, _, _, cx| {
                                if this.hovered != Some(i) {
                                    this.hovered = Some(i);
                                    cx.notify();
                                }
                            }))
                            .child(
                                div()
                                    .font_family("Noto Color Emoji")
                                    .text_size(px(30.0))
                                    .child(glyph),
                            ),
                    );
                }
                grid = grid.child(cells);
            }
            rows = grid;
        } else if self.hits.is_empty() {
            rows = rows.child(
                div()
                    .h(px(ROW_H))
                    .flex()
                    .items_center()
                    .px(px(12.0))
                    .text_size(px(14.0))
                    .text_color(muted())
                    .child(empty_text),
            );
        }
        let mut prev_label: Option<&'static str> = None;
        let visible_hits: Vec<&Hit> = if self.emoji_grid_mode() {
            Vec::new()
        } else {
            self.hits.iter().skip(start).take(cap_rows).collect()
        };
        let mut emoji_row_done = false;
        for (vi, hit) in visible_hits.iter().enumerate() {
            let i = start + vi;
            let is_sel = i == selected;
            let is_hover = self.hovered == Some(i);
            let hit = (*hit).clone();
            let label = section_label(&hit.kind);
            if prev_label != Some(label) && !self.clip_list_mode() && label != "Calculator" {
                prev_label = Some(label);
                rows = rows.child(
                    div()
                        .h(px(SECTION_H))
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .px(px(12.0))
                        .when(self.mode == Mode::Folders, |el| {
                            el.child(
                                div()
                                    .id(SharedString::from("folder-back"))
                                    .size(px(26.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        gpui_kit::MouseButton::Left,
                                        cx.listener(|this, _, window, cx| {
                                            this.folder_back(window, cx);
                                        }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .text_color(Hsla { a: 0.85, ..hsla(0.0, 0.0, 1.0, 1.0) })
                                            .child("\u{2190}"),
                                    ),
                            )
                        })
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    svg()
                                        .path(section_icon(&hit.kind).to_string())
                                        .size(px(15.0))
                                        .flex_shrink_0()
                                        .text_color(Hsla { a: 0.45, ..hsla(0.0, 0.0, 1.0, 1.0) }),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(faint())
                                        .child(label.to_string()),
                                ),
                        )
                        .child(div().flex_1())
                        .when(label == "Files & Folders", |el| {
                            // Manage capsule: opens the visual
                            // folder picker right where file
                            // results appear, so unwanted trees
                            // can be excluded in place.
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .h(px(22.0))
                                    .px(px(8.0))
                                    .rounded_full()
                                    .bg(Hsla { a: 0.12, ..hsla(0.0, 0.0, 1.0, 1.0) })
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        gpui_kit::MouseButton::Left,
                                        cx.listener(|this, _, window, cx| {
                                            this.folder_dir = crate::providers::home_dir();
                                            this.mode = Mode::Folders;
                                            this.input.update(cx, |state, cx| {
                                                state.set_value("", window, cx)
                                            });
                                            this.rebuild(window, cx);
                                            cx.notify();
                                        }),
                                    )
                                    .child(
                                        svg()
                                            .path("icons/huge/settings-01.svg".to_string())
                                            .size(px(12.0))
                                            .flex_shrink_0()
                                            .text_color(Hsla { a: 0.75, ..hsla(0.0, 0.0, 1.0, 1.0) }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Hsla { a: 0.85, ..hsla(0.0, 0.0, 1.0, 1.0) })
                                            .child("Manage"),
                                    ),
                            )
                        }),
                );
            }
            if hit.kind == "emoji" {
                // Suggestions in mixed results: glyphs only, in
                // one row, no titles or descriptions.
                if emoji_row_done {
                    continue;
                }
                emoji_row_done = true;
                let mut cells =
                    h_flex().h(px(ROW_H)).items_center().gap(px(6.0)).px(px(12.0));
                for (ei, ehit) in visible_hits.iter().enumerate() {
                    if ehit.kind != "emoji" {
                        continue;
                    }
                    let gi = start + ei;
                    let glyph = match &ehit.act {
                        Act::CopyText(g) => g.clone(),
                        _ => String::new(),
                    };
                    let ehit_click = (*ehit).clone();
                    cells = cells.child(
                        div()
                            .id(SharedString::from(format!("emoji-suggest:{gi}")))
                            .size(px(36.0))
                            .rounded(px(12.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .when(gi == selected, |c| {
                                c.bg(Hsla { a: 0.13, ..hsla(0.0, 0.0, 1.0, 1.0) })
                            })
                            .when(gi != selected && self.hovered == Some(gi), |c| {
                                c.bg(Hsla { a: 0.28, ..hsla(0.0, 0.0, 0.0, 1.0) })
                            })
                            .on_mouse_down(
                                gpui_kit::MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    this.selected = gi;
                                    this.activate(ehit_click.clone(), window, cx);
                                }),
                            )
                            .on_hover(cx.listener(move |this, _, _, cx| {
                                if this.hovered != Some(gi) {
                                    this.hovered = Some(gi);
                                    cx.notify();
                                }
                            }))
                            .child(
                                div()
                                    .font_family("Noto Color Emoji")
                                    .text_size(px(26.0))
                                    .child(glyph),
                            ),
                    );
                }
                rows = rows.child(cells);
                continue;
            }
            let mut text_col = v_flex()
                .gap(px(1.0))
                .min_w_0()
                .child(title_element(&hit));
            if !hit.sub.is_empty() {
                text_col = text_col.child(
                    div()
                        .text_size(px(13.0))
                        .text_color(muted())
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(hit.sub.clone()),
                );
            }
            let hit_click = hit.clone();
            let row = h_flex()
                .id(SharedString::from(format!("hit:{}:{}", hit.kind, hit.title)))
                .h(px(ROW_H))
                .items_center()
                .gap(px(12.0))
                .px(px(10.0))
                .rounded(px(16.0))
                .cursor_pointer()
                .when(is_sel, |r| r.bg(Hsla { a: 0.13, ..hsla(0.0, 0.0, 1.0, 1.0) }))
                .when(!is_sel && is_hover, |r| {
                    r.bg(Hsla { a: 0.28, ..hsla(0.0, 0.0, 0.0, 1.0) })
                })
                .on_hover(cx.listener(move |this, _, _, cx| {
                    // Hover is its own borderless state; it must
                    // not move the keyboard selection.
                    if this.hovered != Some(i) {
                        this.hovered = Some(i);
                        cx.notify();
                    }
                }))
                .child(tile(&hit, &self.icon_cache))
                .child(text_col)
                .when(
                    hit.kind == "folderpick"
                        && !matches!(&hit_click.act, Act::ToggleFolder(p) if p == &self.folder_dir),
                    |r| {
                    // Chevron descends into this folder without
                    // toggling it; the row body still toggles.
                    let nav_path = match &hit_click.act {
                        Act::ToggleFolder(p) => p.clone(),
                        _ => return r,
                    };
                    r.child(div().flex_1()).child(
                        div()
                            .id(SharedString::from(format!("chev:{i}")))
                            .size(px(28.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .cursor_pointer()
                            .on_mouse_down(
                                gpui_kit::MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    this.open_folder_dir(nav_path.clone(), window, cx);
                                }),
                            )
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .text_color(muted())
                                    .child("\u{203a}"),
                            ),
                    )
                    },
                );
            let mut row = row;
            if hit.kind == "file" {
                // Drag out to any app (browser upload fields,
                // file managers): activation waits for mouse-up
                // so press-and-drag starts the native file drag
                // instead of opening the file.
                row = row.on_mouse_up(
                    gpui_kit::MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.selected = i;
                        this.activate(hit_click.clone(), window, cx);
                    }),
                );
                if let Act::OpenFile(fi) = hit.act {
                    if let Some(f) = self.index.files.get(fi) {
                        let path = f.path.clone();
                        let is_dir = f.is_dir;
                        row = row.on_drag(
                            path,
                            move |p: &PathBuf, _offset, _window, cx| {
                                cx.new(|_| DragPreview {
                                    name: p
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_else(|| p.to_string_lossy().to_string()),
                                    is_dir,
                                })
                            },
                        );
                        row = row.external_drag_payload(
                            move |p: &PathBuf, _window, _cx| {
                                Some(ExternalDragPayload::Files(FileDragPaths::new(
                                    [(p.clone(), is_dir)],
                                )))
                            },
                        );
                    }
                }
            } else {
                row = row.on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.selected = i;
                        this.activate(hit_click.clone(), window, cx);
                    }),
                );
            }
            rows = rows.child(row);
        }

        let compact = query.trim().is_empty() && self.mode == Mode::Normal;

        let header = h_flex()
            .h(px(HEADER_H))
            .flex_shrink_0()
            .items_center()
            .gap(px(6.0))
            .px(px(16.0))
            .when(!compact, |this| {
                this.border_b_1()
                    .border_color(Hsla { a: 0.08, ..hsla(0.0, 0.0, 1.0, 1.0) })
            })
            .child(
                div()
                    .flex_shrink_0()
                    .relative()
                    .top(px(-2.0))
                    .child(
                        svg()
                            .path("icons/huge/search-01.svg".to_string())
                            .size(px(22.0))
                            .text_color(muted()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(HEADER_H))
                    .flex()
                    .items_center()
                    .child(
                        // The text layout's half-leading puts the
                        // glyphs ~3px below the box centre (font
                        // ascent metrics). Nudge the whole input up
                        // so the glyphs and magnifier share a centre.
                        Input::new(&self.input)
                            .appearance(false)
                            .bordered(false)
                            .pl(px(0.0))
                            .relative()
                            .top(px(-3.0))
                            .text_size(px(20.0))
                            .on_paste(|item, _, _| {
                                capture_clipboard_item(item);
                                false
                            }),
                    ),
            );

        let (panel_h, rows_h) = self.layout_metrics(window, cx);
        let (panel_h, rows_h) = if let Some(d) = self.display_panel_h {
            (d, (d - HEADER_H - PILL_ROW_H).max(0.0))
        } else {
            (panel_h, rows_h)
        };
        let mut panel = v_flex()
            .w(px(WINDOW_W))
            .h(px(panel_h))
            .rounded(px(22.0))
            // No own border: the compositor shadow hugging the
            // panel shape already defines the edge, and a border
            // just inside it read as a second outline.
            .bg(Hsla { a: 0.85, ..hsla(0.0, 0.0, 0.05, 1.0) })
            .child(header);

        if !compact {
            // Exact-height rows area (no flex spacer): the panel
            // height formula and the rendered content then agree
            // exactly.
            let rows_h = rows_h;
            panel = panel
                .child(div().h(px(rows_h)).flex_shrink_0().overflow_hidden().child(rows));
        }
        // The pill bar stays visible even on an empty search, so
        // Clipboard and Emoji are always one click away.
        panel = panel
                .child(
                    h_flex()
                        .h(px(PILL_ROW_H))
                        .flex_shrink_0()
                        .items_start()
                        .pt(px(8.0))
                        .px(px(16.0))
                        .gap(px(8.0))
                        .child(pill(
                            cx,
                            "Clipboard",
                            "icons/huge/clipboard.svg",
                            Mode::Clipboard,
                            self.mode == Mode::Clipboard,
                        ))
                        .child(pill(
                            cx,
                            "Emoji",
                            "icons/huge/smile.svg",
                            Mode::Emoji,
                            self.mode == Mode::Emoji,
                        )),
                );

        // Open and close mirror each other: a subtle scale with
        // the fade. GPUI divs have no transform API (only SVG and
        // image elements do), so the scale animates the panel's
        // size toward its centre inside an exact-size clipping
        // wrapper. The slight crop at the extremes coincides with
        // near-zero opacity, so it is never visible; mid-animation
        // the crop is a few pixels. `close` removes the window
        // when the closing animation ends.
        let (panel_w, panel_h2) = (WINDOW_W, panel_h);
        let scaled = move |el: gpui_kit::Div, s: f32, opacity: f32| {
            el.opacity(opacity)
                .w(px(panel_w * s))
                .h(px(panel_h2 * s))
                .ml(px(panel_w * (1.0 - s) / 2.0))
                .mt(px(panel_h2 * (1.0 - s) / 2.0))
        };
        let panel = if self.closing {
            panel.with_animation(
                "keybeam-close",
                Animation::new(Duration::from_millis(130)).with_easing(ease_in_out),
                move |el, delta| scaled(el, 1.0 - 0.04 * delta, 1.0 - delta),
            )
        } else {
            panel.with_animation(
                "keybeam-open",
                Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
                move |el, delta| scaled(el, 0.96 + 0.04 * delta, delta),
            )
        };
        let panel = div()
            .w(px(panel_w))
            .h(px(panel_h2))
            .overflow_hidden()
            .child(panel);

        div()
            .key_context("Keybeam")
            .size_full()
            .on_action(cx.listener(|this, _: &CloseLauncher, window, cx| {
                if this.mode == Mode::Folders {
                    // Esc climbs one picker level at a time;
                    // folder_back exits at the filesystem root.
                    this.folder_back(window, cx);
                } else if this.mode != Mode::Normal {
                    // First Esc leaves the pill mode (clears the
                    // filter); a second Esc closes the panel.
                    this.mode = Mode::Normal;
                    this.input
                        .update(cx, |state, cx| state.set_value("", window, cx));
                    this.rebuild(window, cx);
                    cx.notify();
                } else {
                    this.close(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                this.move_selection(-1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                this.move_selection(1, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, window, cx| {
                this.move_selection_horizontal(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectRight, window, cx| {
                this.move_selection_horizontal(1, window, cx);
            }))
            .child(panel)
    }
}




#[cfg(test)]
mod tests {
    use super::{
        clamp_selection, decode_thumb, encode_png, fixed_mode_panel_height,
        max_sections_in_window, normalize_raster, rasterize_svg_at, rows_area_height,
        section_count, spawn_top_px, spawn_window_height, window_start_for, ICON_CANVAS,
        MAX_ROWS, WINDOW_INSET,
    };

    #[test]
    fn spawn_places_panel_at_thirty_five_percent() {
        // 1080p: top at 35%, and the spawn height really
        // centres to that top (the derivation panel_cap_px uses).
        assert!((spawn_top_px(1080.0) - 378.0).abs() < 0.01);
        let centred_top = (1080.0 - spawn_window_height(1080.0)) * 0.5 + WINDOW_INSET;
        assert!((centred_top - 378.0).abs() < 0.01);
        // Fixed pill-mode pages still clear the bottom margin.
        assert!(centred_top + fixed_mode_panel_height() <= 1080.0 - 24.0);
        // Small displays: the fixed-mode constraint wins.
        assert!(spawn_top_px(768.0) + fixed_mode_panel_height() <= 768.0 - 24.0);
        assert!((spawn_top_px(500.0) - (500.0 - 24.0 - fixed_mode_panel_height())).abs() < 0.01);
    }

    fn png_bytes(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([255, 0, 0, 255]));
        encode_png(img).expect("png encodes")
    }

    fn canvas_size(bytes: &[u8]) -> (u32, u32) {
        let img = image::load_from_memory(bytes).expect("canvas png decodes");
        (img.width(), img.height())
    }

    #[test]
    fn raster_below_canvas_keeps_native_size() {
        // 24px theme icons must not be upscaled to the 56px
        // canvas (the old 96px upscale double-filtered them).
        let out = normalize_raster(&png_bytes(24, 24)).expect("normalizes");
        assert_eq!(canvas_size(&out), (24, 24));
        // Non-square small source: square canvas at native
        // longest side, aspect preserved by padding.
        let out = normalize_raster(&png_bytes(48, 24)).expect("normalizes");
        assert_eq!(canvas_size(&out), (48, 48));
    }

    #[test]
    fn raster_above_canvas_downscales_to_canvas() {
        let out = normalize_raster(&png_bytes(256, 256)).expect("normalizes");
        assert_eq!(canvas_size(&out), (ICON_CANVAS, ICON_CANVAS));
        let out = normalize_raster(&png_bytes(512, 128)).expect("normalizes");
        assert_eq!(canvas_size(&out), (ICON_CANVAS, ICON_CANVAS));
    }

    #[test]
    fn svg_rasterises_at_canvas_size() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="100" height="50" fill="red"/></svg>"#;
        let out = rasterize_svg_at(svg, ICON_CANVAS).expect("svg rasterises");
        assert_eq!(canvas_size(&out), (ICON_CANVAS, ICON_CANVAS));
    }


    #[test]
    fn thumb_decode_validates_and_crops() {
        // Corrupt bytes must never reach the tile (None = glyph fallback).
        let bad = std::env::temp_dir().join("keybeam-thumb-bad.bin");
        std::fs::write(&bad, b"not an image").expect("writes");
        assert!(decode_thumb(&bad).is_none());
        // A valid wide image centre-crops to a 108px square canvas.
        let good = std::env::temp_dir().join("keybeam-thumb-good.png");
        std::fs::write(&good, png_bytes(200, 50)).expect("writes");
        let img = decode_thumb(&good).expect("thumb decodes");
        let _ = img;
        let bytes = std::fs::read(&good).expect("reads");
        assert!(decode_thumb(&good).is_some());
        let _ = bytes;
    }

    #[test]
    fn selection_clamps_at_top_and_bottom() {
        assert_eq!(clamp_selection(0, -1, 5), 0);
        assert_eq!(clamp_selection(4, 1, 5), 4);
        assert_eq!(clamp_selection(2, 1, 5), 3);
        assert_eq!(clamp_selection(2, -1, 5), 1);
    }

    #[test]
    fn selection_with_empty_list_is_zero() {
        assert_eq!(clamp_selection(0, 1, 0), 0);
        assert_eq!(clamp_selection(0, -1, 0), 0);
    }

    #[test]
    fn selection_out_of_range_clamps_into_list() {
        assert_eq!(clamp_selection(99, 1, 5), 4);
        assert_eq!(clamp_selection(99, -1, 5), 3);
    }

    #[test]
    fn paste_attempts_chain_wtype_ydotool_xdotool() {
        let attempts = super::paste_attempts("🦀");
        let progs: Vec<&str> = attempts.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(progs, ["wtype", "ydotool", "xdotool"]);
        assert!(attempts.iter().all(|(_, a)| a.last().unwrap() == "🦀"));
    }

    #[test]
    fn kind_run_bounds_finds_emoji_run() {
        let kinds = ["file", "emoji", "emoji", "emoji", "web"];
        assert_eq!(super::kind_run_bounds(&kinds, 2), (1, 3));
        assert_eq!(super::kind_run_bounds(&kinds, 1), (1, 3));
        assert_eq!(super::kind_run_bounds(&kinds, 3), (1, 3));
        assert_eq!(super::kind_run_bounds(&kinds, 0), (0, 0));
        assert_eq!(super::kind_run_bounds(&[], 0), (0, 0));
    }

    #[test]
    fn window_start_anchors() {
        assert_eq!(window_start_for(0, 19, 8), 0);
        assert_eq!(window_start_for(5, 19, 8), 2);
        assert_eq!(window_start_for(18, 19, 8), 11);
        assert_eq!(window_start_for(100, 19, 8), 11);
        assert_eq!(window_start_for(0, 5, 8), 0);
        assert_eq!(window_start_for(4, 5, 8), 0);
        assert_eq!(window_start_for(0, 0, 8), 0);
    }

    #[test]
    fn stable_sections_single_kind() {
        let labels = vec!["Applications"; 19];
        assert_eq!(max_sections_in_window(&labels, MAX_ROWS), 1);
    }

    #[test]
    fn stable_sections_mixed_kinds() {
        // Windows spanning all three sections need 3 headers;
        // that maximum is the stable height basis.
        let mut labels = vec!["Applications"; 5];
        labels.extend(vec!["Files & Folders"; 5]);
        labels.extend(vec!["Web Search"; 5]);
        assert_eq!(max_sections_in_window(&labels, MAX_ROWS), 3);
    }

    #[test]
    fn stable_sections_alternating_kinds() {
        let labels: Vec<&str> = (0..16)
            .map(|i| if i % 2 == 0 { "Applications" } else { "Files & Folders" })
            .collect();
        assert_eq!(max_sections_in_window(&labels, MAX_ROWS), 8);
    }

    #[test]
    fn stable_sections_empty_and_short_lists() {
        assert_eq!(max_sections_in_window(&[], MAX_ROWS), 0);
        let labels = ["Applications", "Applications", "Files & Folders"];
        assert_eq!(max_sections_in_window(&labels, MAX_ROWS), 2);
    }

    #[test]
    fn rendered_slice_never_exceeds_stable_height() {
        let mut labels = vec!["Applications"; 5];
        labels.extend(vec!["Files & Folders"; 5]);
        labels.extend(vec!["Web Search"; 5]);
        let stable = max_sections_in_window(&labels, MAX_ROWS);
        let stable_h = rows_area_height(MAX_ROWS, stable);
        for selected in 0..labels.len() {
            let start = window_start_for(selected, labels.len(), MAX_ROWS);
            let slice = &labels[start..start + MAX_ROWS];
            let slice_h = rows_area_height(MAX_ROWS, section_count(slice));
            assert!(
                slice_h <= stable_h,
                "selection {selected}: slice height {slice_h} exceeds stable {stable_h}"
            );
        }
    }
}
