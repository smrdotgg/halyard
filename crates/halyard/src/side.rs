//! Beside and below the conversation: changes, files and plan on the right, the terminal under it.

use halyard_core::json::Json;
use rune::{Drag, El, Key, KeyEvent, ScrollSpec, Tx, col, el, grid, icon, row, text};
use rune_kit::diff::DiffView;
use rune_kit::{Button, ButtonVariant, ControlSize, ScrollBar, SegmentedControl, Spinner};
use serde_json::json;

use crate::app::App;
use crate::icons;
use crate::panel::{Scope, Tab};
use crate::term::{CELL_H, CELL_W, key_bytes};
use crate::theme::Theme;
use crate::timeline::{prose, todo};
use crate::view::tool;

const TABS: [(Tab, &str); 3] = [(Tab::Changes, "Diff"), (Tab::Files, "Files"), (Tab::Plan, "Plan")];

fn hush(t: &Theme, words: impl Into<String>) -> El {
    col().grow(1.0).center().padding(24.0).child(text(words.into()).font(t.k.ty.text_small).color(t.k.c.text_faint).wrap())
}

pub fn panel(s: &App, t: &Theme) -> El {
    let k = &t.k;
    let at = TABS.iter().position(|x| x.0 == s.panel.tab);
    let head = row()
        .w_full()
        .px(10.0)
        .py(8.0)
        .gap(6.0)
        .center_y()
        .child(SegmentedControl::new(&TABS.map(|x| x.1), at).label("Panel").on_pick(|s: &mut App, i, _: &mut Tx| s.show_panel(TABS[i].0)).build(k).key("panel-tabs"))
        .child(el().grow(1.0))
        .child(
            tool(t, &icons::CLOSE, "Close panel", "")
                .on_press(|s: &mut App| s.inspector.set_open(false))
                .build(k)
                .key("panel-close"),
        );
    let body = match s.panel.tab {
        Tab::Changes => changes(s, t),
        Tab::Files => files(s, t),
        Tab::Plan => plan(s, t),
    };
    col().key("panel").w_full().h_full().min_h(0.0).fill(t.card).child(head).child(body)
}

fn changes(s: &App, t: &Theme) -> El {
    let k = &t.k;
    let turns = s.thread.as_ref().map_or(0, |th| th.turns());
    let chip = |label: String, scope: Scope| {
        let on = s.panel.scope == scope;
        Button::new(label.clone()).variant(if on { ButtonVariant::Neutral } else { ButtonVariant::GhostMuted }).control_size(ControlSize::Small).on_press(move |s: &mut App| s.show_scope(scope)).build(k).key(format!("scope-{label}"))
    };
    let mut scopes = row().px(10.0).pb(8.0).gap(4.0).scroll_x().child(chip("Uncommitted".into(), Scope::Uncommitted));
    if turns > 0 {
        scopes = scopes.child(chip("Whole thread".into(), Scope::Thread)).children((1..=turns).rev().take(12).map(|n| chip(format!("Turn {n}"), Scope::Turn(n))));
    }
    let p = &s.panel;
    let body = if p.loading && p.diff.files().is_empty() {
        col().grow(1.0).center().child(Spinner::new().size(16.0).build(k))
    } else if !p.note.is_empty() {
        hush(t, p.note.clone())
    } else if p.diff.files().is_empty() {
        hush(t, "No changes")
    } else {
        col().w_full().grow(1.0).min_h(0.0).child(DiffView::new(|s: &App| &s.panel.diff, |s: &mut App| &mut s.panel.diff).key("diff").build(s, k))
    };
    col().w_full().grow(1.0).min_h(0.0).child(scopes.key("scopes")).child(body)
}

fn files(s: &App, t: &Theme) -> El {
    let k = &t.k;
    if let Some((path, words)) = &s.panel.file {
        let back = row().w_full().px(8.0).pb(8.0).gap(6.0).center_y().child(Button::new("Files").icon(&icons::FOLDER).variant(ButtonVariant::Ghost).control_size(ControlSize::Small).on_press(|s: &mut App| s.panel.file = None).build(k).key("files-back")).child(
            text(path.clone()).font(t.small()).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0),
        );
        let kind = path.rsplit_once('.').map_or("", |(_, e)| e);
        // Coloured text stays quick for ordinary files only.
        let lines: Vec<&str> = words.lines().take(3000).collect();
        let body = if matches!(kind, "md" | "markdown") { prose(t, format!("file-{path}"), words, false) } else { prose(t, format!("file-{path}"), &format!("~~~~~~{kind}\n{}\n~~~~~~", lines.join("\n")), false) };
        return col().w_full().grow(1.0).min_h(0.0).child(back).child(col().w_full().grow(1.0).min_h(0.0).px(12.0).pb(16.0).scroll(ScrollSpec { stick_bottom: false }).child(body).scroll_bar(k));
    }
    let shown = s.panel.visible_files();
    if shown.is_empty() {
        return hush(t, if s.panel.note.is_empty() { "No files" } else { &s.panel.note });
    }
    let list = shown.into_iter().take(1500).map(|(path, dir, depth)| {
        let name = path.rsplit('/').next().unwrap_or(path).to_owned();
        let open = s.panel.open_dirs.contains(path);
        let me = path.to_owned();
        row()
            .key(format!("path-{path}"))
            .role("treeitem")
            .label(name.clone())
            .focusable(true)
            .h(26.0)
            .pl(8.0 + 14.0 * depth as f32)
            .pr(8.0)
            .gap(6.0)
            .center_y()
            .radius(5.0)
            .hover(k.c.hover)
            .on_press(move |s: &mut App| {
                if !dir {
                    s.open_file(&me);
                } else if !s.panel.open_dirs.remove(&me) {
                    s.panel.open_dirs.insert(me.clone());
                }
            })
            .child(icon(if !dir { &icons::FILE } else if open { &icons::DOWN } else { &icons::RIGHT }, 13.0).color(k.c.icon_faint))
            .child(text(name).font(k.ty.text_small).color(if dir { k.c.text_base } else { k.c.text_muted }).truncate())
    });
    col().key("files").role("tree").label("Files").w_full().grow(1.0).min_h(0.0).px(8.0).pb(12.0).scroll(ScrollSpec { stick_bottom: false }).children(list).scroll_bar(k)
}

fn plan(s: &App, t: &Theme) -> El {
    let items = s.thread.as_ref().map_or(&[][..], |th| &th.items);
    let last = |kind: &str| items.iter().rev().find(|i| i.kind() == kind);
    let (steps, written) = (last("todo_list"), last("proposed_plan"));
    if steps.is_none() && written.is_none() {
        return hush(t, "No plan yet");
    }
    let mut c = col().w_full().grow(1.0).min_h(0.0).px(14.0).pb(16.0).gap(16.0).scroll(ScrollSpec { stick_bottom: false });
    if let Some(i) = steps {
        c = c.child(todo(t, i.raw.list("steps")));
    }
    if let Some(i) = written {
        c = c.child(prose(t, "side-plan".into(), i.raw.s("markdown"), i.raw.b("streaming")));
    }
    c.scroll_bar(&t.k)
}

pub fn terminal(s: &App, t: &Theme, height: f32) -> El {
    let k = &t.k;
    let term = &s.term;
    let grip = el().key("terminal-grip").w_full().h(6.0).cursor(rune::Cursor::ResizeNs).on_drag(|s: &mut App, d: &mut Drag, _: &mut Tx| s.term.height = (s.term.height - d.dy).clamp(120.0, 900.0));
    let head = row()
        .w_full()
        .px(12.0)
        .pb(4.0)
        .gap(8.0)
        .center_y()
        .child(icon(&icons::TERMINAL, 14.0).color(k.c.icon_muted))
        .child(text(s.cwd()).font(t.small()).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0))
        .child(Button::new("Clear").variant(ButtonVariant::GhostMuted).control_size(ControlSize::Small).on_press(|s: &mut App| s.terminal_call("terminal.clear", json!({}))).build(k).key("terminal-clear"))
        .child(tool(t, &icons::CLOSE, "Hide terminal", "").on_press(|s: &mut App, tx: &mut Tx| s.toggle_terminal(tx)).build(k).key("terminal-hide"));
    let mut screen = grid(term.size.0, CELL_W, CELL_H, term.rows(t)).w_full().h_full();
    if let Some((x, y)) = term.cursor() {
        let cell = el().pin(Some(f32::from(x) * CELL_W), Some(f32::from(y) * CELL_H), None, None).w(CELL_W).h(CELL_H).fill(t.accent.alpha(0.55));
        screen = screen.grid_caret(x, y).child(cell);
    }
    let area = col()
        .key("terminal")
        .label("Terminal")
        .focusable(true)
        .no_focus_ring()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .cursor(rune::Cursor::Text)
        .on_press(|_: &mut App, tx: &mut Tx| tx.focus("terminal", false))
        .on_key_preview(typed)
        .on_paste(|s: &mut App, words: &str, _: &mut Tx| {
            let data = s.term.paste(words);
            s.terminal_call("terminal.write", json!({"data": data}));
        })
        .on_wheel(|s: &mut App, w, _: &mut Tx| {
            let lines = (w.dy / CELL_H).round() as i32;
            s.term.scroll(if lines == 0 { w.dy.signum() as i32 } else { lines });
            true
        })
        .on_layout_tx(|s: &mut App, r: [f32; 4], _: &mut Tx| {
            if let Some((cols, rows)) = s.term.fit(r[2], r[3]) {
                s.terminal_call("terminal.resize", json!({"cols": cols, "rows": rows}));
            }
        })
        .child(screen);
    let mut c = col().key("terminal-drawer").w_full().h(height).border_sides([1.0, 0.0, 0.0, 0.0], t.line).child(grip).child(head).child(col().w_full().grow(1.0).min_h(0.0).px(12.0).pb(8.0).child(area));
    if let Some(why) = &term.ended {
        c = c.child(row().px(12.0).pb(8.0).gap(8.0).center_y().child(text(why.clone()).font(t.small()).color(k.c.text_muted).grow(1.0)).child(Button::new("Start again").control_size(ControlSize::Small).on_press(|s: &mut App| s.attach_terminal()).build(k).key("terminal-again")));
    }
    c
}

fn typed(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The shortcut that opened the terminal still closes it, and pasting stays pasting.
    if let Key::Command(c) = ev.key
        && (matches!(c, 'j' | 'k') || c == 'v' || ev.mods.logo || ev.mods.shift)
    {
        return false;
    }
    if ev.mods.shift && matches!(ev.key, Key::PageUp | Key::PageDown) {
        let page = i32::from(s.term.size.1) - 1;
        s.term.scroll(if ev.key == Key::PageUp { page } else { -page });
        return true;
    }
    let Some(data) = key_bytes(ev, s.term.screen.screen().application_cursor()) else { return false };
    let _ = tx;
    s.term.scroll(i32::MIN / 2);
    s.terminal_call("terminal.write", json!({"data": data}));
    true
}
