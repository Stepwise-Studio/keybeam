//! App asset source: HugeIcons glyphs vendored under
//! `assets/icons/huge/` (MIT, see that directory's LICENSE.md),
//! falling back to gpui-kit's bundled AllAssets for everything
//! else (component-internal icons).
//!
//! The huge paths short-circuit delegation because
//! `AllAssets::load` errors on missing paths instead of
//! returning `Ok(None)`.

use gpui_kit::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub struct AppAssets;

const HUGE: &[(&str, &[u8])] = &[
    ("search-01", include_bytes!("../assets/icons/huge/search-01.svg")),
    ("layout-grid", include_bytes!("../assets/icons/huge/layout-grid.svg")),
    ("folder-01", include_bytes!("../assets/icons/huge/folder-01.svg")),
    ("file-01", include_bytes!("../assets/icons/huge/file-01.svg")),
    ("file-image", include_bytes!("../assets/icons/huge/file-image.svg")),
    (
        "calculator-01",
        include_bytes!("../assets/icons/huge/calculator-01.svg"),
    ),
    ("globe", include_bytes!("../assets/icons/huge/globe.svg")),
    ("moon-02", include_bytes!("../assets/icons/huge/moon-02.svg")),
    ("lock", include_bytes!("../assets/icons/huge/lock.svg")),
    ("power", include_bytes!("../assets/icons/huge/power.svg")),
    ("refresh-ccw", include_bytes!("../assets/icons/huge/refresh-ccw.svg")),
    ("log-out", include_bytes!("../assets/icons/huge/log-out.svg")),
    ("wifi-01", include_bytes!("../assets/icons/huge/wifi-01.svg")),
    ("bluetooth", include_bytes!("../assets/icons/huge/bluetooth.svg")),
    ("camera-01", include_bytes!("../assets/icons/huge/camera-01.svg")),
    ("terminal", include_bytes!("../assets/icons/huge/terminal.svg")),
    (
        "settings-01",
        include_bytes!("../assets/icons/huge/settings-01.svg"),
    ),
    ("zap", include_bytes!("../assets/icons/huge/zap.svg")),
    ("sleeping", include_bytes!("../assets/icons/huge/sleeping.svg")),
    ("clipboard", include_bytes!("../assets/icons/huge/clipboard.svg")),
    ("smile", include_bytes!("../assets/icons/huge/smile.svg")),
    ("copy-01", include_bytes!("../assets/icons/huge/copy-01.svg")),
    ("image-01", include_bytes!("../assets/icons/huge/image-01.svg")),
    ("text-01", include_bytes!("../assets/icons/huge/text-01.svg")),
    ("link-01", include_bytes!("../assets/icons/huge/link-01.svg")),
    ("task-01", include_bytes!("../assets/icons/huge/task-01.svg")),
    ("app-store", include_bytes!("../assets/icons/huge/app-store.svg")),
];

const PREFIX: &str = "icons/huge/";

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(name) = path.strip_prefix(PREFIX) {
            let stem = name.strip_suffix(".svg").unwrap_or(name);
            return Ok(HUGE
                .iter()
                .find(|(n, _)| *n == stem)
                .map(|(_, bytes)| Cow::Borrowed(*bytes)));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = gpui_kit::assets::AllAssets
            .list(path)
            .unwrap_or_default();
        if PREFIX.starts_with(path) || path.is_empty() || PREFIX == path {
            for (name, _) in HUGE {
                out.push(SharedString::from(format!("{PREFIX}{name}.svg")));
            }
        }
        Ok(out)
    }
}
