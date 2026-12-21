//! The thread list: search, sections, and a row per thread that says what it needs.

use halyard_core::json::Json;
use halyard_core::store::{Attention, Row, Section};
use halyard_core::time;
use rune::{Color, El, PointerPress, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Menu, MenuItem, ScrollBar, Spinner, TextInput};
use serde_json::json;

use crate::app::{App, Link, Open, Screen};
use crate::theme::Theme;
use crate::view::{keys, tool};
use crate::{icons, overlays};

pub fn view(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let k = &t.k;
    let search = TextInput::new(&s.search)
        .plain()
        .placeholder("Search")
        .label("Search threads")
        .width(None)
        .on_edit(|s: &mut App| &mut s.search)
        .on_submit(|s: &mut App, tx: &mut Tx| {
            if let Some(id) = found(s).first().map(|r| r.id().to_owned()) {
                s.search.clear();
                s.open_thread(&id, tx);
            }
        })
        .build(k)
        .key("search");
    let mut field = row().h(30.0).px(8.0).gap(6.0).center_y().grow(1.0).min_w(0.0).radius(7.0).fill(k.c.hover).child(icon(&icons::SEARCH, 14.0).color(k.c.icon_muted)).child(el().grow(1.0).min_w(0.0).child(search));
    if !s.search.text.is_empty() {
        field = field.child(IconButton::new(&icons::CLOSE).variant(IconButtonVariant::GhostMuted).control_size(ControlSize::Mini).label("Clear search").on_press(|s: &mut App| s.search.clear()).build(k).key("search-clear"));
    }
    let head = row()
        .gap(4.0)
        .center_y()
        .px(2.0)
        .pb(8.0)
        .child(field)
        .child(projects_menu(s, t, layer))
        .child(tool(t, &icons::NEW, "New thread", "new").help(format!("New thread  {}", keys("N"))).on_press(|s: &mut App, tx: &mut Tx| s.new_thread(None, tx)).build(k).key("new-thread"));

    let mut list = col().key("threads").role("list").label("Threads").gap(1.0).grow(1.0).min_h(0.0).pr(2.0).scroll(ScrollSpec { stick_bottom: false });
    if !s.search.text.trim().is_empty() {
        let hits = found(s);
        if hits.is_empty() {
            list = list.child(quiet(t, "No threads match"));
        }
        list = list.children(hits.iter().take(60).map(|r| thread_row(s, t, r)));
    } else {
        let mut any = false;
        for section in [Section::Pinned, Section::Active, Section::Snoozed, Section::Settled] {
            let mut rows = s.shell.section(section, s.now);
            rows.retain(|r| s.project_filter.as_ref().is_none_or(|p| r.project() == p));
            if section == Section::Snoozed {
                rows.sort_by_key(|r| time::parse(r.0.s("snoozedUntil")).unwrap_or(i64::MAX));
            }
            if rows.is_empty() {
                continue;
            }
            any = true;
            let (name, shelf) = match section {
                Section::Pinned => ("Pinned", false),
                Section::Active => ("Active", false),
                Section::Snoozed => ("Snoozed", true),
                Section::Settled => ("Settled", true),
            };
            let open = !shelf || s.shelves.contains(name);
            if shelf {
                list = list.child(shelf_header(t, name, rows.len(), open));
            }
            let shown = rows.iter().filter(|r| open || r.id() == s.thread_id()).take(if shelf { 80 } else { 400 });
            list = list.children(shown.map(|r| thread_row(s, t, r)));
        }
        if !any && s.shell.ready {
            list = list.child(quiet(t, "No threads yet"));
        }
    }
    col().w_full().h_full().min_h(0.0).child(head).child(list.scroll_bar(k)).child(footer(s, t))
}

fn quiet(t: &Theme, words: &str) -> El {
    row().justify_center().py(24.0).child(text(words.to_owned()).font(t.small()).color(t.k.c.text_faint))
}

fn found(s: &App) -> Vec<&Row> {
    let q = s.search.text.trim().to_lowercase();
    let mut rows: Vec<&Row> = s.shell.threads.values().filter(|r| r.listed() && (r.title().to_lowercase().contains(&q) || r.0.s("branch").to_lowercase().contains(&q) || s.shell.project_name(r.project()).to_lowercase().contains(&q))).collect();
    rows.sort_by_key(|r| (!r.title().to_lowercase().contains(&q), -r.activity()));
    rows
}

fn projects_menu(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let k = &t.k;
    let name = s.project_filter.as_ref().map(|p| s.shell.project_name(p).to_owned());
    let trigger = tool(t, &icons::FOLDER, "Projects", "projects")
        .pressed(name.is_some())
        .help(name.map_or("Projects".into(), |n| format!("Showing {n}")))
        .on_press(|s: &mut App| s.show_menu(Open::Projects))
        .build(k)
        .key("projects");
    let mut menu = Menu::new("projects-menu").trigger(trigger).open(s.open == Some(Open::Projects)).max_width(300.0).on_close(|s: &mut App| s.open = None);
    menu = menu.item(MenuItem::new("All projects").checked(s.project_filter.is_none()).on_select(|s: &mut App| s.project_filter = None));
    for (id, p) in &s.shell.projects {
        let pick = id.clone();
        menu = menu.item(MenuItem::new(p.s("title")).checked(s.project_filter.as_ref() == Some(id)).on_select(move |s: &mut App| s.project_filter = Some(pick.clone())));
    }
    menu.separator().item(MenuItem::new("Add project…").icon(&icons::PLUS).on_select_tx(|s: &mut App, tx: &mut Tx| overlays::ask_project(s, tx))).build(k, layer)
}

fn shelf_header(t: &Theme, name: &'static str, count: usize, open: bool) -> El {
    let k = &t.k;
    row()
        .key(format!("shelf-{name}"))
        .role("button")
        .label(name)
        .expanded(open)
        .focusable(true)
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .mt(6.0)
        .center_y()
        .radius(6.0)
        .hover(k.c.hover)
        .on_press(move |s: &mut App| {
            if !s.shelves.remove(name) {
                s.shelves.insert(name);
            }
        })
        .child(text(name).font(k.ty.text_xsmall_medium).color(k.c.text_muted).grow(1.0))
        .child(text(count.to_string()).font(t.small()).color(k.c.text_faint))
        .child(icon(if open { &icons::DOWN } else { &icons::RIGHT }, 12.0).color(k.c.icon_faint))
}

/// The word and colour for what a thread wants, or its age.
fn status(s: &App, t: &Theme, r: &Row) -> El {
    let c = &t.k.c;
    let say = |words: &str, ink: Color| text(words.to_owned()).font(t.k.ty.text_xsmall_medium).color(ink);
    match r.attention() {
        Attention::Approval => say("Needs approval", c.warning.fg),
        Attention::Question => say("Has a question", c.warning.fg),
        Attention::Working => row().gap(5.0).center_y().child(Spinner::new().size(11.0).color(t.accent).build(&t.k)).child(say("Working", t.accent)),
        Attention::Failed => say("Failed", c.danger.fg),
        Attention::Done => row().gap(5.0).center_y().child(el().w(6.0).h(6.0).radius(3.0).fill(c.success.icon)).child(say("Done", c.success.fg)),
        Attention::None => text(time::ago(r.activity(), s.now)).font(t.small()).color(c.text_faint),
    }
}

fn thread_row(s: &App, t: &Theme, r: &Row) -> El {
    let k = &t.k;
    let id = r.id().to_owned();
    let chosen = s.screen == Screen::Threads && s.thread_id() == id;
    let section = r.section(s.now);
    let quiet = matches!(section, Section::Snoozed | Section::Settled);
    let draft = !chosen && s.drafts.get(&id).is_some_and(|d| !d.empty());
    let (press, menu) = (id.clone(), id.clone());
    let mut line = col()
        .key(format!("thread-{id}"))
        .role("listitem")
        .label(r.title())
        .a11y_selected(chosen)
        .focusable(true)
        .hover_group()
        .w_full()
        .px(9.0)
        .py(if quiet { 5.0 } else { 7.0 })
        .gap(3.0)
        .radius(7.0)
        .on_press(move |s: &mut App, tx: &mut Tx| s.open_thread(&press, tx))
        .on_secondary_press(move |s: &mut App, p: PointerPress, _: &mut Tx| s.menu_at(&menu, p));
    line = if chosen { line.fill(t.selected) } else { line.hover(k.c.hover) };

    let ink = if quiet { k.c.text_muted } else { k.c.text_base };
    let title = text(r.title().to_owned()).font(if quiet { k.ty.text_small } else { k.ty.text_small_medium }).color(ink).truncate().grow(1.0).min_w(0.0);
    let small = |i, label: &str| IconButton::new(i).variant(IconButtonVariant::GhostMuted).control_size(ControlSize::Mini).label(label).help(label.to_owned());
    let mut acts = row().gap(2.0).center_y().fill(if chosen { t.selected } else { t.page }).radius(5.0).pin(None, Some(0.0), Some(0.0), Some(0.0)).group_opacity(0.0, 1.0);
    let me = id.clone();
    if quiet {
        let back = if section == Section::Snoozed { "thread.unsnooze" } else { "thread.unsettle" };
        acts = acts.child(small(&icons::UNDO, if section == Section::Snoozed { "Wake" } else { "Bring back" }).on_press(move |s: &mut App| s.command(&me, back, json!({"reason": "user"}))).build(k).key(format!("back-{id}")));
    } else {
        let snooze = id.clone();
        acts = acts
            .child(small(&icons::CLOCK, "Snooze").on_press(move |s: &mut App, tx: &mut Tx| {
                s.menu_point = tx.press_point().map_or(s.menu_point, |p| (p.window_x, p.window_y));
                s.show_menu(Open::Snooze { id: snooze.clone() });
            }).build(k).key(format!("snooze-{id}")))
            .child(small(&icons::CHECK, "Settle").on_press(move |s: &mut App, tx: &mut Tx| s.put_away(&me, "thread.settle", json!({}), tx)).build(k).key(format!("settle-{id}")));
    }
    let end = if section == Section::Snoozed { text(until(s.now, r)).font(t.small()).color(k.c.text_faint) } else { status(s, t, r) };
    let slot = row().h(20.0).center_y().justify_end().child(el().group_opacity(1.0, 0.0).child(end)).child(acts);

    if quiet {
        return line.child(row().gap(8.0).center_y().child(title).child(slot));
    }
    let mut top = row().gap(6.0).center_y();
    if section == Section::Pinned {
        top = top.child(icon(&icons::PIN, 12.0).color(k.c.icon_faint));
    }
    if draft {
        top = top.child(icon(&icons::PENCIL, 12.0).color(k.c.warning.icon).help("Unsent draft"));
    }
    line = line.child(top.child(title).child(slot));
    let mut under = row().gap(6.0).center_y().child(text(s.shell.project_name(r.project()).to_owned()).font(t.small()).color(k.c.text_muted).truncate().shrink());
    if !r.0.s("worktreePath").is_empty() {
        under = under.child(icon(&icons::BRANCH, 11.0).color(k.c.icon_faint)).child(text(r.0.s("branch").to_owned()).font(t.small()).color(k.c.text_faint).truncate().shrink());
    }
    for pr in r.0.list("pullRequests").iter().take(1) {
        under = under.child(text(format!("#{}", pr.n("number"))).font(t.small()).color(k.c.text_faint));
    }
    line.child(under)
}

fn until(now: i64, r: &Row) -> String {
    let left = time::parse(r.0.s("snoozedUntil")).unwrap_or(now) - now;
    match left / 3_600_000 {
        h if h > 24 * 3650 => "Until you wake it".into(),
        h if h >= 48 => format!("in {} days", h / 24),
        0 => format!("in {} min", (left / 60_000).max(1)),
        h => format!("in {h} h"),
    }
}

fn footer(s: &App, t: &Theme) -> El {
    let k = &t.k;
    let (dot, words) = match &s.link {
        Link::Online => (k.c.success.icon, s.server.as_ref().map_or(String::new(), |x| x.name.clone())),
        Link::Connecting => (k.c.warning.icon, "Connecting…".into()),
        Link::Offline { .. } => (k.c.warning.icon, "Offline".into()),
        Link::Blocked(_) => (k.c.danger.icon, "Not signed in".into()),
        Link::Off => (k.c.icon_faint, "No server".into()),
    };
    row()
        .gap(8.0)
        .center_y()
        .py(8.0)
        .px(8.0)
        .child(el().w(7.0).h(7.0).radius(3.5).fill(dot))
        .child(text(words).font(t.small()).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0).key("server-name"))
        .child(tool(t, &icons::GEAR, "Settings", "settings").help(format!("Settings  {}", keys(","))).on_press(|s: &mut App| s.screen = if s.screen == Screen::Settings { Screen::Threads } else { Screen::Settings }).build(k).key("settings"))
}
