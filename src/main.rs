#![recursion_limit = "256"]

//! keybeam — a Keybeam/Raycast-style launcher for Ubuntu.
//! Rust + GPUI (gpui-kit 0.13).
//!
//! One long-lived daemon process owns the window. `keybeam toggle`
//! (bound to Alt+Space through GNOME custom keybindings) asks the
//! daemon over a Unix socket to show or hide the centred transparent
//! launcher window. The app index is scanned once on a worker thread.

mod assets;
mod providers;
mod view;

use gpui_kit::*;
use providers::{scan_index, Index};
use std::io::{Read as _, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use view::{CloseLauncher, LauncherView, SelectDown, SelectLeft, SelectRight, SelectUp};

#[derive(Debug)]
enum DaemonMsg {
    Toggle,
    Quit,
}

fn socket_path() -> PathBuf {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(dir).join("keybeam.sock")
}

fn send_cmd(cmd: &str) -> bool {
    let Ok(mut s) = UnixStream::connect(socket_path()) else { return false };
    if s.write_all(format!("{cmd}\n").as_bytes()).is_err() {
        return false;
    }
    if cmd == "ping" {
        let mut buf = [0u8; 16];
        return s.read(&mut buf).map(|n| n > 0).unwrap_or(false);
    }
    true
}

fn serve_socket(tx: mpsc::Sender<DaemonMsg>) {
    let path = socket_path();
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("keybeam: cannot bind {}: {e}", path.display());
            return;
        }
    };
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut buf = String::new();
                let mut chunk = [0u8; 64];
                loop {
                    match s.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            buf.push_str(&String::from_utf8_lossy(&chunk[..n]));
                            if buf.contains('\n') {
                                break;
                            }
                        }
                    }
                }
                match buf.trim() {
                    "toggle" => {
                        let _ = tx.send(DaemonMsg::Toggle);
                    }
                    "quit" => {
                        let _ = tx.send(DaemonMsg::Quit);
                    }
                    "ping" => {
                        let _ = s.write_all(b"pong\n");
                    }
                    _ => {}
                }
            });
        }
    });
}

fn spawn_daemon(show: bool) -> bool {
    use std::os::unix::process::CommandExt;
    let Ok(exe) = std::env::current_exe() else { return false };
    let mut cmd = Command::new(exe);
    cmd.arg("daemon");
    if show {
        cmd.arg("--show");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    cmd.spawn().is_ok()
}

/// `keybeam toggle`: show if hidden, hide if showing. Starts the
/// daemon (with the window open) when it is not running yet.
fn toggle_client() {
    if send_cmd("toggle") {
        return;
    }
    if spawn_daemon(true) {
        // The daemon opens its window on start; give it a moment,
        // then a toggle would close it again, so do not send one.
        return;
    }
    eprintln!("keybeam: failed to start daemon");
}

/// What a toggle press should do with the window slot:
/// an active window closes, a present-but-inactive window is
/// focused (one press, not two), and anything else — no window,
/// or a stale handle whose `is_active` could not be read —
/// opens a fresh window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToggleAction {
    Close,
    Focus,
    Create,
}

pub(crate) fn toggle_action(window_active: Option<bool>) -> ToggleAction {
    match window_active {
        Some(true) => ToggleAction::Close,
        Some(false) => ToggleAction::Focus,
        None => ToggleAction::Create,
    }
}

async fn toggle_window(
    cx: &mut AsyncApp,
    slot: &Arc<Mutex<Option<AnyWindowHandle>>>,
    shared_index: &Arc<Mutex<Arc<Index>>>,
) {
    let existing = slot.lock().ok().and_then(|g| *g);
    if let Some(handle) = existing {
        let action = cx.update(|cx| {
            // gpui-kit wraps the root view in its own Root type, so
            // `handle.downcast::<LauncherView>()` always fails (the
            // handle's state type is that Root). Read activation
            // through the any-handle instead. For the focus path,
            // downcast to Root first and then to LauncherView.
            let active = handle
                .update(cx, |_, window, _| window.is_window_active())
                .ok();
            match toggle_action(active) {
                ToggleAction::Close => {
                    // Fade out through the view when possible; fall
                    // back to removing the window directly.
                    let faded = handle
                        .downcast::<gpui_kit::base::Root>()
                        .and_then(|root_handle| {
                            root_handle
                                .update(cx, |root, window, cx| {
                                    if let Ok(entity) =
                                        root.view().clone().downcast::<LauncherView>()
                                    {
                                        let _ = entity
                                            .update(cx, |view, cx| view.close(window, cx));
                                        true
                                    } else {
                                        false
                                    }
                                })
                                .ok()
                        })
                        .unwrap_or(false);
                    if !faded {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    }
                    ToggleAction::Close
                }
                ToggleAction::Focus => {
                    // The window's state type is gpui-kit's Root, not
                    // LauncherView, so downcast via Root and then to
                    // the inner LauncherView entity.
                    match handle.downcast::<gpui_kit::base::Root>() {
                        Some(root_handle) => {
                            match root_handle.update(cx, |root, window, cx| {
                                if let Ok(entity) =
                                    root.view().clone().downcast::<LauncherView>()
                                {
                                    let _ = entity.update(cx, |view, cx| {
                                        view.reset_for_reopen(window, cx)
                                    });
                                }
                                window.activate_window();
                            }) {
                                Ok(()) => ToggleAction::Focus,
                                Err(_) => ToggleAction::Create,
                            }
                        }
                        None => ToggleAction::Create,
                    }
                }
                ToggleAction::Create => ToggleAction::Create,
            }
        });
        match action {
            ToggleAction::Close => {
                if let Ok(mut g) = slot.lock() {
                    *g = None;
                }
                return;
            }
            ToggleAction::Focus => return,
            ToggleAction::Create => {
                // Stale handle from a window closed by the window
                // manager: clear both slots and open a fresh one below.
                if let Ok(mut g) = slot.lock() {
                    *g = None;
                }
            }
        }
    }

    let shared = shared_index.clone();
    let slot2 = slot.clone();
    let task = cx.update(|cx| {
        let mut options = WindowOptions::default();
        options.titlebar = None;
        options.window_background = WindowBackgroundAppearance::Transparent;
        options.window_decorations = Some(WindowDecorations::Client);
        options.is_resizable = false;
        options.is_minimizable = false;
        options.focus = true;
        options.show = true;
        options.app_id = Some("keybeam".into());
        // Open at the spawn height that centres the panel top
        // at 35% of the display height. Requested origins are
        // ignored on Wayland, so the top is derived from the
        // centred spawn height (see panel_cap_px): the height
        // cap still guarantees the tallest result set cannot
        // reach the bottom edge. Resizing during window
        // construction fights the first Wayland configure, so
        // the spawn size goes in the initial bounds and the
        // poll loop resizes to compact on its first tick.
        let win_w = view::WINDOW_W + 2.0 * view::WINDOW_INSET;
        let disp_h = cx
            .primary_display()
            .map(|d| d.bounds().size.height / gpui_kit::px(1.0))
            .unwrap_or(1080.0);
        let tall_h = view::spawn_window_height(disp_h);
        let anchored = Bounds::centered(None, size(px(win_w), px(tall_h)), cx);
        let bounds = Bounds {
            origin: anchored.origin,
            size: size(px(win_w), px(tall_h)),
        };
        options.window_bounds = Some(WindowBounds::Windowed(bounds));
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| LauncherView::new(window, cx, shared, slot2))
        })
    });
    if let Ok((handle, _view)) = task.await {
        if let Ok(mut g) = slot.lock() {
            *g = Some(handle);
        }
    }
}

fn run_daemon(show_on_start: bool) {
    if send_cmd("ping") {
        eprintln!("keybeam: daemon already running");
        return;
    }
    let (tx, rx) = mpsc::channel::<DaemonMsg>();
    serve_socket(tx.clone());
    if show_on_start {
        let _ = tx.send(DaemonMsg::Toggle);
    }

    let shared_index: Arc<Mutex<Arc<Index>>> =
        Arc::new(Mutex::new(Arc::new(Index::default())));
    {
        let shared = shared_index.clone();
        let (itx, irx) = mpsc::channel::<Index>();
        scan_index(itx);
        std::thread::spawn(move || {
            if let Ok(idx) = irx.recv() {
                if let Ok(mut g) = shared.lock() {
                    *g = Arc::new(idx);
                }
            }
        });
    }

    let slot: Arc<Mutex<Option<AnyWindowHandle>>> = Arc::new(Mutex::new(None));
    let rx = Arc::new(Mutex::new(rx));

    gpui_kit::application()
        .with_quit_mode(QuitMode::Explicit)
        .with_assets(assets::AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            // Bundled colour emoji font: same library on every
            // machine instead of whichever system font happens
            // to claim each codepoint first.
            let _ = cx.text_system().add_fonts(vec![
                std::borrow::Cow::Borrowed(
                    include_bytes!("../assets/fonts/NotoColorEmoji.ttf") as &[u8],
                ),
            ]);
            gpui_kit::component::Theme::change(
                gpui_kit::component::ThemeMode::Dark,
                None,
                cx,
            );
            gpui_kit::component::Theme::update(cx, |theme| {
                theme.font_family = "SF Pro".into();
                theme.mono_font_family = "SF Mono".into();
                theme.window_radius = px(16.0);
            });
            cx.bind_keys([
                KeyBinding::new("escape", CloseLauncher, Some("Keybeam")),
                KeyBinding::new("up", SelectUp, Some("Keybeam")),
                KeyBinding::new("down", SelectDown, Some("Keybeam")),
                KeyBinding::new("left", SelectLeft, Some("Keybeam")),
                KeyBinding::new("right", SelectRight, Some("Keybeam")),
                // The Input element owns a deeper "Input" key context
                // and swallows up/down for caret movement without
                // propagating, so the Keybeam-context bindings never
                // fire while typing. Rebind in the Input context too:
                // depth-first dispatch then resolves these first.
                KeyBinding::new("up", SelectUp, Some("Input")),
                KeyBinding::new("down", SelectDown, Some("Input")),
                KeyBinding::new("left", SelectLeft, Some("Input")),
                KeyBinding::new("right", SelectRight, Some("Input")),
            ]);
            let slot2 = slot.clone();
            let shared2 = shared_index.clone();
            cx.spawn(async move |cx: &mut AsyncApp| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let msgs: Vec<DaemonMsg> = {
                    let Ok(g) = rx.lock() else { continue };
                    let mut v = Vec::new();
                    while let Ok(m) = g.try_recv() {
                        v.push(m);
                    }
                    v
                };
                for m in msgs {
                    match m {
                        DaemonMsg::Toggle => {
                            toggle_window(cx, &slot2, &shared2).await;
                        }
                        DaemonMsg::Quit => {
                            cx.update(|cx| cx.quit());
                            return;
                        }
                    }
                }
            })
            .detach();
        });
}

// ------------------------------------------------------------ hotkey bind

const BIND_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/keybeam/";

fn gsettings(args: &[&str]) -> String {
    Command::new("gsettings")
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

fn bind_hotkey() {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "keybeam".into());
    let current = gsettings(&[
        "get",
        "org.gnome.settings-daemon.plugins.media-keys",
        "custom-keybindings",
    ]);
    let mut paths: Vec<&str> = current
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|s| s.trim().trim_matches('\''))
        .filter(|s| !s.is_empty())
        .collect();
    if !paths.contains(&BIND_PATH) {
        paths.push(BIND_PATH);
    }
    let list = format!(
        "[{}]",
        paths
            .iter()
            .map(|p| format!("'{p}'"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    gsettings(&[
        "set",
        "org.gnome.settings-daemon.plugins.media-keys",
        "custom-keybindings",
        &list,
    ]);
    let base = format!("org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{BIND_PATH}");
    gsettings(&["set", &base, "name", "Keybeam"]);
    gsettings(&["set", &base, "command", &format!("{exe} toggle")]);
    gsettings(&["set", &base, "binding", "<Alt>space"]);
    println!("Bound Alt+Space to: {exe} toggle");
    println!("Undo with: keybeam unbind");
}

fn unbind_hotkey() {
    let current = gsettings(&[
        "get",
        "org.gnome.settings-daemon.plugins.media-keys",
        "custom-keybindings",
    ]);
    let paths: Vec<&str> = current
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|s| s.trim().trim_matches('\''))
        .filter(|s| !s.is_empty() && *s != BIND_PATH)
        .collect();
    let list = format!(
        "[{}]",
        paths
            .iter()
            .map(|p| format!("'{p}'"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    gsettings(&[
        "set",
        "org.gnome.settings-daemon.plugins.media-keys",
        "custom-keybindings",
        &list,
    ]);
    println!("Removed the Alt+Space binding.");
}

fn print_help() {
    println!(
        "keybeam — Keybeam-style launcher for Ubuntu\n\n\
         Usage:\n  \
         keybeam toggle   Show or hide the launcher (bind to Alt+Space)\n  \
         keybeam daemon   Run the background daemon (--show opens it)\n  \
         keybeam quit     Stop the daemon\n  \
         keybeam bind     Bind Alt+Space in GNOME settings\n  \
         keybeam unbind   Remove the Alt+Space binding"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        None | Some("toggle") => toggle_client(),
        Some("daemon") => run_daemon(args.iter().any(|a| a == "--show")),
        Some("quit") => {
            if !send_cmd("quit") {
                eprintln!("keybeam: daemon is not running");
            }
        }
        Some("bind") => bind_hotkey(),
        Some("unbind") => unbind_hotkey(),
        Some("--help" | "-h" | "help") => print_help(),
        Some(other) => {
            eprintln!("keybeam: unknown command '{other}'\n");
            print_help();
            std::process::exit(2);
        }
    }
}
