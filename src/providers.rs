//! Search providers: `.desktop` apps and a home-folder file index,
//! a small calculator, web shortcuts, and system actions.
//! All filesystem walking happens on a worker thread (`scan_index`);
//! query matching runs over the in-memory index only.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;

// ------------------------------------------------------------ index

#[derive(Clone, Debug)]
pub struct AppEntry {
    pub name: String,
    pub exec: String,
    #[allow(dead_code)] // kept for debugging; resolution uses icon_path
    pub icon: String,
    /// Resolved freedesktop icon file, when found at scan time.
    pub icon_path: Option<PathBuf>,
    pub terminal: bool,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    /// Depth below the search root (0 = directly in a root).
    /// Ranking penalizes depth so shallow user files beat deep
    /// nested matches (theme packs, installs, build trees).
    pub depth: u32,
}

#[derive(Default)]
pub struct Index {
    pub apps: Vec<AppEntry>,
    pub files: Vec<FileEntry>,
}

const SKIP_DIRS: &[&str] = &[
    ".cache", ".cargo", ".rustup", ".git", "target", "node_modules",
    "__pycache__", "vendor", ".local/share/Trash", ".mozilla", ".vscode",
];

/// Walk app dirs and the home folder once, off the UI thread.
pub fn scan_index(tx: mpsc::Sender<Index>) {
    std::thread::spawn(move || {
        let _ = tx.send(build_index());
    });
}

fn build_index() -> Index {
    let mut apps = Vec::new();
    let home = home_dir();
    let mut dirs: Vec<PathBuf> = [
        "/usr/share/applications",
        "/var/lib/flatpak/exports/share/applications",
        "/snap/share/applications",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    dirs.push(home.join(".local/share/applications"));
    dirs.push(home.join(".local/share/flatpak/exports/share/applications"));
    let mut seen: Vec<String> = Vec::new();
    for dir in &dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Some(app) = parse_desktop(&p) {
                if seen.contains(&app.name) {
                    continue;
                }
                seen.push(app.name.clone());
                apps.push(app);
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());

    let mut files = Vec::new();
    let (roots, excludes) = search_scope_at(&home, &search_roots_cfg_path(&home));
    for root in &roots {
        if !is_excluded(root, &excludes) {
            walk_home(root, 0, &mut files, &excludes);
        }
    }
    Index { apps, files }
}

/// Search roots: the user's `folders.txt` when present and
/// non-empty (one folder per line, `#` comments, `~/` expands
/// to home), otherwise the home folder alone. Roots are walked
/// independently, so depth is relative to the chosen root.
fn search_roots_cfg_path(home: &Path) -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|b| !b.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    base.join("keybeam").join("folders.txt")
}

fn search_roots(home: &Path) -> Vec<PathBuf> {
    search_roots_at(home, &search_roots_cfg_path(home))
}

fn search_roots_at(home: &Path, cfg: &Path) -> Vec<PathBuf> {
    search_scope_at(home, cfg).0
}

/// Effective scope: positive roots plus `-path` exclusions.
/// A missing/empty config means the implicit home root with
/// no exclusions; a config with only exclusions keeps the
/// implicit home root so subtrees can be carved out of it.
fn search_scope_at(home: &Path, cfg: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    if let Ok(text) = std::fs::read_to_string(cfg) {
        let (roots, excludes) = parse_search_scope(&text, home);
        if !roots.is_empty() || !excludes.is_empty() {
            let roots = if roots.is_empty() {
                vec![home.to_path_buf()]
            } else {
                roots
            };
            return (roots, excludes);
        }
    }
    (vec![home.to_path_buf()], Vec::new())
}

fn expand_root_path(line: &str, home: &Path) -> PathBuf {
    if line == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = line.strip_prefix("~/") {
        return home.join(rest);
    }
    let path = PathBuf::from(line);
    if path.is_absolute() {
        path
    } else {
        home.join(path)
    }
}

fn parse_search_scope(text: &str, home: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut roots = Vec::new();
    let mut excludes = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('-') {
            excludes.push(expand_root_path(rest.trim(), home));
        } else {
            roots.push(expand_root_path(line, home));
        }
    }
    (roots, excludes)
}

fn parse_search_roots(text: &str, home: &Path) -> Vec<PathBuf> {
    parse_search_scope(text, home).0
}

/// True when `path` is an excluded folder or inside one.
fn is_excluded(path: &Path, excludes: &[PathBuf]) -> bool {
    excludes.iter().any(|e| path.starts_with(e))
}

/// Non-hidden subdirectories of `dir`, sorted: one level of
/// the tree the visual folder picker navigates.
fn folder_children(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let named = p
                .file_name()
                .map(|n| !n.to_string_lossy().starts_with('.'))
                .unwrap_or(false);
            named && p.is_dir()
        })
        .collect();
    v.sort();
    v
}

/// Full inclusion: covered by a root and not excluded.
fn folder_checked(folder: &Path, roots: &[PathBuf], excludes: &[PathBuf]) -> bool {
    roots.iter().any(|r| folder.starts_with(r)) && !is_excluded(folder, excludes)
}

/// Partial inclusion: not fully covered, but a selected root
/// lives strictly below this folder (tri-state checkbox).
fn folder_partial(folder: &Path, roots: &[PathBuf], excludes: &[PathBuf]) -> bool {
    !folder_checked(folder, roots, excludes)
        && roots.iter().any(|r| r.starts_with(folder) && r != folder)
        && !is_excluded(folder, excludes)
}

fn folder_picker_hits_at(
    q: &str,
    home: &Path,
    cfg: &Path,
    current: &Path,
) -> Vec<Hit> {
    let (roots, excludes) = search_scope_at(home, cfg);
    let ql = q.trim().to_lowercase();
    let mut hits = Vec::new();
    if ql.is_empty() {
        if let Some(parent) = current.parent() {
            hits.push(Hit::new(
                "..".into(),
                parent.to_string_lossy().to_string(),
                "foldernav",
                Act::NavigateFolder(parent.to_path_buf()),
            ));
        }
        // The browsed folder itself is selectable too (home
        // included): toggling it toggles its whole subtree.
        let self_name = current
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| current.to_string_lossy().to_string());
        let mut self_hit = Hit::new(
            self_name,
            current.to_string_lossy().to_string(),
            "folderpick",
            Act::ToggleFolder(current.to_path_buf()),
        );
        self_hit.checked = folder_checked(current, &roots, &excludes);
        self_hit.partial = folder_partial(current, &roots, &excludes);
        hits.push(self_hit);
    }
    for path in folder_children(current) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        let (include, ranges) = if ql.is_empty() {
            (true, Vec::new())
        } else if let Some((_, r)) = match_score(q.trim(), &name) {
            (true, r)
        } else if path.to_string_lossy().to_lowercase().contains(&ql) {
            (true, Vec::new())
        } else {
            (false, Vec::new())
        };
        if !include {
            continue;
        }
        let mut hit = Hit::new(
            name,
            path.to_string_lossy().to_string(),
            "folderpick",
            Act::ToggleFolder(path.clone()),
        );
        hit.checked = folder_checked(&path, &roots, &excludes);
        hit.partial = folder_partial(&path, &roots, &excludes);
        hit.title_matches = ranges;
        hits.push(hit);
    }
    hits
}

/// Visual folder picker rows for one directory level:
/// `..` plus subfolders with tri-state checkbox state from
/// the current `folders.txt` scope (roots and exclusions).
pub fn folder_picker_hits(q: &str, current: &Path) -> Vec<Hit> {
    let home = home_dir();
    let cfg = search_roots_cfg_path(&home);
    folder_picker_hits_at(q, &home, &cfg, current)
}

fn write_search_scope_at(cfg: &Path, roots: &[PathBuf], excludes: &[PathBuf]) {
    if let Some(dir) = cfg.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut lines: Vec<String> = roots
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    lines.extend(
        excludes
            .iter()
            .map(|p| format!("-{}", p.to_string_lossy())),
    );
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = std::fs::write(cfg, text);
}

/// Toggle one folder in the persisted scope, written to
/// `folders.txt` immediately. Unchecking a folder that is
/// an explicit root removes that root; unchecking one only
/// covered by an ancestor root adds a `-path` exclusion so
/// siblings stay selected. Checking removes ancestor
/// exclusions and adds the folder as a root when no
/// ancestor root already covers it.
fn toggle_search_folder_at(
    home: &Path,
    cfg: &Path,
    folder: &Path,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut roots, mut excludes) = search_scope_at(home, cfg);
    if folder_checked(folder, &roots, &excludes) {
        roots.retain(|r| r != folder);
        if folder_checked(folder, &roots, &excludes) {
            excludes.push(folder.to_path_buf());
        }
    } else {
        excludes.retain(|e| !folder.starts_with(e));
        if !roots.iter().any(|r| folder.starts_with(r)) {
            roots.push(folder.to_path_buf());
        }
    }
    // An empty root list would fall back to the implicit home
    // root on the next read, resurrecting unticked folders.
    // Persist a root exclusion instead: everything stays
    // unticked until the user checks something again (which
    // clears the "/" exclusion as an ancestor).
    if roots.is_empty() && !excludes.iter().any(|e| e.as_os_str() == "/") {
        excludes.push(PathBuf::from("/"));
    }
    roots.sort();
    roots.dedup();
    excludes.sort();
    excludes.dedup();
    write_search_scope_at(cfg, &roots, &excludes);
    (roots, excludes)
}

/// Toggle a folder in the user's persisted search scope.
pub fn toggle_search_folder(folder: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let home = home_dir();
    let cfg = search_roots_cfg_path(&home);
    toggle_search_folder_at(&home, &cfg, folder)
}

/// Score points lost per directory level below the search root.
const DEPTH_PENALTY: i32 = 40;

fn walk_home(dir: &Path, depth: u32, out: &mut Vec<FileEntry>, excludes: &[PathBuf]) {
    if out.len() > 60_000 || depth > 5 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
    for entry in entries {
        if out.len() > 60_000 {
            return;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        let is_dir = ft.is_dir();
        if is_dir {
            if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            if is_excluded(&path, excludes) {
                continue;
            }
            out.push(FileEntry { name, path: path.clone(), is_dir: true, depth });
            walk_home(&path, depth + 1, out, excludes);
        } else if ft.is_file() {
            if name.starts_with('.') {
                continue;
            }
            out.push(FileEntry { name, path, is_dir: false, depth });
        }
    }
}

fn parse_desktop(path: &Path) -> Option<AppEntry> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut name = None;
    let mut exec = None;
    let mut icon = String::new();
    let mut terminal = false;
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "Name" if name.is_none() && !k.contains('_') => name = Some(v.to_string()),
            "Exec" if exec.is_none() => exec = Some(clean_exec(v)),
            "Icon" => icon = v.to_string(),
            "Terminal" => terminal = v.eq_ignore_ascii_case("true"),
            "NoDisplay" if v.eq_ignore_ascii_case("true") => return None,
            "Hidden" if v.eq_ignore_ascii_case("true") => return None,
            _ => {}
        }
    }
    let icon_path = resolve_icon(&icon);
    Some(AppEntry {
        name: name?,
        exec: exec?,
        icon,
        icon_path,
        terminal,
    })
}

/// Strip freedesktop field codes (`%U`, `%f`, …) from an Exec line.
fn clean_exec(exec: &str) -> String {
    exec.split_whitespace()
        .filter(|t| !(t.starts_with('%') && t.len() <= 3 && *t != "%%"))
        .map(|t| t.replace("%%", "%"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Split an Exec-like string honouring quotes and backslashes.
fn split_exec(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = s.chars();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            '"' | '\'' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Resolve a freedesktop icon name to a file via a one-time scan
/// of every icon root: any theme, any size directory.
/// Scalable SVGs rank highest, then the largest raster sizes.
fn icon_index() -> &'static std::collections::HashMap<String, PathBuf> {
    static INDEX: std::sync::OnceLock<std::collections::HashMap<String, PathBuf>> =
        std::sync::OnceLock::new();
    INDEX.get_or_init(build_icon_index)
}

fn build_icon_index() -> std::collections::HashMap<String, PathBuf> {
    use std::collections::HashMap;
    let mut best: HashMap<String, (i32, PathBuf)> = HashMap::new();
    let mut offer = |name: String, score: i32, path: PathBuf| {
        let replace = match best.get(&name) {
            Some((cur, _)) => score > *cur,
            None => true,
        };
        if replace {
            best.insert(name, (score, path));
        }
    };
    fn scan_apps_dir(
        dir: &Path,
        rank: i32,
        offer: &mut impl FnMut(String, i32, PathBuf),
    ) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_string()) else {
                continue;
            };
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let score = rank * 10 + if ext == "svg" { 1 } else { 0 };
            offer(stem, score, path);
        }
    }
    fn size_rank(dirname: &str) -> Option<i32> {
        let (base, mult) = match dirname.strip_suffix("@2x") {
            Some(b) => (b, 2),
            None => (dirname, 1),
        };
        let (a, b) = base.split_once('x')?;
        if a != b {
            return None;
        }
        a.parse::<i32>().ok().map(|n| n * mult)
    }

    let home = home_dir();
    let roots = [
        home.join(".local/share/icons"),
        PathBuf::from("/usr/share/icons"),
        PathBuf::from("/var/lib/flatpak/exports/share/icons"),
        home.join(".local/share/flatpak/exports/share/icons"),
    ];
    for root in &roots {
        scan_apps_dir(&root.join("pixmaps"), 1, &mut offer);
        let Ok(themes) = std::fs::read_dir(root) else { continue };
        for theme in themes.flatten() {
            let theme_path = theme.path();
            if !theme_path.is_dir() {
                continue;
            }
            scan_apps_dir(&theme_path.join("apps"), 1, &mut offer);
            scan_apps_dir(&theme_path.join("apps/scalable"), 1000, &mut offer);
            let Ok(entries) = std::fs::read_dir(&theme_path) else { continue };
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let dname = entry.file_name().to_string_lossy().to_string();
                if dname == "scalable" {
                    scan_apps_dir(&dir.join("apps"), 1000, &mut offer);
                } else if let Some(rank) = size_rank(&dname) {
                    scan_apps_dir(&dir.join("apps"), rank, &mut offer);
                }
            }
        }
    }
    best.into_iter().map(|(k, (_, v))| (k, v)).collect()
}

/// The file manager's folder icon for the current theme,
/// resolved once per process (resolve_icon rescans theme
/// roots per call, which is too costly per keystroke).
pub fn folder_icon_path() -> Option<PathBuf> {
    static FOLDER: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOLDER
        .get_or_init(|| {
            // The app icon index only scans apps/ dirs under
            // share/icons roots, but folder icons live in
            // places/ and mimes/, and home-grown themes often
            // sit in ~/.icons. Walk those directly (once).
            const NAMES: [&str; 4] = ["folder", "inode-directory", "user-home", "folder-home"];
            let home = home_dir();
            let roots = [
                home.join(".icons"),
                home.join(".local/share/icons"),
                PathBuf::from("/usr/share/icons"),
            ];
            let mut best: Option<(i32, PathBuf)> = None;
            for root in &roots {
                let Ok(themes) = std::fs::read_dir(root) else {
                    continue;
                };
                for theme in themes.flatten() {
                    let theme_path = theme.path();
                    if !theme_path.is_dir() {
                        continue;
                    }
                    for cat in ["places", "mimes", "places/scalable", "mimes/scalable"] {
                        let cat_score = if cat.starts_with("places") { 300 } else { 200 };
                        let cat_dir = theme_path.join(cat);
                        let Ok(sizes) = std::fs::read_dir(&cat_dir) else {
                            continue;
                        };
                        let mut dir_list: Vec<PathBuf> =
                            sizes.flatten().map(|e| e.path()).collect();
                        if cat.ends_with("scalable") {
                            // Scalable categories hold files directly.
                            dir_list.push(cat_dir.clone());
                        }
                        for dir in dir_list {
                            if !dir.is_dir() {
                                continue;
                            }
                            let size_name = dir
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            let size_score = if size_name == "scalable" {
                                1000
                            } else {
                                size_name
                                    .split_once('x')
                                    .and_then(|(a, _)| a.parse::<i32>().ok())
                                    .unwrap_or(0)
                            };
                            let Ok(files) = std::fs::read_dir(&dir) else {
                                continue;
                            };
                            for f in files.flatten() {
                                let path = f.path();
                                let stem = path
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                if !NAMES.contains(&stem.as_str()) {
                                    continue;
                                }
                                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                                let mut score = cat_score + size_score;
                                if ext == "svg" {
                                    score += 10;
                                }
                                if best.as_ref().is_none_or(|(cur, _)| score > *cur) {
                                    best = Some((score, path));
                                }
                            }
                        }
                    }
                }
            }
            best.map(|(_, p)| p)
        })
        .clone()
}

/// Extensions treated as previewable images in file rows.
pub fn is_image_path(p: &Path) -> bool {
    match p.extension().and_then(|e| e.to_str()) {
        Some(e) => matches!(
            e.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
        ),
        None => false,
    }
}

pub(crate) fn resolve_icon(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if name.starts_with('/') {
        let p = PathBuf::from(name);
        if p.exists() {
            return Some(p);
        }
        for ext in ["svg", "png"] {
            let with_ext = p.with_extension(ext);
            if with_ext.exists() {
                return Some(with_ext);
            }
        }
        return None;
    }
    icon_index().get(name).cloned()
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

// ------------------------------------------------------------ fuzzy

/// Lowercased text with the byte range of each char in the original,
/// so matches can be reported as ranges of the original string.
struct LowerText {
    chars: Vec<char>,
    ranges: Vec<(usize, usize)>,
}

fn lower_text(text: &str) -> LowerText {
    let mut chars = Vec::new();
    let mut ranges = Vec::new();
    for lc in text.char_indices() {
        let (start, c) = lc;
        let end = start + c.len_utf8();
        for low in c.to_lowercase() {
            chars.push(low);
            ranges.push((start, end));
        }
    }
    LowerText { chars, ranges }
}

fn is_word_start(chars: &[char], idx: usize) -> bool {
    idx == 0 || !chars[idx - 1].is_alphanumeric()
}

/// Best contiguous occurrence of `q` in `t`: a word-start occurrence
/// wins over a mid-word one; otherwise the earliest occurrence wins.
/// Returns the char index where the occurrence starts.
fn find_substring(q: &[char], t: &LowerText) -> Option<usize> {
    if q.is_empty() || q.len() > t.chars.len() {
        return None;
    }
    let mut best_mid: Option<usize> = None;
    for start in 0..=(t.chars.len() - q.len()) {
        if t.chars[start..start + q.len()] == *q {
            if is_word_start(&t.chars, start) {
                return Some(start);
            }
            if best_mid.is_none() {
                best_mid = Some(start);
            }
        }
    }
    best_mid
}

fn byte_ranges(t: &LowerText, idxs: &[usize]) -> Vec<(usize, usize)> {
    // Adjacent matched chars merge into one range so a contiguous
    // substring highlights as a single run.
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &i in idxs {
        let (start, end) = t.ranges[i];
        if let Some(last) = out.last_mut() {
            if last.1 == start {
                last.1 = end;
                continue;
            }
        }
        out.push((start, end));
    }
    out
}

/// Tiered relevance match of `query` against a title (app name, file
/// name, or system-action title). Tiers, highest first:
///
/// 1. Exact substring — whole-string equality, whole-string prefix,
///    then a word-start substring (which covers word-prefix matches
///    such as `zen` in `Zen Browser` or `brows` in `Browser`), then a
///    mid-word substring. Within a tier, earlier and shorter wins.
/// 2. Constrained subsequence — the tightest alignment of the query
///    chars in order is kept only when it is dense: matched chars
///    must cover at least 40% of the span from first to last match
///    and no gap between consecutive matches may skip more than 4
///    chars. So `zbr` matches `Zen Browser` (span 6, density 3/6,
///    gaps 3 and 0) but `sed` does not match `Software Updater`
///    (tightest span 11, density 3/11, gap 6) or `suspend` via the
///    old scattered-subsequence rule.
///
/// Returns the score and the matched byte ranges in `text`
/// (one contiguous range for a substring, one range per matched
/// char for a subsequence). An empty query matches with score 0.
pub fn match_score(query: &str, text: &str) -> Option<(i32, Vec<(usize, usize)>)> {
    let q: Vec<char> = query.trim().to_lowercase().chars().collect();
    if q.is_empty() {
        return Some((0, Vec::new()));
    }
    let t = lower_text(text);

    if let Some(start) = find_substring(&q, &t) {
        let penalty = (start * 8 + (t.chars.len() - q.len()) * 2).min(800) as i32;
        let base = if start == 0 && t.chars.len() == q.len() {
            10000
        } else if start == 0 {
            9000
        } else if is_word_start(&t.chars, start) {
            8000
        } else {
            7000
        };
        let idxs: Vec<usize> = (start..start + q.len()).collect();
        return Some((base - penalty, byte_ranges(&t, &idxs)));
    }

    if q.len() < 2 {
        return None;
    }
    // Tightest subsequence alignment: for each possible first-char
    // position take the earliest completion, keep the smallest span
    // (then the earliest start).
    let mut best: Option<(usize, usize, Vec<usize>)> = None;
    for first in 0..t.chars.len() {
        if t.chars[first] != q[0] {
            continue;
        }
        let mut idxs = vec![first];
        let mut pos = first + 1;
        let mut ok = true;
        for qc in &q[1..] {
            match (pos..t.chars.len()).find(|&i| t.chars[i] == *qc) {
                Some(i) => {
                    idxs.push(i);
                    pos = i + 1;
                }
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let span = idxs[idxs.len() - 1] - first + 1;
        let replace = match &best {
            Some((bspan, _, _)) => span < *bspan,
            None => true,
        };
        if replace {
            best = Some((span, first, idxs));
        }
    }
    let (span, _, idxs) = best?;
    let max_gap = idxs.windows(2).map(|w| w[1] - w[0] - 1).max().unwrap_or(0);
    // Density >= 2/5 (40%) and no gap skipping more than 4 chars.
    if q.len() * 5 < span * 2 || max_gap > 4 {
        return None;
    }
    let skipped: usize = idxs.windows(2).map(|w| w[1] - w[0] - 1).sum();
    let penalty = ((span * 10 + skipped * 5).min(800)) as i32;
    Some((2000 - penalty, byte_ranges(&t, &idxs)))
}

/// Strict fallback match used for Exec basenames and system-action
/// keywords: only a contiguous substring counts, never a scattered
/// subsequence. `base` keeps fallbacks below every title match.
fn substring_score(
    query: &str,
    text: &str,
    base: i32,
) -> Option<(i32, Vec<(usize, usize)>)> {
    let q: Vec<char> = query.trim().to_lowercase().chars().collect();
    if q.is_empty() {
        return Some((base, Vec::new()));
    }
    let t = lower_text(text);
    let start = find_substring(&q, &t)?;
    let penalty = (start * 4 + t.chars.len().saturating_sub(q.len())).min(300) as i32;
    let idxs: Vec<usize> = (start..start + q.len()).collect();
    Some((base - penalty, byte_ranges(&t, &idxs)))
}

/// Binary basename of an Exec line, for the strict app fallback:
/// `/usr/bin/mpv --fs` gives `mpv`; `env FOO=1 code` gives `code`.
fn exec_basename(exec: &str) -> String {
    let mut tokens = split_exec(exec).into_iter();
    let Some(mut first) = tokens.next() else { return String::new() };
    if first == "env" {
        match tokens.find(|t| !t.contains('=')) {
            Some(t) => first = t,
            None => return String::new(),
        }
    }
    Path::new(&first)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or(first)
}

/// Backwards-compatible score-only wrapper over [`match_score`].
#[allow(dead_code)] // kept as the strict oracle the tiered matcher is tested against
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    match_score(query, text).map(|(s, _)| s)
}

// ------------------------------------------------------------ calculator

/// Evaluate a maths expression to a formatted string, or `None`
/// when the input is not maths. Supports `+ - * / ^`, parentheses,
/// postfix `%` (divide by 100), `sqrt(…)`, and the constants `pi`, `e`.
pub fn calc(query: &str) -> Option<String> {
    let q = query
        .trim()
        .replace('×', "*")
        .replace('÷', "/")
        .replace('−', "-")
        .replace(',', "");
    let lower = q.to_lowercase();
    if lower.is_empty()
        || !lower.chars().all(|c| {
            c.is_ascii_digit() || "+-*/^%().e".contains(c) || c.is_whitespace()
                || lower.starts_with("sqrt") || lower.starts_with('p')
        })
        || !(q.contains('+') || q.contains('-') || q.contains('*')
            || q.contains('/') || q.contains('^') || q.contains('(')
            || q.ends_with('%') || lower.contains("sqrt"))
    {
        return None;
    }
    let mut p = Parser { chars: lower.chars().collect(), pos: 0 };
    let v = p.expr()?;
    p.skip_ws();
    if p.pos != p.chars.len() {
        return None;
    }
    if !v.is_finite() {
        return None;
    }
    Some(format_number(v))
}

fn format_number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }
    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace()) {
            self.pos += 1;
        }
    }
    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('+') => {
                    self.pos += 1;
                    v += self.term()?;
                }
                Some('-') => {
                    self.pos += 1;
                    v -= self.term()?;
                }
                _ => return Some(v),
            }
        }
    }
    fn term(&mut self) -> Option<f64> {
        let mut v = self.factor()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('*') => {
                    self.pos += 1;
                    v *= self.factor()?;
                }
                Some('/') => {
                    self.pos += 1;
                    let d = self.factor()?;
                    if d == 0.0 {
                        return None;
                    }
                    v /= d;
                }
                _ => return Some(v),
            }
        }
    }
    fn factor(&mut self) -> Option<f64> {
        self.skip_ws();
        if self.peek() == Some('-') {
            self.pos += 1;
            return self.factor().map(|v| -v);
        }
        if self.peek() == Some('+') {
            self.pos += 1;
            return self.factor();
        }
        let base = self.power()?;
        self.skip_ws();
        if self.peek() == Some('^') {
            self.pos += 1;
            let e = self.factor()?;
            Some(base.powf(e))
        } else {
            Some(base)
        }
    }
    fn power(&mut self) -> Option<f64> {
        self.skip_ws();
        let mut v = self.atom()?;
        // Postfix percent: 50% means 0.5.
        loop {
            self.skip_ws();
            if self.peek() == Some('%') {
                self.pos += 1;
                v /= 100.0;
            } else {
                break;
            }
        }
        Some(v)
    }
    fn atom(&mut self) -> Option<f64> {
        self.skip_ws();
        match self.peek()? {
            '(' => {
                self.pos += 1;
                let v = self.expr()?;
                self.skip_ws();
                if self.peek() == Some(')') {
                    self.pos += 1;
                    Some(v)
                } else {
                    None
                }
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = self.pos;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.pos += 1;
                }
                self.chars[start..self.pos].iter().collect::<String>().parse().ok()
            }
            c if c.is_ascii_alphabetic() => {
                let start = self.pos;
                while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                    self.pos += 1;
                }
                match self.chars[start..self.pos].iter().collect::<String>().as_str() {
                    "pi" => Some(std::f64::consts::PI),
                    "e" => Some(std::f64::consts::E),
                    "sqrt" => {
                        self.skip_ws();
                        if self.peek() != Some('(') {
                            return None;
                        }
                        self.pos += 1;
                        let v = self.expr()?;
                        self.skip_ws();
                        if self.peek() == Some(')') && v >= 0.0 {
                            self.pos += 1;
                            Some(v.sqrt())
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

// ------------------------------------------------------------ hits

#[derive(Clone, Debug)]
pub enum Act {
    LaunchApp(usize),
    OpenFile(usize),
    CopyText(String),
    /// Paste clipboard-history entry by snapshot index.
    CopyClip(usize),
    OpenUrl(String),
    Sys(&'static str),
    /// Pick/unpick a search folder (visual folder picker).
    ToggleFolder(PathBuf),
    /// Descend/ascend in the folder picker tree.
    NavigateFolder(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    /// Tile kind: "app", "file", "calc", "web", or "sys".
    pub kind: &'static str,
    pub act: Act,
    /// Real app icon file for app hits; the view falls back to a
    /// generic glyph tile when this is `None`.
    pub icon: Option<PathBuf>,
    /// Image-file preview: when set, the view decodes a
    /// centre-cropped thumbnail from this path and falls back
    /// to the generic glyph tile on any decode failure.
    pub thumb: Option<PathBuf>,
    pub is_dir: bool,
    /// Picker checkbox state for folderpick hits.
    pub checked: bool,
    /// Tri-state picker: a selected root lives strictly
    /// below this folder, so it is only partly included.
    pub partial: bool,
    /// Byte ranges in `title` matched by the query, for highlight
    /// rendering. Empty when the query matched only a fallback field
    /// (Exec basename or system-action keywords) or not at all.
    pub title_matches: Vec<(usize, usize)>,
}

impl Hit {
    fn new(title: String, sub: String, kind: &'static str, act: Act) -> Self {
        Self { title, sub, kind, act, icon: None, thumb: None, is_dir: false, checked: false, partial: false, title_matches: Vec::new() }
    }
}

pub struct SysAction {
    pub id: &'static str,
    pub title: &'static str,
    pub sub: &'static str,
    pub keywords: &'static str,
}

pub const SYS_ACTIONS: &[SysAction] = &[
    SysAction { id: "dark", title: "Toggle dark mode", sub: "Switch light and dark theme", keywords: "dark light theme appearance mode" },
    SysAction { id: "sleep", title: "Sleep", sub: "Suspend the system", keywords: "sleep suspend hibernate" },
    SysAction { id: "lock", title: "Lock screen", sub: "Lock the current session", keywords: "lock screen secure" },
    SysAction { id: "screenshot", title: "Take screenshot", sub: "Select an area to capture", keywords: "screenshot screen capture photo" },
    SysAction { id: "terminal", title: "Open terminal", sub: "Launch a terminal window", keywords: "terminal shell console" },
    SysAction { id: "settings", title: "Open Settings", sub: "GNOME Settings", keywords: "settings preferences config" },
    SysAction { id: "folders", title: "Search folders…", sub: "Pick which folders file search scans", keywords: "folders search folders pick select folders.txt restrict" },
    SysAction { id: "wifi", title: "Toggle Wi-Fi", sub: "Turn Wi-Fi on or off", keywords: "wifi wireless network internet" },
    SysAction { id: "bluetooth", title: "Toggle Bluetooth", sub: "Turn Bluetooth on or off", keywords: "bluetooth wireless pair" },
    SysAction { id: "logout", title: "Log out", sub: "End this session", keywords: "logout logoff sign out session" },
    SysAction { id: "reboot", title: "Restart", sub: "Restart the system", keywords: "restart reboot" },
    SysAction { id: "poweroff", title: "Shut down", sub: "Power off the system", keywords: "shutdown power off turn off" },
];

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// One fully-qualified emoji row from the vendored Unicode 18
/// dataset (assets/emoji.tsv: emoji, short name, CLDR keywords).
/// Licence: Unicode License V3 (assets/UNICODE-LICENSE.txt).
pub struct EmojiEntry {
    pub emoji: &'static str,
    pub name: &'static str,
    name_lc: String,
    kw_lc: String,
    has_tone: bool,
}

static EMOJI_TSV: &str = include_str!("../assets/emoji.tsv");

fn emoji_entries() -> &'static [EmojiEntry] {
    static ENTRIES: std::sync::OnceLock<Vec<EmojiEntry>> = std::sync::OnceLock::new();
    ENTRIES.get_or_init(|| {
        EMOJI_TSV
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let emoji = parts.next()?;
                let name = parts.next()?;
                let kw = parts.next().unwrap_or("");
                Some(EmojiEntry {
                    emoji,
                    name,
                    name_lc: name.to_lowercase(),
                    kw_lc: kw.to_lowercase(),
                    has_tone: emoji
                        .chars()
                        .any(|c| ('\u{1f3fb}'..='\u{1f3ff}').contains(&c)),
                })
            })
            .collect()
    })
}

fn emoji_hit(e: &EmojiEntry, ranges: Vec<(usize, usize)>) -> Hit {
    let mut hit = Hit::new(
        e.name.to_string(),
        "Enter copies the emoji".into(),
        "emoji",
        Act::CopyText(e.emoji.to_string()),
    );
    hit.title_matches = ranges;
    hit
}

/// Most-used emoji counts, persisted as `emoji<TAB>count` lines
/// under the state dir. The bare collection leads with the most
/// used emoji so the first grid row becomes personal over time.
fn emoji_usage_path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|b| !b.as_os_str().is_empty())
        .or_else(|| std::env::home_dir().map(|h| h.join(".local").join("state")))
        .unwrap_or_else(|| PathBuf::from(".local").join("state"));
    base.join("keybeam").join("emoji-usage.tsv")
}

fn emoji_usage() -> &'static std::sync::Mutex<std::collections::HashMap<String, u32>> {
    static USAGE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, u32>>,
    > = std::sync::OnceLock::new();
    USAGE.get_or_init(|| {
        let mut map = std::collections::HashMap::new();
        if let Ok(text) = std::fs::read_to_string(emoji_usage_path()) {
            for line in text.lines() {
                if let Some((emoji, count)) = line.split_once('\t')
                    && let Ok(n) = count.trim().parse::<u32>()
                {
                    map.insert(emoji.to_string(), n);
                }
            }
        }
        std::sync::Mutex::new(map)
    })
}

/// Record one use of an emoji (copy action) and persist the
/// counts. Best effort: a write failure changes nothing visible.
pub fn record_emoji_use(emoji: &str) {
    let Ok(mut g) = emoji_usage().lock() else { return };
    *g.entry(emoji.to_string()).or_insert(0) += 1;
    let path = emoji_usage_path();
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_ok()
    {
        let mut body = String::new();
        for (e, n) in g.iter() {
            body.push_str(e);
            body.push('\t');
            body.push_str(&n.to_string());
            body.push('\n');
        }
        let _ = std::fs::write(&path, body);
    }
}

/// Bare-collection order: highest use count first; ties and
/// unused entries keep dataset order.
pub fn order_by_usage<'a>(
    entries: &'a [EmojiEntry],
    usage: &std::collections::HashMap<String, u32>,
) -> Vec<&'a EmojiEntry> {
    let mut indexed: Vec<(usize, &EmojiEntry)> = entries.iter().enumerate().collect();
    indexed.sort_by(|a, b| {
        let ca = usage.get(a.1.emoji).copied().unwrap_or(0);
        let cb = usage.get(b.1.emoji).copied().unwrap_or(0);
        cb.cmp(&ca).then_with(|| a.0.cmp(&b.0))
    });
    indexed.into_iter().map(|(_, e)| e).collect()
}

/// Emoji search: every whitespace token must substring-match the
/// short name or a CLDR keyword. Ranked by the tiered name score,
/// toneless forms first on ties so skin-tone variants do not
/// flood the top rows. An empty query returns the popular page.
pub fn emoji_search(query: &str, limit: usize) -> Vec<Hit> {
    let entries = emoji_entries();
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        // Bare emoji mode browses the full collection, most
        // used first (dataset order for the rest); the grid
        // windows 48 at a time.
        let usage = emoji_usage()
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        return order_by_usage(entries, &usage)
            .into_iter()
            .map(|e| emoji_hit(e, Vec::new()))
            .collect();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(i32, bool, &EmojiEntry, Vec<(usize, usize)>)> = Vec::new();
    for e in entries {
        if !tokens
            .iter()
            .all(|t| e.name_lc.contains(t) || e.kw_lc.contains(t))
        {
            continue;
        }
        let (score, ranges) = match_score(&q, e.name).unwrap_or((400, Vec::new()));
        scored.push((score, e.has_tone, e, ranges));
    }
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.name.cmp(b.2.name))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|(_, _, e, ranges)| emoji_hit(e, ranges))
        .collect()
}

/// One clipboard-history entry. Images live on disk under the
/// cache dir; an entry is only stored after its bytes fully
/// decode, so a stored image can never render broken.
#[derive(Clone, Debug)]
pub enum ClipEntry {
    Text(String),
    Image {
        png: PathBuf,
        thumb: PathBuf,
        w: u32,
        h: u32,
    },
}

/// Recent clipboard items, newest first, capped at 5.
/// Daemon-lived (process-wide static): the panel window is
/// recreated per open, so history cannot live in the view.
#[derive(Clone, Debug, Default)]
pub struct ClipHistory {
    pub entries: std::collections::VecDeque<ClipEntry>,
}

pub const CLIP_CAP: usize = 5;

/// The last text WE wrote to the clipboard (emoji/calc copy or
/// a restored history entry). Capture must not mistake it for a
/// fresh user copy on the next open: peeking keeps it ignored
/// while the clipboard still holds it, and the first different
/// capture clears it. Images need no registry: stored images
/// dedupe by content hash in `push_image`.
fn self_write() -> &'static std::sync::Mutex<Option<String>> {
    static SELF: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
        std::sync::OnceLock::new();
    SELF.get_or_init(|| std::sync::Mutex::new(None))
}

pub fn note_self_write(text: &str) {
    if let Ok(mut g) = self_write().lock() {
        *g = Some(text.to_string());
    }
}

pub fn is_self_write(text: &str) -> bool {
    self_write()
        .lock()
        .map(|g| g.as_deref() == Some(text))
        .unwrap_or(false)
}

pub fn clear_self_write() {
    if let Ok(mut g) = self_write().lock() {
        *g = None;
    }
}

pub fn clip_history() -> &'static std::sync::Arc<std::sync::Mutex<ClipHistory>> {
    static HIST: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<ClipHistory>>> =
        std::sync::OnceLock::new();
    HIST.get_or_init(|| std::sync::Arc::new(std::sync::Mutex::new(ClipHistory::default())))
}

fn clip_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    let dir = base.join("keybeam").join("clipboard");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn is_link_text(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty()
        && !t.chars().any(char::is_whitespace)
        && (t.starts_with("http://") || t.starts_with("https://"))
}

impl ClipHistory {
    pub fn snapshot(&self) -> Vec<ClipEntry> {
        self.entries.iter().cloned().collect()
    }

    fn push_entry(&mut self, entry: ClipEntry) {
        self.entries.push_front(entry);
        while self.entries.len() > CLIP_CAP {
            if let Some(ClipEntry::Image { png, thumb, .. }) = self.entries.pop_back() {
                let _ = std::fs::remove_file(&png);
                let _ = std::fs::remove_file(&thumb);
            }
        }
    }

    pub fn push_text(&mut self, text: &str) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        let mut text = text.to_string();
        if text.len() > 1_000_000 {
            text.truncate(1_000_000);
            while !text.is_char_boundary(text.len()) {
                text.pop();
            }
        }
        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| matches!(e, ClipEntry::Text(t) if t == &text))
        {
            let e = self.entries.remove(pos).expect("position exists");
            self.entries.push_front(e);
            return true;
        }
        self.push_entry(ClipEntry::Text(text));
        true
    }

    /// Validate-then-store an image. Returns false (and stores
    /// nothing) for corrupt, oversized, or unwritable images.
    pub fn push_image(&mut self, bytes: &[u8]) -> bool {
        const MAX_BYTES: usize = 25_000_000;
        const MAX_PIXELS: u64 = 50_000_000;
        if bytes.is_empty() || bytes.len() > MAX_BYTES {
            return false;
        }
        let img = match image::load_from_memory(bytes) {
            Ok(i) => i,
            Err(_) => return false,
        };
        let (w, h) = (img.width(), img.height());
        if w == 0 || h == 0 || w as u64 * h as u64 > MAX_PIXELS {
            return false;
        }
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut hasher);
        let hash = format!("{:016x}", hasher.finish());
        let Some(dir) = clip_dir() else { return false };
        let png = dir.join(format!("{hash}.png"));
        if let Some(pos) = self.entries.iter().position(|e| {
            matches!(e, ClipEntry::Image { png: p, .. } if p == &png)
        }) {
            let e = self.entries.remove(pos).expect("position exists");
            self.entries.push_front(e);
            return true;
        }
        if std::fs::write(&png, bytes).is_err() {
            return false;
        }
        let thumb = dir.join(format!("{hash}_thumb.png"));
        let rgba = img.to_rgba8();
        let side = rgba.width().min(rgba.height());
        let x = (rgba.width() - side) / 2;
        let y = (rgba.height() - side) / 2;
        let cropped = image::imageops::crop_imm(&rgba, x, y, side, side).to_image();
        let resized = image::imageops::resize(
            &cropped,
            112,
            112,
            image::imageops::FilterType::Lanczos3,
        );
        if image::DynamicImage::ImageRgba8(resized).save(&thumb).is_err() {
            let _ = std::fs::remove_file(&png);
            return false;
        }
        // Re-decode the written thumbnail: only displayable
        // images ever enter the history.
        match std::fs::read(&thumb) {
            Ok(b) if image::load_from_memory(&b).is_ok() => {}
            _ => {
                let _ = std::fs::remove_file(&png);
                let _ = std::fs::remove_file(&thumb);
                return false;
            }
        }
        self.push_entry(ClipEntry::Image { png, thumb, w, h });
        true
    }
}

/// Best-effort image restore via wl-copy (GPUI's Wayland
/// clipboard write is text-only). False when unavailable.
pub fn try_wl_copy_image(png: &Path) -> bool {
    use std::os::unix::process::CommandExt;
    let Ok(file) = std::fs::File::open(png) else {
        return false;
    };
    Command::new("wl-copy")
        .args(["--type", "image/png"])
        .stdin(Stdio::from(file))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .is_ok()
}

/// Clipboard-mode hits for the `clip …` / `clipboard …` prefix.
/// Empty rest shows every entry (max 5, newest first).
/// One-line preview of copied text: whitespace (including
/// newlines) flattened to single spaces, cut at 64 chars with
/// an ellipsis so long copies truncate cleanly in the row.
pub fn clip_preview(text: &str) -> String {
    let flat: Vec<&str> = text.split_whitespace().collect();
    let flat = flat.join(" ");
    const MAX: usize = 64;
    if flat.chars().count() > MAX {
        let mut cut: String = flat.chars().take(MAX).collect();
        cut.push('\u{2026}');
        cut
    } else {
        flat
    }
}

fn domain_of(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let host = rest.split(['/', ':', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.to_lowercase())
    }
}

fn favicon_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    let dir = base.join("keybeam").join("favicons");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Cached link-preview icon for a domain. On a cache miss,
/// starts one background fetch (Google's favicon service) and
/// returns None; the row shows the link glyph until the file
/// lands, then the preview on the next rebuild.
fn favicon_cached_or_fetch(domain: &str) -> Option<PathBuf> {
    let path = favicon_dir()?.join(format!("{domain}.png"));
    if path.exists() {
        return Some(path);
    }
    let set = set_global_inflight();
    let fresh = set.lock().map(|mut g| g.insert(domain.to_string())).unwrap_or(false);
    if fresh {
        let domain = domain.to_string();
        std::thread::spawn(move || {
            let tmp = path.with_extension("tmp.png");
            let url = format!("https://www.google.com/s2/favicons?domain={domain}&sz=64");
            let ok = Command::new("curl")
                .args(["-sL", "--fail", "--max-time", "6", "-o"])
                .arg(&tmp)
                .arg(&url)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
                && std::fs::metadata(&tmp).map(|m| m.len() > 0).unwrap_or(false);
            if ok {
                let _ = std::fs::rename(&tmp, &path);
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
            if let Ok(mut g) = set_global_inflight().lock() {
                g.remove(&domain);
            }
        });
    }
    None
}

/// Ready-made link preview for a row title, if its favicon
/// has landed in the cache (see `favicon_cached_or_fetch`).
/// Google's own icon for the default web-search row, fetched
/// and cached like link favicons.
pub fn google_favicon() -> Option<PathBuf> {
    favicon_cached_or_fetch("www.google.com")
}

pub fn favicon_for_link(title: &str) -> Option<PathBuf> {
    if !is_link_text(title) {
        return None;
    }
    favicon_cached_or_fetch(&domain_of(title)?)
}

fn set_global_inflight() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    // Same set as in favicon_cached_or_fetch; kept in one place
    // so the fetch thread can clear its in-flight mark.
    static INFLIGHT: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashSet<String>>,
    > = std::sync::OnceLock::new();
    INFLIGHT.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

pub fn clip_search(rest: &str) -> Vec<Hit> {
    let snap = clip_history()
        .lock()
        .map(|g| g.snapshot())
        .unwrap_or_default();
    let rest_lc = rest.trim().to_lowercase();
    let mut out = Vec::new();
    for (i, entry) in snap.iter().enumerate() {
        match entry {
            ClipEntry::Text(t) => {
                if !rest_lc.is_empty() && !t.to_lowercase().contains(&rest_lc) {
                    continue;
                }
                let preview = clip_preview(t);
                let link = is_link_text(t);
                let mut hit = Hit::new(
                    preview.clone(),
                    if link {
                        "Link — Enter copies".into()
                    } else {
                        "Copied text — Enter copies".into()
                    },
                    "clip",
                    Act::CopyClip(i),
                );
                hit.icon = Some(PathBuf::from(if link {
                    "icons/huge/link-01.svg"
                } else {
                    "icons/huge/text-01.svg"
                }));
                if link {
                    if let Some(domain) = domain_of(t)
                        && let Some(fav) = favicon_cached_or_fetch(&domain)
                    {
                        hit.thumb = Some(fav);
                    }
                }
                if !rest_lc.is_empty() {
                    if let Some((_, ranges)) = match_score(rest.trim(), &preview) {
                        hit.title_matches = ranges;
                    }
                }
                out.push(hit);
            }
            ClipEntry::Image { thumb, w, h, .. } => {
                if !rest_lc.is_empty() && rest_lc != "image" {
                    continue;
                }
                let mut hit = Hit::new(
                    format!("Image {w}×{h}"),
                    "Enter copies the image".into(),
                    "clip",
                    Act::CopyClip(i),
                );
                hit.thumb = Some(thumb.clone());
                out.push(hit);
            }
        }
    }
    out
}

/// True when the query reads as a numeric expression (digits
/// and arithmetic symbols only, with at least one digit). Such
/// queries lead with the calculator result instead of burying
/// it under filename matches like "Screenshot ... 14-55-56".
fn is_numeric_query(q: &str) -> bool {
    let t = q.trim();
    !t.is_empty()
        && t.chars().any(|c| c.is_ascii_digit())
        && t.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | '*' | '/' | '(' | ')' | '%' | '^' | ',' | ' ' | '\t'))
}

pub fn build_hits(query: &str, index: &Index) -> Vec<Hit> {
    let q = query.trim();
    let mut hits: Vec<Hit> = Vec::new();

    // Clipboard mode: `clip …` / `clipboard …` lists recent copies.
    if let Some(rest) = q.strip_prefix("clipboard ") {
        return clip_search(rest);
    }
    if let Some(rest) = q.strip_prefix("clip ") {
        return clip_search(rest);
    }
    if q == "clip" || q == "clipboard" {
        return clip_search("");
    }

    // Emoji mode: `emoji …` returns only emoji hits.
    if let Some(rest) = q.strip_prefix("emoji ") {
        return emoji_search(rest, 96);
    }
    if q == "emoji" {
        return emoji_search("", 96);
    }

    // Web prefixes: g …, yt …, gh …
    for (prefix, label, base) in [
        ("g ", "Google", "https://www.google.com/search?q="),
        ("yt ", "YouTube", "https://www.youtube.com/results?search_query="),
        ("gh ", "GitHub", "https://github.com/search?q="),
    ] {
        if let Some(rest) = q.strip_prefix(prefix) {
            if !rest.is_empty() {
                let mut hit = Hit::new(
                    format!("Search {label} for “{rest}”"),
                    base.to_string(),
                    "web",
                    Act::OpenUrl(format!("{base}{}", url_encode(rest))),
                );
                if let Some((_, ranges)) = match_score(rest, &hit.title) {
                    hit.title_matches = ranges;
                }
                hits.push(hit);
            }
            return hits;
        }
    }

    // No auto-suggestions on an empty query: the view shows a hint
    // line instead, and results appear only once the user types.
    if q.is_empty() {
        return hits;
    }

    // Bare answer row: title is the result alone; the view
    // renders "=" as the tile graphic. No subtext.
    let calc_hit = calc(q).map(|r| {
        Hit::new(
            r.clone(),
            String::new(),
            "calc",
            Act::CopyText(r),
        )
    });

    // Apps: tiered match on the name; the Exec binary basename is a
    // strict substring-only fallback (its ranges do not apply to the
    // title, so title_matches stays empty for fallback hits).
    let mut apps: Vec<(i32, Vec<(usize, usize)>, usize)> = index
        .apps
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            if let Some((s, ranges)) = match_score(q, &a.name) {
                Some((s, ranges, i))
            } else {
                substring_score(q, &exec_basename(&a.exec), 500).map(|(s, _)| (s, Vec::new(), i))
            }
        })
        .collect();
    apps.sort_by(|a, b| b.0.cmp(&a.0));
    let mut app_hits: Vec<Hit> = Vec::new();
    for (_, ranges, i) in apps.into_iter().take(6) {
        app_hits.push(app_hit(i, &index.apps[i], ranges));
    }

    // Files: tiered match on the file name, then dedupe by name
    // (case-insensitive) so the same file copied into many folders,
    // e.g. one icon per theme-pack directory, floods the results
    // only once. Best score wins; ties keep the shortest path.
    let mut files: Vec<(i32, usize, Vec<(usize, usize)>)> = index
        .files
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let (mut s, ranges) = match_score(q, &f.name)?;
            if s > 0 {
                s -= f.name.len() as i32 / 8;
            }
            s -= f.depth as i32 * DEPTH_PENALTY;
            Some((s, i, ranges))
        })
        .collect();
    files.sort_by(|a, b| {
        b.0.cmp(&a.0).then_with(|| {
            let pa = &index.files[a.1].path;
            let pb = &index.files[b.1].path;
            pa.as_os_str()
                .len()
                .cmp(&pb.as_os_str().len())
                .then_with(|| pa.as_os_str().cmp(pb.as_os_str()))
        })
    });
    let mut file_hits: Vec<Hit> = Vec::new();
    let mut seen_names = std::collections::HashSet::new();
    for (_, i, ranges) in files {
        if file_hits.len() >= 6 {
            break;
        }
        let f = &index.files[i];
        if !seen_names.insert(f.name.to_lowercase()) {
            continue;
        }
        let mut hit = Hit::new(
            f.name.clone(),
            f.path.to_string_lossy().to_string(),
            "file",
            Act::OpenFile(i),
        );
        hit.is_dir = f.is_dir;
        if f.is_dir {
            hit.icon = folder_icon_path();
        } else if is_image_path(&f.path) {
            hit.thumb = Some(f.path.clone());
        }
        hit.title_matches = ranges;
        file_hits.push(hit);
    }

    // System actions: tiered match on the title; keywords are a
    // strict substring-only fallback with no title ranges.
    let mut sys: Vec<(i32, Vec<(usize, usize)>, &SysAction)> = SYS_ACTIONS
        .iter()
        .filter_map(|a| {
            if let Some((s, ranges)) = match_score(q, a.title) {
                Some((s, ranges, a))
            } else {
                substring_score(q, a.keywords, 400).map(|(s, _)| (s, Vec::new(), a))
            }
        })
        .collect();
    sys.sort_by(|a, b| b.0.cmp(&a.0));
    let mut sys_hits: Vec<Hit> = Vec::new();
    for (_, ranges, a) in sys.into_iter().take(5) {
        sys_hits.push(sys_hit(a, ranges));
    }

    // Section order: Applications, Files, Calculator, Emoji,
    // Actions, Web — except numeric queries, where the
    // calculator result leads as the primary hit.
    let mut calc_hit = calc_hit;
    if calc_hit.is_some() && is_numeric_query(q) {
        hits.push(calc_hit.take().expect("checked is_some"));
    }
    hits.extend(app_hits);
    hits.extend(file_hits);
    if let Some(c) = calc_hit {
        hits.push(c);
    }
    // Always-on emoji suggestions for multi-character queries,
    // capped at 3 so they never crowd out apps/files.
    if q.chars().count() >= 2 {
        hits.extend(emoji_search(q, 3));
    }
    hits.extend(sys_hits);
    let mut web_hit = Hit::new(
        format!("Search the web for “{q}”"),
        String::new(),
        "web",
        Act::OpenUrl(format!(
            "https://www.google.com/search?q={}",
            url_encode(q)
        )),
    );
    web_hit.thumb = google_favicon();
    if let Some((_, ranges)) = match_score(q, &web_hit.title) {
        web_hit.title_matches = ranges;
    }
    hits.push(web_hit);
    hits
}

fn app_hit(i: usize, app: &AppEntry, title_matches: Vec<(usize, usize)>) -> Hit {
    let mut hit = Hit::new(
        app.name.clone(),
        String::new(),
        "app",
        Act::LaunchApp(i),
    );
    hit.icon = app.icon_path.clone();
    hit.title_matches = title_matches;
    hit
}

fn sys_hit(a: &SysAction, title_matches: Vec<(usize, usize)>) -> Hit {
    let mut hit = Hit::new(a.title.to_string(), a.sub.to_string(), "sys", Act::Sys(a.id));
    hit.title_matches = title_matches;
    hit
}

// ------------------------------------------------------------ execute

fn spawn_detached(prog: &str, args: &[&str]) -> bool {
    use std::os::unix::process::CommandExt;
    Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .is_ok()
}

fn run_with_stdout(prog: &str, args: &[&str]) -> String {
    Command::new(prog)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

pub fn execute(act: &Act, index: &Index) {
    match act {
        Act::LaunchApp(i) => {
            let Some(app) = index.apps.get(*i) else { return };
            let parts = split_exec(&app.exec);
            let Some((prog, args)) = parts.split_first() else { return };
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            if app.terminal {
                let mut term_args: Vec<String> = vec!["--".into(), prog.clone()];
                term_args.extend(arg_refs.iter().map(|s| s.to_string()));
                let term_refs: Vec<&str> = term_args.iter().map(String::as_str).collect();
                if !spawn_detached("gnome-terminal", &term_refs) {
                    let mut alt: Vec<String> = vec!["-e".into(), prog.clone()];
                    alt.extend(arg_refs.iter().map(|s| s.to_string()));
                    let alt_refs: Vec<&str> = alt.iter().map(String::as_str).collect();
                    spawn_detached("x-terminal-emulator", &alt_refs);
                }
            } else {
                spawn_detached(prog, &arg_refs);
            }
        }
        Act::OpenFile(i) => {
            if let Some(f) = index.files.get(*i) {
                spawn_detached("xdg-open", &[&f.path.to_string_lossy()]);
            }
        }
        Act::CopyClip(i) => {
            let snap = clip_history()
                .lock()
                .map(|g| g.snapshot())
                .unwrap_or_default();
            match snap.get(*i) {
                Some(ClipEntry::Text(t)) => {
                    let text = t.clone();
                    std::thread::spawn(move || {
                        use std::os::unix::process::CommandExt;
                        for prog in ["wl-copy", "xclip"] {
                            let args: &[&str] = if prog == "wl-copy" {
                                &[]
                            } else {
                                &["-selection", "clipboard"]
                            };
                            if let Ok(mut child) = Command::new(prog)
                                .args(args)
                                .stdin(Stdio::piped())
                                .stdout(Stdio::null())
                                .stderr(Stdio::null())
                                .process_group(0)
                                .spawn()
                            {
                                if let Some(mut stdin) = child.stdin.take() {
                                    let _ = stdin.write_all(text.as_bytes());
                                }
                                return;
                            }
                        }
                    });
                }
                Some(ClipEntry::Image { png, .. }) => {
                    let png = png.clone();
                    std::thread::spawn(move || {
                        try_wl_copy_image(&png);
                    });
                }
                None => {}
            }
        }
        Act::CopyText(text) => {
            let text = text.clone();
            std::thread::spawn(move || {
                use std::os::unix::process::CommandExt;
                for prog in ["wl-copy", "xclip"] {
                    let args: &[&str] = if prog == "wl-copy" { &[] } else { &["-selection", "clipboard"] };
                    if let Ok(mut child) = Command::new(prog)
                        .args(args)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .process_group(0)
                        .spawn()
                    {
                        if let Some(mut stdin) = child.stdin.take() {
                            let _ = stdin.write_all(text.as_bytes());
                        }
                        return;
                    }
                }
            });
        }
        Act::OpenUrl(url) => {
            spawn_detached("xdg-open", &[url]);
        }
        Act::Sys(id) => run_sys(id),
        // Handled in the view (persist + rescan + stay open);
        // reaching execute means it was never activated there.
        Act::ToggleFolder(_) | Act::NavigateFolder(_) => {}
    }
}

fn run_sys(id: &str) {
    match id {
        "sleep" => {
            spawn_detached("systemctl", &["suspend"]);
        }
        "lock" => {
            if !spawn_detached("loginctl", &["lock-session"]) {
                spawn_detached("dbus-send", &[
                    "--session", "--type=method_call",
                    "--dest=org.gnome.ScreenSaver", "/org/gnome/ScreenSaver",
                    "org.gnome.ScreenSaver.Lock",
                ]);
            }
        }
        "poweroff" => {
            spawn_detached("systemctl", &["poweroff"]);
        }
        "reboot" => {
            spawn_detached("systemctl", &["reboot"]);
        }
        "logout" => {
            spawn_detached("gnome-session-quit", &["--logout", "--no-prompt"]);
        }
        "dark" => toggle_dark(),
        "wifi" => toggle_radio("wifi"),
        "bluetooth" => toggle_radio("bluetooth"),
        "screenshot" => {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(350));
                if !spawn_detached("gnome-screenshot", &["-a"]) {
                    let dir = home_dir().join("Pictures/Screenshots");
                    let _ = std::fs::create_dir_all(&dir);
                    let name = format!("screenshot-{}.png", std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs()).unwrap_or(0));
                    let path = dir.join(name);
                    spawn_detached("grim", &[path.to_string_lossy().as_ref()]);
                }
            });
        }
        "terminal" => {
            if !spawn_detached("gnome-terminal", &[]) {
                spawn_detached("x-terminal-emulator", &[]);
            }
        }
        "settings" => {
            spawn_detached("gnome-control-center", &[]);
        }
        _ => {}
    }
}

fn toggle_dark() {
    let cur = run_with_stdout("gsettings", &["get", "org.gnome.desktop.interface", "color-scheme"]);
    let next = if cur.contains("dark") { "prefer-light" } else { "prefer-dark" };
    spawn_detached("gsettings", &["set", "org.gnome.desktop.interface", "color-scheme", next]);
}

fn toggle_radio(which: &str) {
    let cur = run_with_stdout("nmcli", &["radio", which]);
    let next = if cur.trim() == "enabled" { "off" } else { "on" };
    spawn_detached("nmcli", &["radio", which, next]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calc_cases() {
        assert_eq!(calc("2+3*4").as_deref(), Some("14"));
        assert_eq!(calc("(2+3)*4").as_deref(), Some("20"));
        assert_eq!(calc("50%").as_deref(), Some("0.5"));
        assert_eq!(calc("sqrt(16)+1").as_deref(), Some("5"));
        assert_eq!(calc("10/4").as_deref(), Some("2.5"));
        assert_eq!(calc("2^10").as_deref(), Some("1024"));
        assert_eq!(calc("hello world"), None);
        assert_eq!(calc("firefox"), None);
        assert_eq!(calc("1/0"), None);
    }

    #[test]
    fn fuzzy_cases() {
        assert!(fuzzy_score("ff", "Firefox").is_some());
        assert!(fuzzy_score("calc", "Calculator").is_some());
        assert!(fuzzy_score("xyz", "Firefox").is_none());
        assert!(fuzzy_score("dark", "Toggle dark mode").is_some());
    }

    #[test]
    fn tiered_match_ranges() {
        // Prefix substring: one contiguous range over the original case.
        let (score, ranges) = match_score("zen", "Zen Browser").unwrap();
        assert!(score > 8000);
        assert_eq!(ranges, vec![(0, 3)]);
        assert_eq!(&"Zen Browser"[ranges[0].0..ranges[0].1], "Zen");

        // Word-prefix substring inside the text.
        let (_, ranges) = match_score("brows", "Zen Browser").unwrap();
        assert_eq!(ranges, vec![(4, 9)]);
        assert_eq!(&"Zen Browser"[ranges[0].0..ranges[0].1], "Brows");

        // Mid-word substring still matches, below the prefix tiers.
        let (mid, ranges) = match_score("row", "Zen Browser").unwrap();
        assert_eq!(ranges, vec![(5, 8)]);
        let (pre, _) = match_score("zen", "Zen Browser").unwrap();
        assert!(pre > mid);

        // Constrained subsequence: 'zbr' in 'Zen Browser' has span 6
        // (density 3/6 >= 40%) and gaps of 3 and 0 chars (max 4), so
        // it matches; adjacent matched chars merge into one range.
        let (_, ranges) = match_score("zbr", "Zen Browser").unwrap();
        let hit: String = ranges.iter().map(|&(s, e)| &"Zen Browser"[s..e]).collect();
        assert_eq!(hit.to_lowercase(), "zbr");
        assert_eq!(ranges, vec![(0, 1), (4, 6)]);
    }

    #[test]
    fn sed_rejects_scattered_matches() {
        for title in ["mpv Media Player", "Software Updater", "Files", "Video Player"] {
            assert!(match_score("sed", title).is_none(), "sed must not match {title}");
            assert!(fuzzy_score("sed", title).is_none(), "sed must not match {title}");
        }
        // Sleep: no 'd' in the title, and the keywords fallback is
        // substring-only, so 'sed' (not a substring of them) misses.
        assert!(match_score("sed", "Sleep").is_none());
        let sleep = SYS_ACTIONS.iter().find(|a| a.id == "sleep").unwrap();
        assert!(substring_score("sed", sleep.keywords, 400).is_none());
        assert!(substring_score("suspend", sleep.keywords, 400).is_some());

        // End to end: no app and no system action for 'sed'.
        let idx = Index {
            apps: [
                ("mpv Media Player", "mpv"),
                ("Software Updater", "update-manager"),
                ("Files", "nautilus"),
                ("Video Player", "totem"),
            ]
            .iter()
            .map(|&(name, exec)| AppEntry {
                name: name.to_string(),
                exec: exec.to_string(),
                icon: String::new(),
                icon_path: None,
                terminal: false,
            })
            .collect(),
            files: Vec::new(),
        };
        let hits = build_hits("sed", &idx);
        assert!(!hits.iter().any(|h| h.kind == "app"), "hits: {hits:?}");
        assert!(!hits.iter().any(|h| h.kind == "sys"), "hits: {hits:?}");
    }

    #[test]
    fn strict_fallbacks() {
        // Exec basename substring hits with no title ranges.
        let idx = Index {
            apps: vec![AppEntry {
                name: "Media Player".to_string(),
                exec: "/usr/bin/mpv --fs".to_string(),
                icon: String::new(),
                icon_path: None,
                terminal: false,
            }],
            files: Vec::new(),
        };
        let hits = build_hits("mpv", &idx);
        let app = hits.iter().find(|h| h.kind == "app").unwrap();
        assert_eq!(app.title, "Media Player");
        assert!(app.title_matches.is_empty());
        // Scattered subsequence in the Exec line no longer hits.
        assert!(!build_hits("sed", &idx).iter().any(|h| h.kind == "app"));

        // Keywords substring hits the Sleep action with no title ranges.
        let hits = build_hits("suspend", &Index::default());
        let sys = hits.iter().find(|h| h.kind == "sys").expect("suspend hits Sleep");
        assert_eq!(sys.title, "Sleep");
        assert!(sys.title_matches.is_empty());
    }

    #[test]
    fn dedupe_files_by_name() {
        let mut files = Vec::new();
        for dir in ["MacTahoe-nord/a", "MacTahoe-nord/b/c", "MacTahoe-nord/d/e/f"] {
            files.push(FileEntry {
                name: "wallet-closed.svg".to_string(),
                path: PathBuf::from(format!("/home/u/Downloads/{dir}/wallet-closed.svg")),
                is_dir: false,
                depth: 0,
            });
        }
        files.push(FileEntry {
            name: "wallet-closed.svg".to_string(),
            path: PathBuf::from("/home/u/wallet-closed.svg"),
            is_dir: false,
            depth: 0,
        });
        files.push(FileEntry {
            name: "wallet-notes.txt".to_string(),
            path: PathBuf::from("/home/u/Documents/wallet-notes.txt"),
            is_dir: false,
            depth: 0,
        });
        let idx = Index { apps: Vec::new(), files };
        let hits = build_hits("wallet", &idx);
        let file_hits: Vec<_> = hits.iter().filter(|h| h.kind == "file").collect();
        // Same name collapses to one hit on the shortest path; the
        // differently named file stays.
        assert_eq!(file_hits.len(), 2);
        let wallet = file_hits.iter().find(|h| h.title == "wallet-closed.svg").unwrap();
        assert_eq!(wallet.sub, "/home/u/wallet-closed.svg");
        assert_eq!(wallet.title_matches, vec![(0, 6)]);
    }

    #[test]
    fn exec_clean_cases() {
        assert_eq!(clean_exec("firefox %u"), "firefox");
        assert_eq!(clean_exec("env FOO=1 code --new-window %F"), "env FOO=1 code --new-window");
        assert_eq!(split_exec("a \"b c\" d"), vec!["a", "b c", "d"]);
    }

    #[test]
    fn icon_resolution_cases() {
        // Machine-independent: only assert resolution when the icon
        // actually exists somewhere under the standard icon roots
        // (CI runners may not ship firefox/chrome icons).
        fn icon_exists_on_disk(name: &str) -> bool {
            fn walk(dir: &Path, depth: u32, name: &str) -> bool {
                if depth > 4 {
                    return false;
                }
                let Ok(rd) = std::fs::read_dir(dir) else { return false };
                for e in rd.flatten() {
                    let p = e.path();
                    let fname = e.file_name().to_string_lossy().to_string();
                    if fname.starts_with(&format!("{name}.")) {
                        return true;
                    }
                    if p.is_dir() && walk(&p, depth + 1, name) {
                        return true;
                    }
                }
                false
            }
            ["/usr/share/icons", "/usr/local/share/icons"]
                .iter()
                .any(|r| walk(Path::new(r), 0, name))
                || walk(&home_dir().join(".local/share/icons"), 0, name)
        }
        for n in ["firefox", "google-chrome"] {
            if icon_exists_on_disk(n) {
                assert!(resolve_icon(n).is_some(), "{n} exists on disk but resolver missed it");
            }
        }
        assert!(resolve_icon("definitely-not-an-icon-xyz").is_none());
        let abs = resolve_icon("/home/akhil/android-studio/bin/studio.svg");
        assert!(abs.is_some() || !Path::new("/home/akhil/android-studio/bin/studio.svg").exists());
    }

    #[test]
    fn icon_decode_cases() {
        // PNG theme icon when the machine ships one; skip elsewhere.
        if let Some(png) = resolve_icon("firefox") {
            assert!(
                crate::view::decode_icon(&png).is_some(),
                "png icon decodes: {}",
                png.display()
            );
        }
        // Absolute SVG icon path (Android Studio ships one here).
        let svg = PathBuf::from("/home/akhil/android-studio/bin/studio.svg");
        if svg.exists() {
            assert!(crate::view::decode_icon(&svg).is_some(), "svg icon decodes");
        }
    }

    #[test]
    fn desired_height_cases() {
        use crate::view::{desired_height, HEADER_H, PILL_ROW_H, ROW_H, SECTION_H};
        // Empty query: search row plus pill bar.
        assert_eq!(desired_height(true, 0, 0), HEADER_H + PILL_ROW_H + 40.0);
        // Each result row adds exactly one row height (+gap).
        let one = desired_height(false, 1, 0);
        let two = desired_height(false, 2, 0);
        assert!((two - one - (ROW_H + 2.0)).abs() < 0.01);
        assert!(desired_height(false, 8, 0) > desired_height(false, 3, 0));
        // Each section header adds its height plus one gap.
        let with_section = desired_height(false, 2, 1);
        assert!((with_section - two - (SECTION_H + 2.0)).abs() < 0.01);
    }

    #[test]
    fn hits_include_calc_and_web() {
        let idx = Index::default();
        let hits = build_hits("2+2", &idx);
        assert_eq!(hits[0].kind, "calc");
        let hits = build_hits("dark mode", &idx);
        assert!(hits.iter().any(|h| matches!(h.act, Act::Sys("dark"))));
        let hits = build_hits("g rust gpui", &idx);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, "web");
    }

    #[test]
    fn emoji_search_by_name_and_keyword() {
        let by_name = emoji_search("grinning face", 3);
        assert!(!by_name.is_empty());
        assert_eq!(by_name[0].kind, "emoji");
        assert!(by_name[0].title.contains("grinning"));
        // Keyword-only hit: CLDR keyword "lol" is not in the name.
        let by_kw = emoji_search("lol", 5);
        assert!(
            by_kw.iter().any(|h| h.title.contains("tears of joy")),
            "lol should find face with tears of joy"
        );
        // Prefix mode returns only emoji hits.
        let hits = build_hits("emoji grin", &Index::default());
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|h| h.kind == "emoji"));
        // Skin-tone variants must not lead on ties.
        let hand = emoji_search("hand", 3);
        if let Some(first) = hand.first() {
            if let Act::CopyText(g) = &first.act {
                assert!(
                    !g.chars().any(|c| ('\u{1f3fb}'..='\u{1f3ff}').contains(&c)),
                    "toneless form should rank first, got {g}"
                );
            }
        }
    }

    #[test]
    fn clip_history_dedupes_caps_and_validates() {
        let mut h = ClipHistory::default();
        assert!(h.push_text("keybeam-clip-alpha"));
        assert!(h.push_text("second item"));
        // Duplicate moves to front, no growth.
        assert!(h.push_text("keybeam-clip-alpha"));
        assert_eq!(h.entries.len(), 2);
        assert!(matches!(&h.entries[0], ClipEntry::Text(t) if t == "keybeam-clip-alpha"));
        // Cap at 5.
        for i in 0..6 {
            assert!(h.push_text(&format!("filler {i}")));
        }
        assert_eq!(h.entries.len(), CLIP_CAP);
        // Corrupt image bytes are rejected, never stored.
        assert!(!h.push_image(b"definitely not an image"));
        assert!(h.entries.iter().all(|e| matches!(e, ClipEntry::Text(_))));
        // Empty/whitespace text is skipped.
        assert!(!h.push_text("   "));
        // A valid PNG stores with dimensions.
        let img = image::RgbaImage::from_pixel(8, 4, image::Rgba([10, 20, 30, 255]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("png encodes");
        assert!(h.push_image(&buf));
        assert!(matches!(&h.entries[0], ClipEntry::Image { w: 8, h: 4, .. }));
    }

    #[test]
    fn clip_prefix_lists_history() {
        clip_history().lock().unwrap().push_text("keybeam-clip-prefix-probe");
        let hits = build_hits("clip ", &Index::default());
        assert!(hits.iter().all(|h| h.kind == "clip"));
        assert!(hits
            .iter()
            .any(|h| h.title.contains("keybeam-clip-prefix-probe")));
        let filtered = build_hits("clip prefix-probe", &Index::default());
        assert!(filtered
            .iter()
            .any(|h| h.title.contains("keybeam-clip-prefix-probe")));
        assert!(is_link_text("https://example.com/x"));
        assert!(!is_link_text("two words"));
    }

    #[test]
    fn emoji_prefix_supplies_a_full_grid_page() {
        let hits = build_hits("emoji face", &Index::default());
        assert!(hits.len() > 8, "grid page needs more than a list page");
        assert!(hits.iter().all(|h| h.kind == "emoji"));
        // Bare prefix browses the full collection (the grid
        // windows it), not a small popular page.
        let bare = build_hits("emoji ", &Index::default());
        assert!(bare.len() > 3000, "full collection, got {}", bare.len());
        assert!(bare.iter().all(|h| h.kind == "emoji"));
    }

    #[test]
    fn folder_picker_tree_scope_and_exclusions() {
        let base = std::env::temp_dir().join(format!(
            "keybeam-folder-picker-test-{}",
            std::process::id()
        ));
        let home = base.join("home");
        let cfg = base.join("cfg").join("folders.txt");
        let _ = std::fs::remove_dir_all(&base);
        for d in ["Documents", "Downloads/MacTahoe-nord", ".hidden"] {
            std::fs::create_dir_all(home.join(d)).expect("mkdir");
        }
        std::fs::write(home.join("plain.txt"), b"x").expect("file");
        std::fs::write(home.join("Downloads/MacTahoe-nord/theme.txt"), b"x")
            .expect("theme file");
        std::fs::write(home.join("Downloads/keep.txt"), b"x").expect("keep file");

        // No config: implicit home root. Home level shows the
        // parent row, the home self row, and both top folders,
        // all checked; hidden dir and plain file excluded.
        let hits = folder_picker_hits_at("", &home, &cfg, &home);
        assert_eq!(hits[0].title, "..");
        assert_eq!(hits.len(), 4);
        assert_eq!(hits[1].title, "home");
        assert!(hits[1].checked);
        assert!(hits.iter().filter(|h| h.kind == "folderpick").all(|h| h.checked));

        // Uncheck Downloads under the implicit home root:
        // becomes an exclusion, home stays the root.
        let (roots, excludes) =
            toggle_search_folder_at(&home, &cfg, &home.join("Downloads"));
        assert_eq!(roots, vec![home.to_path_buf()]);
        assert_eq!(excludes, vec![home.join("Downloads")]);
        let text = std::fs::read_to_string(&cfg).expect("cfg written");
        assert!(text.contains(&format!("-{}", home.join("Downloads").display())));
        let hits = folder_picker_hits_at("", &home, &cfg, &home);
        assert!(!hits.iter().find(|h| h.title == "Downloads").expect("dl").checked);
        assert!(hits.iter().find(|h| h.title == "Documents").expect("doc").checked);

        // Walk prunes the excluded subtree only.
        let (_, excludes2) = search_scope_at(&home, &cfg);
        let mut files = Vec::new();
        walk_home(&home, 0, &mut files, &excludes2);
        let names: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
        assert!(!names.contains(&"theme.txt".to_string()));
        assert!(!names.iter().any(|n| n == "MacTahoe-nord"));

        // Re-check Downloads removes the exclusion.
        let (_, excludes) = toggle_search_folder_at(&home, &cfg, &home.join("Downloads"));
        assert!(excludes.is_empty());

        // Inside Downloads: MacTahoe-nord checked via home root;
        // unchecking it excludes just that subtree.
        let dl = home.join("Downloads");
        let hits = folder_picker_hits_at("", &home, &cfg, &dl);
        let mt = hits.iter().find(|h| h.title == "MacTahoe-nord").expect("mt");
        assert!(mt.checked);
        let (roots, excludes) =
            toggle_search_folder_at(&home, &cfg, &dl.join("MacTahoe-nord"));
        assert_eq!(roots, vec![home.to_path_buf()]);
        assert_eq!(excludes, vec![dl.join("MacTahoe-nord")]);
        let hits = folder_picker_hits_at("", &home, &cfg, &dl);
        assert!(!hits.iter().find(|h| h.title == "MacTahoe-nord").expect("mt3").checked);
        // Downloads itself stays checked (only the subtree is out).
        let hits = folder_picker_hits_at("", &home, &cfg, &home);
        assert!(hits.iter().find(|h| h.title == "Downloads").expect("dl2").checked);

        // Query filters by name and drops the parent row.
        let hits = folder_picker_hits_at("docu", &home, &cfg, &home);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Documents");

        // Partial state: explicit deep root marks ancestors.
        write_search_scope_at(&cfg, &[dl.join("MacTahoe-nord")], &[]);
        let hits = folder_picker_hits_at("", &home, &cfg, &home);
        let dl_hit = hits.iter().find(|h| h.title == "Downloads").expect("dl3");
        assert!(!dl_hit.checked && dl_hit.partial);
        assert!(!hits.iter().find(|h| h.title == "Documents").expect("doc2").checked);

        // Scope parsing: exclusions round-trip with ~/ expansion.
        let (r, e) = parse_search_scope("~/Documents\n-~/Downloads\n# note\n", &home);
        assert_eq!(r, vec![home.join("Documents")]);
        assert_eq!(e, vec![home.join("Downloads")]);

        // Unticking home itself persists: empty roots become
        // a "/" exclusion instead of resurrecting implicit home.
        write_search_scope_at(&cfg, &[], &[]);
        let (roots, excludes) = toggle_search_folder_at(&home, &cfg, &home);
        assert!(roots.is_empty());
        assert_eq!(excludes, vec![PathBuf::from("/")]);
        let hits = folder_picker_hits_at("", &home, &cfg, &home);
        assert!(!hits[1].checked, "home self row unticked");
        assert!(hits.iter().filter(|h| h.kind == "folderpick").all(|h| !h.checked));
        // Checking Documents clears the "/" exclusion; the
        // implicit home root covers it again.
        let (roots, excludes) =
            toggle_search_folder_at(&home, &cfg, &home.join("Documents"));
        assert_eq!(roots, vec![home.to_path_buf()]);
        assert!(excludes.is_empty());
        let hits = folder_picker_hits_at("", &home, &cfg, &home);
        assert!(hits.iter().find(|h| h.title == "Documents").expect("doc3").checked);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parse_search_roots_expands_tilde_skips_comments() {
        let home = PathBuf::from("/home/tester");
        let roots = parse_search_roots(
            "# mine\n~/Documents\n\n/home/tester/Projects\nrelative-one\n",
            &home,
        );
        assert_eq!(
            roots,
            vec![
                PathBuf::from("/home/tester/Documents"),
                PathBuf::from("/home/tester/Projects"),
                PathBuf::from("/home/tester/relative-one"),
            ]
        );
        assert!(parse_search_roots("# only comments\n\n", &home).is_empty());
    }

    #[test]
    fn shallow_file_beats_deep_same_name() {
        let mut idx = Index::default();
        idx.files.push(FileEntry {
            name: "report.txt".into(),
            path: PathBuf::from("/tmp/deep/a/b/c/report.txt"),
            is_dir: false,
            depth: 3,
        });
        idx.files.push(FileEntry {
            name: "report.txt".into(),
            path: PathBuf::from("/tmp/report.txt"),
            is_dir: false,
            depth: 0,
        });
        let hits = build_hits("report", &idx);
        let files: Vec<_> = hits.iter().filter(|h| h.kind == "file").collect();
        assert_eq!(files.len(), 1, "deduped by name");
        assert_eq!(files[0].sub, "/tmp/report.txt", "shallowest wins");
    }

    #[test]
    fn numeric_query_leads_with_calculator() {
        let mut idx = Index::default();
        idx.files.push(FileEntry {
            name: "Screenshot 4-5 backup.png".into(),
            path: PathBuf::from("/tmp/Screenshot 4-5 backup.png"),
            is_dir: false,
            depth: 0,
        });
        let hits = build_hits("4-5", &idx);
        assert_eq!(hits.first().map(|h| h.kind), Some("calc"));
        assert_eq!(hits[0].title, "-1");
        assert!(hits[0].sub.is_empty());
        assert!(hits.iter().any(|h| h.kind == "file"), "file still listed after calc");
        assert!(is_numeric_query("4-5"));
        assert!(is_numeric_query("(2+3) * 4"));
        assert!(!is_numeric_query("hello"));
        assert!(!is_numeric_query(""));
        assert!(!is_numeric_query("---"));
    }

    #[test]
    fn file_hits_open_never_copy() {
        // Guard for the paste-or-copy work: file/folder hits
        // must stay OpenFile so Enter opens them and the
        // direct-paste path can never type a path anywhere.
        let mut idx = Index::default();
        idx.files.push(FileEntry {
            name: "notes.txt".into(),
            path: PathBuf::from("/tmp/notes.txt"),
            is_dir: false,
            depth: 0,
        });
        idx.files.push(FileEntry {
            name: "projects".into(),
            path: PathBuf::from("/tmp/projects"),
            is_dir: true,
            depth: 0,
        });
        for q in ["notes", "projects"] {
            let hits = build_hits(q, &idx);
            let files: Vec<_> = hits.iter().filter(|h| h.kind == "file").collect();
            assert!(!files.is_empty(), "expected a file hit for {q}");
            assert!(
                files.iter().all(|h| matches!(h.act, Act::OpenFile(_))),
                "file hits for {q} must open, never copy: {files:?}",
            );
        }
        // And the paste-eligible kinds stay copy-based.
        let emoji = build_hits("emoji grin", &Index::default());
        assert!(emoji.iter().all(|h| matches!(h.act, Act::CopyText(_))));
    }

    #[test]
    fn self_write_peek_and_clear() {
        note_self_write("self-write-probe");
        assert!(is_self_write("self-write-probe"));
        assert!(is_self_write("self-write-probe"), "peek must not consume");
        assert!(!is_self_write("someone else"));
        clear_self_write();
        assert!(!is_self_write("self-write-probe"));
    }

    #[test]
    fn clip_preview_flattens_and_truncates_with_ellipsis() {
        assert_eq!(clip_preview("  hello\n  world\t again "), "hello world again");
        let long = "word ".repeat(30);
        let cut = clip_preview(&long);
        assert!(cut.ends_with('\u{2026}'), "long text ends with ellipsis: {cut}");
        assert_eq!(cut.chars().count(), 65);
        assert_eq!(clip_preview("short"), "short");
    }

    #[test]
    fn domain_of_extracts_host() {
        assert_eq!(domain_of("https://Stepwise.Studio/a/b?q=1").as_deref(), Some("stepwise.studio"));
        assert_eq!(domain_of("http://user@example.com:8080/x").as_deref(), Some("example.com"));
        assert_eq!(domain_of("not a url"), None);
    }

    #[test]
    fn most_used_emoji_lead_the_bare_collection() {
        let entries = emoji_entries();
        let mut usage = std::collections::HashMap::new();
        usage.insert(entries[40].emoji.to_string(), 3);
        usage.insert(entries[9].emoji.to_string(), 7);
        let ordered = order_by_usage(entries, &usage);
        assert_eq!(ordered[0].emoji, entries[9].emoji);
        assert_eq!(ordered[1].emoji, entries[40].emoji);
        assert_eq!(ordered[2].emoji, entries[0].emoji, "unused keep dataset order");
    }

    #[test]
    fn toggle_action_cases() {
        use crate::{toggle_action, ToggleAction};
        assert_eq!(toggle_action(Some(true)), ToggleAction::Close);
        assert_eq!(toggle_action(Some(false)), ToggleAction::Focus);
        assert_eq!(toggle_action(None), ToggleAction::Create);
    }

}
