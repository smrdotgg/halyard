//! The server's terminal as this window sees it: a screen model fed by its output.

use std::cell::RefCell;
use std::rc::Rc;

use halyard_core::json::Json;
use rune::{Color, GridRow, Key, KeyEvent, Span, TextStyle};
use serde_json::Value;

use crate::theme::Theme;

pub const CELL_H: f32 = 17.0;
/// Advance of one cell of the 12.5-point monospaced face.
pub const CELL_W: f32 = 7.5;
const SCROLLBACK: usize = 5000;

pub struct Term {
    pub open: bool,
    pub height: f32,
    pub stream: u64,
    /// Columns and rows that fit the drawer.
    pub size: (u16, u16),
    pub screen: vt100::Parser,
    pub ended: Option<String>,
    /// The rows drawn last, handed back while they are unchanged.
    drawn: RefCell<(u64, Vec<(Vec<u8>, Rc<GridRow>)>)>,
}

impl Default for Term {
    fn default() -> Term {
        Term { open: false, height: 280.0, stream: 0, size: (100, 14), screen: vt100::Parser::new(14, 100, SCROLLBACK), ended: None, drawn: RefCell::default() }
    }
}

impl Term {
    pub fn reset(&mut self) {
        self.screen = vt100::Parser::new(self.size.1, self.size.0, SCROLLBACK);
        self.ended = None;
    }

    pub fn apply(&mut self, e: &Value) {
        match e.s("type") {
            "snapshot" | "started" | "restarted" => {
                self.reset();
                self.screen.process(e["snapshot"].s("history").as_bytes());
                if e["snapshot"].s("status") == "exited" {
                    self.ended = Some("The shell ended.".into());
                }
            }
            "output" => self.screen.process(e.s("data").as_bytes()),
            "cleared" => self.reset(),
            "exited" => self.ended = Some(if e.has("exitCode") { format!("The shell ended with code {}.", e.n("exitCode")) } else { "The shell ended.".into() }),
            "closed" => self.ended = Some("The terminal was closed.".into()),
            "error" => self.ended = Some(e.s("message").into()),
            _ => {}
        }
    }

    /// Fits the screen to a box of `w` by `h` points. The new size when it changed.
    pub fn fit(&mut self, w: f32, h: f32) -> Option<(u16, u16)> {
        let size = (((w / CELL_W) as u16).clamp(20, 400), ((h / CELL_H) as u16).clamp(5, 200));
        if size == self.size {
            return None;
        }
        self.size = size;
        self.screen.screen_mut().set_size(size.1, size.0);
        Some(size)
    }

    pub fn scroll(&mut self, lines: i32) {
        let at = self.screen.screen().scrollback() as i32;
        self.screen.screen_mut().set_scrollback((at + lines).max(0) as usize);
    }

    pub fn paste(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if self.screen.screen().bracketed_paste() { format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")) } else { text }
    }

    pub fn rows(&self, t: &Theme) -> Vec<Rc<GridRow>> {
        let screen = self.screen.screen();
        let (rows, cols) = screen.size();
        let mut drawn = self.drawn.borrow_mut();
        if drawn.0 != t.id {
            *drawn = (t.id, Vec::new());
        }
        let bytes: Vec<Vec<u8>> = screen.rows_formatted(0, cols).collect();
        for (y, bytes) in bytes.into_iter().enumerate().take(rows.into()) {
            if drawn.1.get(y).is_none_or(|(old, _)| *old != bytes) {
                let row = Rc::new(grid_row(screen, y as u16, cols, t));
                if y < drawn.1.len() { drawn.1[y] = (bytes, row) } else { drawn.1.push((bytes, row)) }
            }
        }
        drawn.1.truncate(rows.into());
        drawn.1.iter().map(|(_, r)| r.clone()).collect()
    }

    pub fn cursor(&self) -> Option<(u16, u16)> {
        let s = self.screen.screen();
        let (y, x) = s.cursor_position();
        (!s.hide_cursor() && s.scrollback() == 0 && self.ended.is_none()).then_some((x, y))
    }
}

fn colour(c: vt100::Color, t: &Theme) -> Option<Color> {
    const DARK: [u32; 16] = [0x3b4252, 0xe06c75, 0x8fc379, 0xe0b872, 0x6cabea, 0xc38be0, 0x5cc0c7, 0xc9d1d9, 0x6b7689, 0xf08a92, 0xa6db8f, 0xf2cd8b, 0x8cc2f7, 0xd8a5f2, 0x7edbe0, 0xf4f7fa];
    const LIGHT: [u32; 16] = [0x2b303b, 0xb4303c, 0x3c7d2c, 0x946400, 0x1c65b0, 0x8640a8, 0x12757d, 0x7a828f, 0x59616e, 0xcf3d4a, 0x4a9437, 0xad7700, 0x2a79cb, 0x9c52c0, 0x178a94, 0x1f242d];
    let hex = Color::srgb;
    match c {
        vt100::Color::Default => None,
        vt100::Color::Idx(i @ 0..16) => Some(hex(if t.dark { DARK } else { LIGHT }[usize::from(i)])),
        vt100::Color::Idx(i @ 16..232) => {
            let i = u32::from(i) - 16;
            let part = |v: u32| if v == 0 { 0 } else { 55 + 40 * v };
            Some(hex(part(i / 36) << 16 | part(i / 6 % 6) << 8 | part(i % 6)))
        }
        vt100::Color::Idx(i) => Some(hex((8 + 10 * (u32::from(i) - 232)) * 0x010101)),
        vt100::Color::Rgb(r, g, b) => Some(hex(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b))),
    }
}

fn grid_row(screen: &vt100::Screen, y: u16, cols: u16, t: &Theme) -> GridRow {
    let style: TextStyle = t.mono();
    let base = t.k.c.text_base;
    let mut line = String::new();
    let mut spans: Vec<Span> = Vec::new();
    let mut wide: Vec<(u16, String, Color)> = Vec::new();
    let mut fills: Vec<(u16, u16, Color)> = Vec::new();
    for x in 0..cols {
        let Some(cell) = screen.cell(y, x) else { break };
        let (mut fg, mut bg) = (colour(cell.fgcolor(), t), colour(cell.bgcolor(), t));
        if cell.inverse() {
            (fg, bg) = (Some(bg.unwrap_or(t.card)), Some(fg.unwrap_or(base)));
        }
        let mut ink = fg.unwrap_or(base);
        if cell.dim() {
            ink = ink.alpha(0.6);
        }
        if let Some(bg) = bg {
            match fills.last_mut() {
                Some(f) if f.1 == x && f.2 == bg => f.1 = x + 1,
                _ => fills.push((x, x + 1, bg)),
            }
        }
        let from = line.len();
        let text = cell.contents();
        // Wide and combined characters are set on their own cell so the rest stay in column.
        if cell.is_wide() || (!text.is_empty() && !text.is_ascii()) {
            wide.push((x, text.to_owned(), ink));
            line.push(' ');
        } else if text.is_empty() {
            line.push(' ');
        } else {
            line.push_str(text);
        }
        let mut span = Span::new(from, line.len());
        span.color = Some(ink);
        span.weight = cell.bold().then_some(700.0);
        span.italic = cell.italic();
        span.underline = cell.underline().then_some(ink);
        match spans.last_mut() {
            Some(s) if (s.color, s.weight, s.italic, s.underline.is_some()) == (span.color, span.weight, span.italic, span.underline.is_some()) => s.end = span.end,
            _ => spans.push(span),
        }
    }
    let mut row = GridRow::new(line, spans, style).wraps(screen.row_wrapped(y)).byte_order(true);
    for (from, to, c) in fills {
        row = row.fill(from, to, c);
    }
    for (x, text, ink) in wide {
        let width = if screen.cell(y, x).is_some_and(vt100::Cell::is_wide) { 2 } else { 1 };
        row = row.cell(x, width, text, style, ink);
    }
    row
}

/// The bytes a key sends to the program in the terminal.
pub fn key_bytes(ev: &KeyEvent, application: bool) -> Option<String> {
    let m = ev.mods;
    let letter = |c: char| c.is_ascii_alphabetic().then(|| char::from(c.to_ascii_lowercase() as u8 & 0x1f).to_string());
    let modifier = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl);
    let arrow = |c: char| match modifier {
        1 if application => format!("\x1bO{c}"),
        1 => format!("\x1b[{c}"),
        n => format!("\x1b[1;{n}{c}"),
    };
    Some(match &ev.key {
        Key::Text(s) if m.ctrl && !m.alt => letter(s.chars().next()?)?,
        Key::Text(s) if m.alt && !m.ctrl => format!("\x1b{s}"),
        Key::Text(s) => s.clone(),
        Key::Command(c) if m.ctrl && !m.logo && !m.shift => match c {
            ' ' | '@' => "\0".into(),
            '[' => "\x1b".into(),
            '\\' => "\x1c".into(),
            ']' => "\x1d".into(),
            c => letter(*c)?,
        },
        Key::Enter => "\r".into(),
        Key::Backspace => if m.alt { "\x1b\x7f" } else { "\x7f" }.into(),
        Key::Tab => if m.shift { "\x1b[Z" } else { "\t" }.into(),
        Key::Escape => "\x1b".into(),
        Key::Delete => "\x1b[3~".into(),
        Key::PageUp => "\x1b[5~".into(),
        Key::PageDown => "\x1b[6~".into(),
        Key::Up => arrow('A'),
        Key::Down => arrow('B'),
        Key::Right => arrow('C'),
        Key::Left => arrow('D'),
        Key::Home => arrow('H'),
        Key::End => arrow('F'),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    #[test]
    fn keys_reach_the_program_as_a_terminal_sends_them() {
        let key = |key: Key, mods: Mods| key_bytes(&KeyEvent { key, mods }, false).unwrap_or_default();
        let ctrl = Mods { ctrl: true, cmd: true, ..Mods::default() };
        assert_eq!(key(Key::Command('c'), ctrl), "\x03");
        assert_eq!(key(Key::Text("é".into()), Mods::default()), "é");
        assert_eq!(key(Key::Up, Mods::default()), "\x1b[A");
        assert_eq!(key(Key::Right, Mods { ctrl: true, ..Mods::default() }), "\x1b[1;5C");
        assert_eq!(key_bytes(&KeyEvent { key: Key::Up, mods: Mods::default() }, true).unwrap(), "\x1bOA");
    }

    #[test]
    fn a_snapshot_replaces_the_screen_and_output_adds_to_it() {
        let mut t = Term::default();
        t.apply(&serde_json::json!({"type": "output", "data": "old"}));
        t.apply(&serde_json::json!({"type": "snapshot", "snapshot": {"history": "$ ls\r\n", "status": "running"}}));
        t.apply(&serde_json::json!({"type": "output", "data": "a.txt"}));
        assert_eq!(t.screen.screen().contents(), "$ ls\na.txt");
        assert_eq!(t.fit(750.0, 170.0), Some((100, 10)));
        assert_eq!(t.fit(750.0, 170.0), None);
    }
}
