use std::sync::OnceLock;

use gpui::{Rgba, rgb, rgba};

use crate::models::http::HttpMethod;
use crate::services::code_editor::SyntaxTokenKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccentPalette {
    pub primary: u32,
    pub primary_hover: u32,
    pub soft_bg: u32,
    pub selection_bg: u32,
}

static SYSTEM_ACCENT: OnceLock<AccentPalette> = OnceLock::new();
static UI_FONT: OnceLock<String> = OnceLock::new();
static MONO_FONT: OnceLock<String> = OnceLock::new();

const PREFERRED_UI_FONTS: &[&str] = &[
    "Adwaita Sans",
    "Inter",
    "Noto Sans",
    "Segoe UI",
    "Ubuntu",
    "SF Pro Text",
    "Helvetica Neue",
    "DejaVu Sans",
    "Liberation Sans",
    "Arial",
];

const PREFERRED_MONO_FONTS: &[&str] = &[
    "JetBrains Mono",
    "Adwaita Mono",
    "Noto Sans Mono",
    "Cascadia Mono",
    "Cascadia Code",
    "SF Mono",
    "Menlo",
    "Fira Code",
    "Ubuntu Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Consolas",
    "Courier New",
];

pub fn pick_ui_font(available: &[String]) -> String {
    for preferred in PREFERRED_UI_FONTS {
        if let Some(found) = available
            .iter()
            .find(|name| name.eq_ignore_ascii_case(preferred))
        {
            return found.clone();
        }
    }
    ".SystemUIFont".to_string()
}

pub fn pick_mono_font(available: &[String]) -> String {
    for preferred in PREFERRED_MONO_FONTS {
        if let Some(found) = available
            .iter()
            .find(|name| name.eq_ignore_ascii_case(preferred))
        {
            return found.clone();
        }
    }
    if let Some(found) = available.iter().find(|name| {
        let lower = name.to_ascii_lowercase();
        lower.contains("mono") && !lower.contains("emoji") && !lower.contains("symbol")
    }) {
        return found.clone();
    }
    "monospace".to_string()
}

pub fn init_fonts(cx: &gpui::App) {
    let available = cx.text_system().all_font_names();
    let _ = UI_FONT.set(pick_ui_font(&available));
    let _ = MONO_FONT.set(pick_mono_font(&available));
}

pub fn ui_font() -> &'static str {
    UI_FONT.get().map(String::as_str).unwrap_or(".SystemUIFont")
}

pub fn mono_font() -> &'static str {
    MONO_FONT.get().map(String::as_str).unwrap_or("monospace")
}

pub fn should_round_window(window: &gpui::Window) -> bool {
    let (is_client_decorations, is_tiled) = match window.window_decorations() {
        gpui::Decorations::Client { tiling } => {
            (true, tiling.top || tiling.bottom || tiling.left || tiling.right)
        }
        gpui::Decorations::Server => (false, false),
    };
    is_client_decorations && !window.is_maximized() && !is_tiled
}

fn rgb_hex(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn rgba_hex(r: u8, g: u8, b: u8, a: u8) -> u32 {
    (rgb_hex(r, g, b) << 8) | (a as u32)
}

pub fn palette_from_rgb(r: u8, g: u8, b: u8) -> AccentPalette {
    let dr = (r as f32 * 0.84).round().clamp(0.0, 255.0) as u8;
    let dg = (g as f32 * 0.84).round().clamp(0.0, 255.0) as u8;
    let db = (b as f32 * 0.84).round().clamp(0.0, 255.0) as u8;
    AccentPalette {
        primary: rgb_hex(r, g, b),
        primary_hover: rgb_hex(dr, dg, db),
        soft_bg: rgba_hex(r, g, b, 0x2b),
        selection_bg: rgba_hex(r, g, b, 0x48),
    }
}

pub fn palette_for_accent_name(name: &str) -> Option<AccentPalette> {
    let normalized = name.trim().trim_matches(|c| c == '\'' || c == '"').to_ascii_lowercase();
    match normalized.as_str() {
        "blue" => Some(palette_from_rgb(0x3b, 0x82, 0xf6)),
        "teal" => Some(palette_from_rgb(0x14, 0xb8, 0xa6)),
        "green" => Some(palette_from_rgb(0x22, 0xc5, 0x5e)),
        "yellow" => Some(palette_from_rgb(0xea, 0xb3, 0x08)),
        "orange" => Some(palette_from_rgb(0xf9, 0x73, 0x16)),
        "red" => Some(palette_from_rgb(0xef, 0x44, 0x44)),
        "pink" => Some(palette_from_rgb(0xec, 0x48, 0x99)),
        "purple" => Some(palette_from_rgb(0xa8, 0x55, 0xf7)),
        "slate" | "graphite" => Some(palette_from_rgb(0x64, 0x74, 0x8b)),
        _ => None,
    }
}

fn default_accent_palette() -> AccentPalette {
    palette_from_rgb(0x3b, 0x82, 0xf6)
}

#[cfg(target_os = "linux")]
fn detect_system_accent() -> AccentPalette {
    if let Ok(output) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "accent-color"])
        .output()
        && output.status.success()
        && let Ok(text) = String::from_utf8(output.stdout)
        && let Some(palette) = palette_for_accent_name(&text)
    {
        return palette;
    }

    if let Some(config_dir) = dirs::config_dir()
        && let Ok(raw) = std::fs::read_to_string(config_dir.join("kdeglobals"))
    {
        for line in raw.lines() {
            if let Some(value) = line.strip_prefix("AccentColor=") {
                let parts: Vec<u8> = value
                    .split(',')
                    .filter_map(|p| p.trim().parse::<u8>().ok())
                    .collect();
                if parts.len() >= 3 {
                    return palette_from_rgb(parts[0], parts[1], parts[2]);
                }
            }
        }
    }

    default_accent_palette()
}

#[cfg(target_os = "macos")]
fn detect_system_accent() -> AccentPalette {
    if let Ok(output) = std::process::Command::new("defaults")
        .args(["read", "-g", "AppleAccentColor"])
        .output()
        && output.status.success()
        && let Ok(text) = String::from_utf8(output.stdout)
    {
        let name = match text.trim() {
            "-1" => "graphite",
            "0" => "red",
            "1" => "orange",
            "2" => "yellow",
            "3" => "green",
            "4" => "blue",
            "5" => "purple",
            "6" => "pink",
            _ => "",
        };
        if let Some(palette) = palette_for_accent_name(name) {
            return palette;
        }
    }
    default_accent_palette()
}

#[cfg(target_os = "windows")]
fn detect_system_accent() -> AccentPalette {
    if let Ok(output) = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\DWM",
            "/v",
            "AccentColor",
        ])
        .output()
        && output.status.success()
        && let Ok(text) = String::from_utf8(output.stdout)
    {
        for token in text.split_whitespace() {
            if let Some(hex) = token.strip_prefix("0x").or_else(|| token.strip_prefix("0X"))
                && let Ok(val) = u32::from_str_radix(hex, 16)
            {
                let r = (val & 0xff) as u8;
                let g = ((val >> 8) & 0xff) as u8;
                let b = ((val >> 16) & 0xff) as u8;
                return palette_from_rgb(r, g, b);
            }
        }
    }
    default_accent_palette()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn detect_system_accent() -> AccentPalette {
    default_accent_palette()
}

pub fn init_system_accent() {
    let _ = SYSTEM_ACCENT.get_or_init(detect_system_accent);
}

fn accent() -> AccentPalette {
    *SYSTEM_ACCENT.get_or_init(default_accent_palette)
}

pub fn bg_app() -> Rgba {
    rgb(0x111318)
}

pub fn bg_surface() -> Rgba {
    rgb(0x171a21)
}

pub fn bg_elevated() -> Rgba {
    rgb(0x20242e)
}

pub fn bg_input() -> Rgba {
    rgb(0x0d0f14)
}

pub fn border_default() -> Rgba {
    rgb(0x282d3a)
}

pub fn border_focused() -> Rgba {
    rgb(accent().primary)
}

pub fn text_primary() -> Rgba {
    rgb(0xf1f5f9)
}

pub fn text_muted() -> Rgba {
    rgb(0x8b95a7)
}

pub fn gutter_text() -> Rgba {
    rgb(0x525c6e)
}

pub fn accent_primary() -> Rgba {
    rgb(accent().primary)
}

pub fn accent_primary_hover() -> Rgba {
    rgb(accent().primary_hover)
}

pub fn accent_postman() -> Rgba {
    rgb(accent().primary)
}

pub fn danger() -> Rgba {
    rgb(0xef4444)
}

pub fn danger_hover() -> Rgba {
    rgb(0xdc2626)
}

pub fn danger_bg() -> Rgba {
    rgba(0xef444424)
}

pub fn selection_bg() -> Rgba {
    rgba(accent().selection_bg)
}

pub fn active_field_bg() -> Rgba {
    rgba(accent().soft_bg)
}

pub fn secondary_highlight_bg() -> Rgba {
    rgba(0x94a3b820)
}

pub fn bracket_match_bg() -> Rgba {
    rgba(0xfbbf2438)
}

pub fn bracket_match_color() -> Rgba {
    rgb(0xfbbf24)
}

pub fn modal_backdrop() -> Rgba {
    rgba(0x05070bcc)
}

pub fn var_resolved_color() -> Rgba {
    rgb(0x60a5fa)
}

pub fn var_resolved_bg() -> Rgba {
    rgba(0x3b82f626)
}

pub fn var_unresolved_color() -> Rgba {
    rgb(0xf87171)
}

pub fn var_unresolved_bg() -> Rgba {
    rgba(0xef444426)
}

pub fn syntax_color(kind: SyntaxTokenKind) -> Rgba {
    match kind {
        SyntaxTokenKind::Plain => text_primary(),
        SyntaxTokenKind::JsonKey => rgb(0x7dd3fc),
        SyntaxTokenKind::JsonString => rgb(0xfdba74),
        SyntaxTokenKind::JsonNumber => rgb(0x4ade80),
        SyntaxTokenKind::JsonBool => rgb(0xc4b5fd),
        SyntaxTokenKind::JsonNull => rgb(0xf472b6),
        SyntaxTokenKind::Punctuation => rgb(0x64748b),
        SyntaxTokenKind::JsKeyword => rgb(0xc084fc),
        SyntaxTokenKind::JsComment => rgb(0x64748b),
        SyntaxTokenKind::JsFunction => rgb(0x60a5fa),
        SyntaxTokenKind::JsBuiltin => rgb(0x38bdf8),
    }
}

pub fn method_color(method: HttpMethod) -> Rgba {
    match method {
        HttpMethod::Get => rgb(0x34d399),
        HttpMethod::Post => rgb(0xfbbf24),
        HttpMethod::Put => rgb(0x60a5fa),
        HttpMethod::Patch => rgb(0xc084fc),
        HttpMethod::Delete => rgb(0xf87171),
        HttpMethod::Head => rgb(0x2dd4bf),
        HttpMethod::Options => rgb(0x94a3b8),
    }
}

pub fn method_bg(method: HttpMethod) -> Rgba {
    match method {
        HttpMethod::Get => rgba(0x34d39920),
        HttpMethod::Post => rgba(0xfbbf2420),
        HttpMethod::Put => rgba(0x60a5fa20),
        HttpMethod::Patch => rgba(0xc084fc20),
        HttpMethod::Delete => rgba(0xf8717120),
        HttpMethod::Head => rgba(0x2dd4bf20),
        HttpMethod::Options => rgba(0x94a3b820),
    }
}

pub fn status_color(status: u16) -> Rgba {
    match status {
        200..=299 => rgb(0x34d399),
        300..=399 => rgb(0x60a5fa),
        400..=499 => rgb(0xfbbf24),
        _ => rgb(0xf87171),
    }
}

pub fn status_bg(status: u16) -> Rgba {
    match status {
        200..=299 => rgba(0x34d39922),
        300..=399 => rgba(0x60a5fa22),
        400..=499 => rgba(0xfbbf2422),
        _ => rgba(0xf8717122),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_maps_system_accent_names_and_rgb() {
        assert_eq!(palette_for_accent_name("'blue'").unwrap().primary, 0x3b82f6);
        assert_eq!(palette_for_accent_name("purple").unwrap().primary, 0xa855f7);
        assert_eq!(palette_for_accent_name("Orange").unwrap().primary, 0xf97316);
        assert!(palette_for_accent_name("unknown").is_none());

        let custom = palette_from_rgb(0x10, 0x20, 0x30);
        assert_eq!(custom.primary, 0x102030);
        assert_eq!(custom.soft_bg, 0x1020302b);
        assert_eq!(custom.selection_bg, 0x10203048);
    }

    #[test]
    fn picks_preferred_and_fallback_fonts() {
        let installed = vec![
            "Cantarell".to_string(),
            "Noto Sans".to_string(),
            "Adwaita Sans".to_string(),
        ];
        assert_eq!(pick_ui_font(&installed), "Adwaita Sans");

        let only_noto = vec!["Cantarell".to_string(), "Noto Sans".to_string()];
        assert_eq!(pick_ui_font(&only_noto), "Noto Sans");
        assert_eq!(pick_ui_font(&[]), ".SystemUIFont");

        let monos = vec![
            "Liberation Mono".to_string(),
            "Noto Sans Mono".to_string(),
            "Noto Color Emoji".to_string(),
        ];
        assert_eq!(pick_mono_font(&monos), "Noto Sans Mono");

        let custom_mono = vec![
            "Emoji Mono".to_string(),
            "MyCustomMono".to_string(),
        ];
        assert_eq!(pick_mono_font(&custom_mono), "MyCustomMono");
        assert_eq!(pick_mono_font(&[]), "monospace");
    }
}
