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
    walk_home(&home, 0, &mut files);
    Index { apps, files }
}

fn walk_home(dir: &Path, depth: u32, out: &mut Vec<FileEntry>) {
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
            out.push(FileEntry { name, path: path.clone(), is_dir: true });
            walk_home(&path, depth + 1, out);
        } else if ft.is_file() {
            if name.starts_with('.') {
                continue;
            }
            out.push(FileEntry { name, path, is_dir: false });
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

/// Subsequence match with bonuses for word starts and runs.
/// Returns `None` when the query is not a subsequence.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query.to_lowercase().chars().collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let mut score: i32 = 0;
    let mut qi = 0usize;
    let mut prev_hit: Option<usize> = None;
    for (i, c) in t.iter().enumerate() {
        if qi < q.len() && *c == q[qi] {
            score += 1;
            if i == 0 || !t[i - 1].is_alphanumeric() {
                score += 6;
            }
            if let Some(p) = prev_hit {
                if i == p + 1 {
                    score += 8;
                } else {
                    score -= (i - p - 1) as i32;
                }
            }
            prev_hit = Some(i);
            qi += 1;
        }
    }
    if qi == q.len() {
        if text.to_lowercase().contains(&query.to_lowercase()) {
            score += 15;
        }
        Some(score)
    } else {
        None
    }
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
    OpenUrl(String),
    Sys(&'static str),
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
    pub is_dir: bool,
}

impl Hit {
    fn new(title: String, sub: String, kind: &'static str, act: Act) -> Self {
        Self { title, sub, kind, act, icon: None, is_dir: false }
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

pub fn build_hits(query: &str, index: &Index) -> Vec<Hit> {
    let q = query.trim();
    let mut hits: Vec<Hit> = Vec::new();

    // Web prefixes: g …, yt …, gh …
    for (prefix, label, base) in [
        ("g ", "Google", "https://www.google.com/search?q="),
        ("yt ", "YouTube", "https://www.youtube.com/results?search_query="),
        ("gh ", "GitHub", "https://github.com/search?q="),
    ] {
        if let Some(rest) = q.strip_prefix(prefix) {
            if !rest.is_empty() {
                hits.push(Hit::new(
                    format!("Search {label} for “{rest}”"),
                    base.to_string(),
                    "web",
                    Act::OpenUrl(format!("{base}{}", url_encode(rest))),
                ));
            }
            return hits;
        }
    }

    // No auto-suggestions on an empty query: the view shows a hint
    // line instead, and results appear only once the user types.
    if q.is_empty() {
        return hits;
    }

    let calc_hit = calc(q).map(|r| {
        Hit::new(
            r.clone(),
            "Calculator — Enter copies the result".into(),
            "calc",
            Act::CopyText(r),
        )
    });

    let mut apps: Vec<(i32, usize)> = index
        .apps
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let s = fuzzy_score(q, &a.name)
                .or_else(|| fuzzy_score(q, &a.exec))?;
            Some((s, i))
        })
        .collect();
    apps.sort_by(|a, b| b.0.cmp(&a.0));
    let mut app_hits: Vec<Hit> = Vec::new();
    for (_, i) in apps.into_iter().take(6) {
        app_hits.push(app_hit(i, &index.apps[i], index));
    }

    let mut files: Vec<(i32, usize)> = index
        .files
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let mut s = fuzzy_score(q, &f.name)?;
            if s > 0 {
                s -= f.name.len() as i32 / 8;
            }
            Some((s, i))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let mut file_hits: Vec<Hit> = Vec::new();
    for (_, i) in files.into_iter().take(6) {
        let f = &index.files[i];
        let mut hit = Hit::new(
            f.name.clone(),
            f.path.to_string_lossy().to_string(),
            "file",
            Act::OpenFile(i),
        );
        hit.is_dir = f.is_dir;
        file_hits.push(hit);
    }

    let mut sys: Vec<(i32, &SysAction)> = SYS_ACTIONS
        .iter()
        .filter_map(|a| {
            let s = fuzzy_score(q, a.title)
                .or_else(|| fuzzy_score(q, a.keywords))?;
            Some((s, a))
        })
        .collect();
    sys.sort_by(|a, b| b.0.cmp(&a.0));
    let mut sys_hits: Vec<Hit> = Vec::new();
    for (_, a) in sys.into_iter().take(5) {
        sys_hits.push(sys_hit(a));
    }

    // Section order: Applications, Files, Calculator, Actions, Web.
    hits.extend(app_hits);
    hits.extend(file_hits);
    if let Some(c) = calc_hit {
        hits.push(c);
    }
    hits.extend(sys_hits);
    hits.push(Hit::new(
        format!("Search the web for “{q}”"),
        "Google — opens in your default browser".into(),
        "web",
        Act::OpenUrl(format!(
            "https://www.google.com/search?q={}",
            url_encode(q)
        )),
    ));
    hits
}

fn app_hit(i: usize, app: &AppEntry, _index: &Index) -> Hit {
    let mut hit = Hit::new(
        app.name.clone(),
        if app.terminal {
            "Application — opens in a terminal".into()
        } else {
            "Application".into()
        },
        "app",
        Act::LaunchApp(i),
    );
    hit.icon = app.icon_path.clone();
    hit
}

fn sys_hit(a: &SysAction) -> Hit {
    Hit::new(a.title.to_string(), a.sub.to_string(), "sys", Act::Sys(a.id))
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
        use crate::view::{desired_height, HEADER_H, ROW_H, SECTION_H};
        // Empty query: search row only.
        assert_eq!(desired_height(true, 0, 0), HEADER_H + 40.0);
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
}
