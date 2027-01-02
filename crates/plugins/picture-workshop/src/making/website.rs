//! The icons of a website: the files that browsers and phones look for, by the names that they are known by.

use glint_plugin::js;
use serde_json::{Value as Json, json};
use std::f64::consts::FRAC_1_SQRT_2;

/// A picture among them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WebIcon {
    /// What it is called.
    pub name: &'static str,
    /// How many pixels are on a side.
    pub side: u16,
    /// Phones put no ground of their own behind it, so it needs one.
    pub is_solid: bool,
    /// How much of its side the picture fills.
    pub part: f64,
    /// What the manifest says that it is for.
    pub purpose: Option<&'static str>,
}

/// Android cuts such an icon to a circle or another shape. What is in a circle of 80 % always stays, and this square is.
const SAFE: f64 = 0.8 * FRAC_1_SQRT_2;

const fn icon(name: &'static str, side: u16) -> WebIcon {
    WebIcon {
        name,
        side,
        is_solid: false,
        part: 1.0,
        purpose: None,
    }
}

/// All of them.
pub const WEB_ICONS: [WebIcon; 6] = [
    icon("favicon-16x16.png", 16),
    icon("favicon-32x32.png", 32),
    WebIcon {
        is_solid: true,
        ..icon("apple-touch-icon.png", 180)
    },
    WebIcon {
        purpose: Some("any"),
        ..icon("android-chrome-192x192.png", 192)
    },
    WebIcon {
        purpose: Some("any"),
        ..icon("android-chrome-512x512.png", 512)
    },
    WebIcon {
        is_solid: true,
        part: SAFE,
        purpose: Some("maskable"),
        ..icon("maskable-icon-512x512.png", 512)
    },
];

/// The sizes in `favicon.ico`, which browsers ask for even when no page names it.
pub const FAVICON_SIDES: [u16; 3] = [16, 32, 48];

/// The text of `site.webmanifest`, by which a phone finds the icons once somebody puts the site on its home screen.
#[must_use]
pub fn web_manifest(name: &str, color: &str) -> String {
    let icons = WEB_ICONS.iter().filter_map(
        |WebIcon {
             name, side, purpose, ..
         }| {
            let purpose = (*purpose)?;
            Some(json!({
                "src": format!("/{name}"),
                "sizes": format!("{side}x{side}"),
                "type": "image/png",
                "purpose": purpose,
            }))
        },
    );
    let icons: Vec<Json> = icons.collect();
    let manifest = json!({ "name": name, "icons": icons, "theme_color": color, "background_color": color });
    format!("{}\n", js::stringify_pretty(&manifest, 2))
}

/// What the head of each page says.
pub const HTML: &str = r#"<link rel="icon" href="/favicon.ico" sizes="48x48">
<link rel="icon" href="/favicon-32x32.png" sizes="32x32" type="image/png">
<link rel="icon" href="/favicon-16x16.png" sizes="16x16" type="image/png">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="manifest" href="/site.webmanifest">
"#;
