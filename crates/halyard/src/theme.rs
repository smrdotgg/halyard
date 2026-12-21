//! Halyard's look: ink and paper with a signal-flag accent, light and dark.

use halyard_core::json::Json;
use rune::{Color, TextStyle, oklch};
use rune_kit::{Kit, PaletteFocus, PaletteSeed};
use serde_json::Value;

#[derive(Clone)]
pub struct Theme {
    pub k: Kit,
    pub dark: bool,
    pub accent: Color,
    /// Text and marks on the accent.
    pub on_accent: Color,
    pub page: Color,
    pub card: Color,
    pub raised: Color,
    pub selected: Color,
    pub bubble: Color,
    pub line: Color,
    /// Reading size of the conversation, in points.
    pub size: f32,
    /// Changes when anything drawn with this theme has to be drawn again.
    pub id: u64,
}

pub const ACCENTS: [(&str, f32, f32); 5] = [("Teal", 190.0, 0.10), ("Coral", 32.0, 0.16), ("Indigo", 275.0, 0.15), ("Moss", 140.0, 0.12), ("Slate", 250.0, 0.025)];

pub fn accent(name: &str, dark: bool) -> Color {
    let (_, hue, chroma) = ACCENTS.iter().find(|a| a.0 == name).unwrap_or(&ACCENTS[0]);
    if dark { oklch(0.76, *chroma, *hue) } else { oklch(0.52, *chroma, *hue) }
}

pub fn build(prefs: &Value, system_dark: bool) -> Theme {
    let dark = match prefs.s("theme") {
        "light" => false,
        "dark" => true,
        _ => system_dark,
    };
    let name = prefs.s("accent");
    let accent = accent(name, dark);
    let size = match prefs.s("text") {
        "small" => 13.0,
        "large" => 16.0,
        _ => 14.5,
    };
    let c = |l: f32, chroma: f32| oklch(l, chroma, 245.0);
    let (page, card, raised, fg) = if dark { (c(0.175, 0.012), c(0.215, 0.012), c(0.26, 0.014), c(0.93, 0.006)) } else { (c(0.966, 0.006), c(0.995, 0.002), c(0.95, 0.008), c(0.25, 0.008)) };
    let mut k = Kit::from_palette_focus(PaletteSeed { bg: card, fg, accent }, PaletteFocus::Accent);
    k.c.page = page;
    k.c.bg_deep = page;
    let hue = ACCENTS.iter().position(|a| a.0 == name).unwrap_or(0) as u64;
    Theme {
        dark,
        accent,
        on_accent: if dark { c(0.18, 0.02) } else { Color::WHITE },
        page,
        card,
        raised,
        selected: if dark { c(0.29, 0.02) } else { c(0.915, 0.012) },
        bubble: if dark { c(0.275, 0.018) } else { c(0.94, 0.012) },
        line: k.c.border_muted,
        size,
        id: u64::from(dark) | hue << 1 | (size as u64) << 8,
        k,
    }
}

impl Theme {
    pub fn body(&self) -> TextStyle {
        TextStyle::new(self.size, 400.0).lh((self.size * 1.6).round())
    }
    pub fn mono(&self) -> TextStyle {
        TextStyle { size: 12.5, line_height: 18.0, ..self.k.ty.mono }
    }
    #[allow(clippy::misnamed_getters)]
    pub fn small(&self) -> TextStyle {
        self.k.ty.text_xsmall
    }
}

pub trait Lift {
    /// Raises an element off the page with a layered shadow.
    fn lift(self, shadows: &[rune::Shadow]) -> Self;
}

impl Lift for rune::El {
    fn lift(self, shadows: &[rune::Shadow]) -> Self {
        shadows.iter().fold(self, |e, s| e.box_shadow(*s))
    }
}
