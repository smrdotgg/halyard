//! The window: the thread list, the conversation, the panel beside it, and the keys that work
//! everywhere.

use rune::{Cx, El, Key, KeyEvent, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::shell::{PaneMotion, SidebarToggle, SplitView, Toolbar};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Menu, MenuItem};

use halyard_core::json::Json;

use crate::app::{App, Ask, Link, Open, Screen};
use crate::panel::Tab;
use crate::theme::{self, Theme};
use crate::{composer, connect, icons, overlays, settings, side, sidebar, timeline};

/// The shortcut modifier as this system writes it.
pub fn keys(k: &str) -> String {
    if cfg!(target_os = "macos") { format!("⌘{}", k.replace("Shift+", "⇧")) } else { format!("Ctrl+{k}") }
}

/// A small button that is only its icon.
pub fn tool(t: &Theme, i: &'static rune::Icon, label: &str, key: &str) -> IconButton {
    let _ = (t, key);
    IconButton::new(i).variant(IconButtonVariant::GhostMuted).label(label)
}

pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    let t = theme::build(&s.config.prefs, cx.system_dark());
    let k = &t.k;
    let mut layer: Vec<El> = Vec::new();
    let body = if s.screen == Screen::Connect {
        connect::page(s, &t)
    } else {
        let (main, bar) = match s.screen {
            Screen::Settings => (settings::page(s, &t), Toolbar::new().title("Settings")),
            _ => (conversation(s, &t, cx.window_size().1, &mut layer), toolbar(s, &t, &mut layer)),
        };
        let mut split = SplitView::new(main)
            .sidebar(&s.sidebar, |s: &mut App| &mut s.sidebar, sidebar::view(s, &t, &mut layer))
            .toolbar(bar)
            .toolbar_in_panel()
            .titlebar_inset(cx.titlebar_inset())
            .sidebar_padding(8.0, 8.0)
            .sidebar_toggle(SidebarToggle::new().size(ControlSize::Large).past_lights(14.0).edge(12.0).gap(4.0).in_header())
            .pane_motion(PaneMotion::new().spring(rune::Spring::new(0.28, 0.0)))
            .reduced_motion(cx.is_reduced_motion());
        if s.screen == Screen::Threads {
            split = split.inspector(&s.inspector, |s: &mut App| &mut s.inspector, side::panel(s, &t));
        }
        split.build(k)
    };
    overlays::add(s, &t, &mut layer);
    rune_kit::root(body.fill(t.page), layer).on_window_focus(|s: &mut App, on, _: &mut Tx| s.window_focus(on))
}

fn toolbar(s: &App, t: &Theme, layer: &mut Vec<El>) -> Toolbar {
    let k = &t.k;
    let Some(thread) = &s.thread else { return Toolbar::new() };
    let id = thread.id.clone();
    let meta = s.meta();
    let title = if meta.s("title").is_empty() { "Untitled" } else { meta.s("title") };
    let project = s.shell.project_name(meta.s("projectId")).to_owned();
    let heading = row()
        .key("title")
        .role("button")
        .label("Rename thread")
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .px(6.0)
        .h(28.0)
        .radius(6.0)
        .hover(k.c.hover)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let id = id.clone();
            s.ask_text = rune::TextEdit::new(s.meta().s("title"));
            s.ask = Some(Ask::Rename { id });
            tx.focus("ask", false);
        })
        .child(text(title.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink())
        .child(text(project).font(t.small()).color(k.c.text_faint).truncate().shrink());
    let mut bar = Toolbar::new().leading(heading);
    if s.vcs.b("isRepo") {
        bar = bar.trailing(git_menu(s, t, layer));
    }
    let tool = |i, label: &str, key: &str, hint: &str| tool(t, i, label, key).help(format!("{label}  {}", keys(hint)));
    bar.trailing(tool(&icons::TERMINAL, "Terminal", "term", "J").pressed(s.term.open).on_press(|s: &mut App, tx: &mut Tx| s.toggle_terminal(tx)).build(k).key("tool-terminal"))
        .trailing(tool(&icons::PANEL, "Changes and files", "panel", "D").pressed(s.inspector.is_open()).on_press(|s: &mut App| s.toggle_panel()).build(k).key("tool-panel"))
}

/// What can be done with the thread's changes, the likeliest first.
fn git_menu(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let k = &t.k;
    let v = &s.vcs;
    let (changed, ahead, behind) = (v.b("hasWorkingTreeChanges"), v.n("aheadCount") as i64, v.n("behindCount") as i64);
    let pr = &v["pr"];
    let open_pr = !pr.s("url").is_empty();
    let (label, action): (&str, &'static str) = if s.panel.git_busy {
        ("Working…", "")
    } else if changed {
        ("Commit", "commit")
    } else if behind > 0 && ahead == 0 {
        ("Pull", "pull")
    } else if ahead > 0 || !v.b("hasUpstream") {
        ("Push", "push")
    } else if open_pr {
        ("Pull request", "open")
    } else {
        ("Git", "")
    };
    let act = move |s: &mut App, action: &'static str, tx: &mut Tx| match action {
        "" => s.show_menu(Open::Git),
        "open" => {
            let url = s.vcs["pr"].s("url").to_owned();
            s.open = None;
            if tx.open_url(&url).is_err() {
                s.toast("Could not open the browser", true);
            }
        }
        "pull" | "push" | "create_pr" => s.git(action, ""),
        action => {
            s.open = None;
            s.ask_text = rune::TextEdit::new("");
            s.ask = Some(Ask::Commit { action });
            tx.focus("ask", false);
        }
    };
    let main = Button::new(label).icon(&icons::COMMIT).variant(ButtonVariant::Ghost).control_size(ControlSize::Regular).on_press(move |s: &mut App, tx: &mut Tx| act(s, action, tx)).build(k).key("git-main");
    let more = tool(t, &icons::DOWN, "Git actions", "git").on_press(|s: &mut App| s.show_menu(Open::Git)).build(k).key("git-more");
    let mut menu = Menu::new("git-menu").trigger(row().center_y().child(main).child(more)).open(s.open == Some(Open::Git)).on_close(|s: &mut App| s.open = None);
    let mut add = |label: &str, action: &'static str, on: bool| {
        if on {
            let item = MenuItem::new(label).on_select_tx(move |s: &mut App, tx: &mut Tx| act(s, action, tx));
            menu = std::mem::replace(&mut menu, Menu::new("")).item(item);
        }
    };
    add("Commit…", "commit", changed);
    add("Commit and push…", "commit_push", changed);
    add("Commit, push and open a pull request…", "commit_push_pr", changed && !open_pr);
    add("Push", "push", !changed);
    add("Pull", "pull", behind > 0);
    add("Create pull request", "create_pr", !changed && !open_pr);
    add("Open pull request", "open", open_pr);
    menu.build(k, layer)
}

fn conversation(s: &App, t: &Theme, tall: f32, layer: &mut Vec<El>) -> El {
    // The toolbar, the composer and a little of the conversation always stay on screen.
    let spare = tall - 290.0;
    let drawer = s.term.height.min(spare).max(110.0);
    let room = if s.term.open { spare - drawer } else { spare };
    let mut page = col().key("conversation").w_full().h_full().min_h(0.0);
    if let Some(b) = connection_banner(s, t) {
        page = page.child(b);
    }
    if s.thread.is_some() {
        page = page.child(timeline::view(s, t)).child(composer::dock(s, t, room, layer));
        if s.term.open {
            page = page.child(side::terminal(s, t, drawer));
        }
        return page;
    }
    let k = &t.k;
    let project = s.shell.project_name(&s.fresh.project);
    let (head, sub) = if !s.shell.ready {
        (String::new(), "")
    } else if s.shell.projects.is_empty() {
        ("Add a project to begin".into(), "Point Halyard at a folder on the server.")
    } else {
        (format!("What should happen in {project}?"), "")
    };
    let mut hero = col().items_center().gap(8.0).pb(24.0).child(text(head).font(TextStyle::new(24.0, 600.0)).color(k.c.text_base));
    if !sub.is_empty() {
        hero = hero
            .child(text(sub).font(t.body()).color(k.c.text_muted))
            .child(Button::new("Add project").icon(&icons::PLUS).variant(ButtonVariant::Contrast).on_press(|s: &mut App, tx: &mut Tx| overlays::ask_project(s, tx)).build(k).key("add-first").mt(10.0));
    }
    page.child(col().grow(1.0).min_h(0.0).justify_center().w_full().child(hero).child(composer::dock(s, t, room, layer)).child(el().h(60.0)))
}

/// Says what is wrong with the connection, and nothing when it is fine.
fn connection_banner(s: &App, t: &Theme) -> Option<El> {
    let k = &t.k;
    let (words, detail, button) = match &s.link {
        Link::Online | Link::Off => return None,
        // The first moments of connecting are ordinary.
        Link::Connecting if !s.shell.ready => return None,
        Link::Connecting => ("Reconnecting…".to_owned(), String::new(), None),
        Link::Offline { why, until } => (format!("Disconnected. Trying again in {} s.", ((until - s.now) / 1000).max(0)), why.clone(), Some(("Try now", false))),
        Link::Blocked(why) => ("Could not connect.".into(), why.clone(), Some(("Pair again", true))),
    };
    let mut b = row()
        .key("connection")
        .role("status")
        .w_full()
        .px(16.0)
        .py(8.0)
        .gap(10.0)
        .center_y()
        .fill(k.c.warning.bg)
        .child(icon(&icons::ALERT, 15.0).color(k.c.warning.icon))
        .child(text(words).font(k.ty.ui_medium).color(k.c.warning.fg))
        .child(text(detail.clone()).font(t.small()).color(k.c.warning.fg).truncate().grow(1.0).min_w(0.0).help(detail));
    if let Some((label, pair)) = button {
        b = b.child(
            Button::new(label)
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut App| if pair { s.screen = Screen::Connect } else { s.retry() })
                .build(k)
                .key("connection-act"),
        );
    }
    Some(b)
}

pub fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if rune_kit::shell::is_sidebar_toggle(ev) {
        s.sidebar.toggle();
        return true;
    }
    if ev.key == Key::Escape {
        let had = s.palette.is_some() || s.open.is_some() || s.ask.is_some();
        (s.palette, s.open, s.ask) = (None, None, None);
        if had {
            tx.focus("composer", false);
        } else if s.screen == Screen::Settings {
            s.screen = Screen::Threads;
        } else {
            return false;
        }
        return true;
    }
    let Key::Command(c) = ev.key else { return false };
    if s.screen == Screen::Connect {
        return false;
    }
    match (c.to_ascii_lowercase(), ev.mods.shift) {
        ('k', false) => overlays::toggle_palette(s, tx),
        ('n', false) => s.new_thread(None, tx),
        ('j', false) => s.toggle_terminal(tx),
        ('d', false) => s.toggle_panel(),
        ('e', false) => s.show_panel(Tab::Files),
        ('f', false) => {
            s.sidebar.set_open(true);
            tx.focus("search", false);
        }
        (',', _) => s.screen = if s.screen == Screen::Settings { Screen::Threads } else { Screen::Settings },
        ('l', false) => tx.focus("composer", false),
        ('[' | '{', true) => s.step_thread(-1, tx),
        (']' | '}', true) => s.step_thread(1, tx),
        (n @ '1'..='9', false) => {
            if let Some(id) = s.order().get(n as usize - '1' as usize).cloned() {
                s.open_thread(&id, tx);
            }
        }
        _ => return false,
    }
    true
}
