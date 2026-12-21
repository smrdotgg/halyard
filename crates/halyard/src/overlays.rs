//! What opens over the window: a thread's menu, questions to confirm, the palette and notices.

use halyard_core::json::Json;
use halyard_core::store::Section;
use halyard_core::time;
use rune::{Color, El, Key, PointerPress, ScrollSpec, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, IconButton, IconButtonVariant, Menu, MenuItem, TextInput};
use serde_json::{Value, json};

use crate::app::{App, Ask, Open, Screen};
use crate::icons;
use crate::panel::Tab;
use crate::theme::{Lift, Theme};
use crate::view::keys;

const HOUR: i64 = 3_600_000;

pub fn add(s: &App, t: &Theme, layer: &mut Vec<El>) {
    match &s.open {
        Some(Open::Thread { id, at }) => thread_menu(s, t, id, *at, layer),
        Some(Open::Snooze { id }) => snooze_menu(s, t, id, layer),
        _ => {}
    }
    if let Some(ask) = &s.ask {
        question(s, t, ask, layer);
    }
    if s.palette.is_some() {
        layer.push(palette(s, t));
    }
    if !s.toasts.is_empty() {
        layer.push(toasts(s, t));
    }
}

pub fn ask_project(s: &mut App, tx: &mut Tx) {
    s.open = None;
    s.palette = None;
    s.ask_text = rune::TextEdit::new("");
    s.ask = Some(Ask::AddProject);
    tx.focus("ask", false);
}

/// The next time it is `hour` o'clock on this machine, at least `days` days on.
fn at_hour(now: i64, days: i64, hour: i64) -> i64 {
    let shift = i64::from(rune::LocalTime::at(now).offset) * 1000;
    let day = 24 * HOUR;
    ((now + shift).div_euclid(day) + days) * day + hour * HOUR - shift
}

fn snoozes(now: i64) -> [(&'static str, i64); 5] {
    [("In an hour", now + HOUR), ("In three hours", now + 3 * HOUR), ("Tomorrow morning", at_hour(now, 1, 9)), ("In a week", at_hour(now, 7, 9)), ("Until I wake it", 253_402_300_799_000)]
}

fn snooze_items(mut m: Menu, now: i64, id: &str) -> Menu {
    for (label, until) in snoozes(now) {
        let id = id.to_owned();
        m = m.item(MenuItem::new(label).on_select_tx(move |s: &mut App, tx: &mut Tx| {
            s.open = None;
            s.put_away(&id, "thread.snooze", json!({"snoozedUntil": time::iso(until)}), tx);
        }));
    }
    m
}

fn snooze_menu(s: &App, t: &Theme, id: &str, layer: &mut Vec<El>) {
    let m = Menu::new("snooze-menu").focus_return(format!("snooze-{id}")).open(true).on_close(|s: &mut App| s.open = None);
    let (x, y) = s.menu_point;
    snooze_items(m.at(x, y), s.now, id).build_overlay(&t.k, layer);
}

fn thread_menu(s: &App, t: &Theme, id: &str, (x, y): (f32, f32), layer: &mut Vec<El>) {
    let Some(r) = s.shell.threads.get(id) else { return };
    let section = r.section(s.now);
    let cmd = |kind: &'static str, fields: Value| {
        let id = id.to_owned();
        move |s: &mut App| {
            s.open = None;
            s.command(&id, kind, fields.clone());
        }
    };
    let owned = || id.to_owned();
    let mut m = rune_kit::context_menu("thread-menu", rune::el(), Some(PointerPress { x, y })).on_close(|s: &mut App| s.open = None);
    let title = r.title().to_owned();
    m = m.item(MenuItem::new("Rename…").on_select_tx({
        let (id, title) = (owned(), title.clone());
        move |s: &mut App, tx: &mut Tx| {
            s.open = None;
            s.ask_text = rune::TextEdit::new(title.clone());
            s.ask = Some(Ask::Rename { id: id.clone() });
            tx.focus("ask", false);
        }
    }));
    m = m.item(MenuItem::new("Write a new title").on_select(cmd("thread.metadata.update", json!({"regenerateTitle": true}))));
    m = if r.0.has("pinnedAt") { m.item(MenuItem::new("Unpin").on_select(cmd("thread.unpin", json!({})))) } else { m.item(MenuItem::new("Pin").on_select(cmd("thread.pin", json!({})))) };
    m = m.item(MenuItem::new("Mark as unread").on_select(cmd("thread.mark-unread", json!({}))));
    m = m.item(MenuItem::new("Fork").on_select_tx({
        let id = owned();
        move |s: &mut App, _: &mut Tx| {
            s.open = None;
            let made = halyard_core::uuid();
            let fields = json!({"createdBy": "user", "creationSource": "web", "sourceThreadId": id, "targetThreadId": made, "sourcePoint": {"type": "latest_stable"}});
            s.command_then(&id, "thread.fork", fields, move |s, ok, tx| {
                if ok {
                    s.open_thread(&made, tx);
                }
            });
        }
    }));
    m = m.item(MenuItem::new("Copy title").on_select_tx(move |s: &mut App, tx: &mut Tx| {
        s.open = None;
        tx.copy(title.clone());
    }));
    m = m.separator();
    match section {
        Section::Snoozed => m = m.item(MenuItem::new("Wake").on_select(cmd("thread.unsnooze", json!({"reason": "user"})))),
        Section::Settled => m = m.item(MenuItem::new("Bring back").on_select(cmd("thread.unsettle", json!({"reason": "user"})))),
        _ => {
            let id = owned();
            m = m.item(MenuItem::new("Settle").on_select_tx(move |s: &mut App, tx: &mut Tx| {
                s.open = None;
                s.put_away(&id, "thread.settle", json!({}), tx);
            }));
            let id = owned();
            m = m.item(MenuItem::new("Snooze…").on_select(move |s: &mut App| {
                s.menu_point = (x, y);
                s.open = Some(Open::Snooze { id: id.clone() });
            }));
        }
    }
    m = m.separator().item(MenuItem::new("Archive").on_select_tx({
        let id = owned();
        move |s: &mut App, tx: &mut Tx| {
            s.open = None;
            if s.thread_id() == id {
                s.new_thread(None, tx);
            }
            s.command(&id, "thread.archive", json!({}));
        }
    }));
    let (id, title) = (owned(), r.title().to_owned());
    m.item(MenuItem::new("Delete…").danger(true).on_select(move |s: &mut App| {
        s.open = None;
        s.ask = Some(Ask::Delete { id: id.clone(), title: title.clone() });
    }))
    .build_overlay(&t.k, layer);
}

/// What a question says and what its button does.
fn words(ask: &Ask) -> (&'static str, String, &'static str, Option<&'static str>) {
    match ask {
        Ask::Delete { title, .. } => ("Delete this thread?", format!("“{title}” and its history will be gone from the server."), "Delete", None),
        Ask::Rename { .. } => ("Rename thread", String::new(), "Rename", Some("Title")),
        Ask::Rollback { .. } => ("Go back to before this message?", "It and everything after it leaves the thread, and files return to how they were then.".into(), "Go back", None),
        Ask::Commit { action } => (if *action == "commit" { "Commit changes" } else { "Commit and push" }, String::new(), "Commit", Some("Message (written for you if left empty)")),
        Ask::AddProject => ("Add a project", String::new(), "Add", Some("Folder on the server, like /home/you/app")),
        Ask::Forget { name, .. } => ("Remove this server?", format!("Halyard forgets its sign-in to {name}. Nothing on the server changes."), "Remove", None),
    }
}

fn confirm(s: &mut App, tx: &mut Tx) {
    let typed = s.ask_text.text.clone();
    match s.ask.take() {
        Some(Ask::Delete { id, .. }) => {
            if s.thread_id() == id {
                s.new_thread(None, tx);
            }
            s.command(&id, "thread.delete", json!({}));
        }
        Some(Ask::Rename { id }) => s.rename(&id, typed),
        Some(Ask::Rollback { scope, checkpoint }) => {
            let id = s.thread_id().to_owned();
            s.command(&id, "checkpoint.rollback", json!({"scopeId": scope, "checkpointId": checkpoint, "restoreFiles": true}));
        }
        Some(Ask::Commit { action }) => s.git(action, &typed),
        Some(Ask::AddProject) => s.add_project(typed),
        Some(Ask::Forget { id, .. }) => s.forget(&id),
        None => {}
    }
    tx.focus("composer", false);
}

fn question(s: &App, t: &Theme, ask: &Ask, layer: &mut Vec<El>) {
    let k = &t.k;
    let (title, about, act, field) = words(ask);
    let danger = matches!(ask, Ask::Delete { .. } | Ask::Rollback { .. } | Ask::Forget { .. });
    let mut d = Dialog::new("ask-dialog", title).open(true).width(440.0).fit().on_close(|s: &mut App| s.ask = None);
    if !about.is_empty() {
        d = d.description(about);
    }
    if let Some(hint) = field {
        d = d.child(TextInput::new(&s.ask_text).placeholder(hint).label(hint).width(None).on_edit(|s: &mut App| &mut s.ask_text).on_submit(confirm).build(k).key("ask").autofocus());
    }
    d.footer(
        row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(Button::new("Cancel").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.ask = None).build(k).key("ask-cancel"))
            .child(Button::new(act).variant(if danger { ButtonVariant::Danger } else { ButtonVariant::Contrast }).on_press(confirm).build(k).key("ask-ok")),
    )
    .build(k, layer);
}

// ---- Palette ----

#[derive(Clone)]
enum Do {
    Open(String),
    New(String),
    Run(fn(&mut App, &mut Tx)),
}

struct Entry {
    icon: &'static rune::Icon,
    label: String,
    detail: String,
    act: Do,
}

pub fn toggle_palette(s: &mut App, tx: &mut Tx) {
    s.palette = if s.palette.is_some() { None } else { Some((rune::TextEdit::new(""), 0)) };
    tx.focus(if s.palette.is_some() { "palette" } else { "composer" }, false);
}

fn entries(s: &App, query: &str) -> Vec<Entry> {
    let q: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let fits = |label: &str, detail: &str| {
        let all = format!("{label} {detail}").to_lowercase();
        q.iter().all(|w| all.contains(w))
    };
    let runs: [(&'static rune::Icon, &str, &str, fn(&mut App, &mut Tx)); 8] = [
        (&icons::NEW, "New thread", "N", |s, tx| s.new_thread(None, tx)),
        (&icons::PLUS, "Add project", "", ask_project),
        (&icons::PANEL, "Show changes", "D", |s, _| s.show_panel(Tab::Changes)),
        (&icons::FILE, "Show files", "E", |s, _| s.show_panel(Tab::Files)),
        (&icons::TERMINAL, "Show or hide the terminal", "J", |s, tx| s.toggle_terminal(tx)),
        (&icons::GEAR, "Settings", ",", |s, _| s.screen = Screen::Settings),
        (&icons::SERVER, "Connect to another server", "", |s, _| s.screen = Screen::Connect),
        (&icons::THOUGHT, "Switch between light and dark", "", |s, _| {
            let next = if s.config.prefs.s("theme") == "dark" { "light" } else { "dark" };
            s.set_pref("theme", next);
        }),
    ];
    let mut threads: Vec<_> = s.shell.threads.values().filter(|r| r.listed() && fits(r.title(), s.shell.project_name(r.project()))).collect();
    threads.sort_by_key(|r| -r.activity());
    let threads = threads.into_iter().take(if q.is_empty() { 6 } else { 30 }).map(|r| Entry { icon: &icons::QUEUE, label: r.title().into(), detail: s.shell.project_name(r.project()).into(), act: Do::Open(r.id().into()) });
    let commands = runs.into_iter().filter(|(_, l, _, _)| fits(l, "")).map(|(icon, l, key, f)| Entry { icon, label: l.into(), detail: if key.is_empty() { String::new() } else { keys(key) }, act: Do::Run(f) });
    let projects = s.shell.projects.iter().filter(|(_, p)| !q.is_empty() && fits("New thread in", p.s("title"))).map(|(id, p)| Entry { icon: &icons::FOLDER, label: format!("New thread in {}", p.s("title")), detail: p.s("workspaceRoot").into(), act: Do::New(id.clone()) });
    if q.is_empty() { commands.chain(threads).collect() } else { threads.chain(commands).chain(projects).collect() }
}

fn choose(s: &mut App, at: usize, tx: &mut Tx) {
    let Some((edit, _)) = s.palette.take() else { return };
    let Some(e) = entries(s, &edit.text).into_iter().nth(at) else { return };
    match e.act {
        Do::Open(id) => s.open_thread(&id, tx),
        Do::New(project) => s.new_thread(Some(project), tx),
        Do::Run(f) => f(s, tx),
    }
}

fn palette(s: &App, t: &Theme) -> El {
    let k = &t.k;
    let (edit, at) = s.palette.as_ref().expect("the palette is open");
    let all = entries(s, &edit.text);
    let at = (*at).min(all.len().saturating_sub(1));
    let n = all.len();
    let field = TextInput::new(edit)
        .plain()
        .placeholder("Find a thread or command")
        .label("Find a thread or command")
        .width(None)
        .on_edit_opt(|s: &mut App| s.palette.as_mut().map(|p| &mut p.0))
        .on_change(|s: &mut App, _: &mut Tx| {
            if let Some(p) = &mut s.palette {
                p.1 = 0;
            }
        })
        .on_key(move |s: &mut App, ev, tx| {
            let to = match ev.key {
                Key::Down if n > 0 => (at + 1) % n,
                Key::Up if n > 0 => (at + n - 1) % n,
                Key::Enter => {
                    choose(s, at, tx);
                    return true;
                }
                _ => return false,
            };
            if let Some(p) = &mut s.palette {
                p.1 = to;
            }
            tx.scroll_into_view(format!("found-{to}"));
            true
        })
        .build(k)
        .key("palette")
        .autofocus();
    let mut list = col().key("found").role("listbox").label("Results").w_full().max_h(380.0).padding(6.0).scroll(ScrollSpec { stick_bottom: false });
    if all.is_empty() {
        list = list.child(row().justify_center().py(24.0).child(text("Nothing matches").font(k.ty.text_small).color(k.c.text_faint)));
    }
    list = list.children(all.into_iter().enumerate().map(|(i, e)| {
        let mut r = row()
            .key(format!("found-{i}"))
            .role("option")
            .label(e.label.clone())
            .a11y_selected(i == at)
            .h(36.0)
            .px(10.0)
            .gap(10.0)
            .center_y()
            .radius(8.0)
            .hover(k.c.hover)
            .on_press(move |s: &mut App, tx: &mut Tx| choose(s, i, tx))
            .child(icon(e.icon, 15.0).color(k.c.icon_muted))
            .child(text(e.label).font(k.ty.text_small_medium).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
            .child(text(e.detail).font(t.small()).color(k.c.text_faint).truncate().max_w(220.0));
        if i == at {
            r = r.fill(t.selected);
        }
        r
    }));
    let card = col()
        .key("palette-card")
        .role("dialog")
        .label("Find")
        .w(600.0)
        .mt(110.0)
        .radius(14.0)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_base)
        .lift(&k.elevation.overlay)
        .clip_rounded(14.0)
        .modal(true, |s: &mut App| s.palette = None)
        .child(row().w_full().h(48.0).px(16.0).gap(10.0).center_y().border_sides([0.0, 0.0, 1.0, 0.0], t.line).child(icon(&icons::SEARCH, 16.0).color(k.c.icon_muted)).child(rune::el().grow(1.0).min_w(0.0).child(field)))
        .child(list);
    col().key("palette-scrim").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).items_center().fill(k.c.scrim).child(card)
}

// ---- Notices ----

fn toasts(s: &App, t: &Theme) -> El {
    let k = &t.k;
    let stack = col().key("toasts").role("region").label("Notices").gap(8.0).items_center().children(s.toasts.iter().map(|n| {
        let id = n.id;
        let mut r = row()
            .key(format!("toast-{id}"))
            .role(if n.error { "alert" } else { "status" })
            .label(n.text.clone())
            .min_h(38.0)
            .pl(14.0)
            .pr(6.0)
            .py(5.0)
            .gap(8.0)
            .center_y()
            .max_w(560.0)
            .radius(10.0)
            .fill(k.c.layer_01)
            .border(1.0, k.c.border_base)
        .lift(&k.elevation.floating);
        if n.error {
            r = r.child(icon(&icons::ALERT, 15.0).color(k.c.danger.icon));
        }
        r = r.child(text(n.text.clone()).font(k.ty.text_small).color(k.c.text_base).wrap().max_lines(4).shrink().min_w(0.0));
        if n.undo.is_some() {
            r = r.child(Button::new("Undo").variant(ButtonVariant::Ghost).control_size(ControlSize::Small).on_press(move |s: &mut App| s.undo(id)).build(k).key(format!("undo-{id}")));
        }
        r.child(IconButton::new(&icons::CLOSE).variant(IconButtonVariant::GhostMuted).control_size(ControlSize::Small).label("Dismiss").on_press(move |s: &mut App| s.toasts.retain(|t| t.id != id)).build(k))
    }));
    row().key("toast-dock").pin(Some(s.sidebar.shown_width()), None, Some(0.0), Some(24.0)).justify_center().fill(Color::TRANSPARENT).child(stack)
}
