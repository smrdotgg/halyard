//! Settings: how Halyard looks, its servers, the agents on this one, and archived threads.

use halyard_core::json::Json;
use rune::{El, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{Button, ControlSize, ScrollBar, SegmentedControl, Switch};
use serde_json::{Value, json};

use crate::app::{App, Ask, Screen};
use crate::icons;
use crate::theme::{self, Theme};
use crate::view::keys;

fn section(t: &Theme, title: &str, rows: Vec<El>) -> El {
    let k = &t.k;
    let mut card = col().w_full().radius(12.0).border(1.0, t.line);
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            card = card.child(el().h(1.0).w_full().fill(t.line));
        }
        card = card.child(r.px(16.0).py(11.0));
    }
    col().w_full().gap(8.0).child(text(title.to_owned()).font(k.ty.text_small_medium).color(k.c.text_muted)).child(card)
}

fn line(t: &Theme, title: &str, about: &str, control: El) -> El {
    let k = &t.k;
    let mut words = col().grow(1.0).min_w(0.0).gap(1.0).child(text(title.to_owned()).font(k.ty.text_small_medium).color(k.c.text_base).truncate());
    if !about.is_empty() {
        words = words.child(text(about.to_owned()).font(t.small()).color(k.c.text_muted).truncate());
    }
    row().w_full().min_h(48.0).gap(12.0).center_y().child(words).child(control)
}

fn choice(s: &App, t: &Theme, pref: &'static str, all: &'static [(&'static str, &'static str)]) -> El {
    let now = s.config.prefs.s(pref);
    let at = all.iter().position(|(v, _)| *v == now).or(Some(0));
    let labels: Vec<&str> = all.iter().map(|(_, l)| *l).collect();
    SegmentedControl::new(&labels, at).label(pref).on_pick(move |s: &mut App, i, _: &mut Tx| s.set_pref(pref, all[i].0)).build(&t.k).key(format!("pref-{pref}"))
}

pub fn page(s: &App, t: &Theme) -> El {
    let k = &t.k;
    let accents = row().gap(8.0).children(theme::ACCENTS.iter().map(|(name, _, _)| {
        let on = s.config.prefs.s("accent") == *name || (s.config.prefs.s("accent").is_empty() && *name == theme::ACCENTS[0].0);
        let c = theme::accent(name, t.dark);
        el().key(format!("accent-{name}")).role("radio").label(*name).checked(on).focusable(true).help(*name).w(22.0).h(22.0).radius(11.0).fill(c).border(if on { 3.0 } else { 0.0 }, if on { k.c.text_base } else { c }).on_press(move |s: &mut App| s.set_pref("accent", *name))
    }));
    let look = section(
        t,
        "Appearance",
        vec![
            line(t, "Theme", "", choice(s, t, "theme", &[("", "System"), ("light", "Light"), ("dark", "Dark")])),
            line(t, "Accent", "", accents),
            line(t, "Notify when the window is away", "", choice(s, t, "notify", &[("", "On"), ("off", "Off")])),
            line(t, "While an agent works, send to", "", choice(s, t, "followUp", &[("", "This turn"), ("queue", "Next turn")])),
            line(t, "Conversation text", "", choice(s, t, "text", &[("small", "Small"), ("", "Regular"), ("large", "Large")])),
        ],
    );
    let button = |label: &str| Button::new(label).control_size(ControlSize::Small);
    let mut servers: Vec<El> = s
        .config
        .servers
        .iter()
        .map(|x| {
            let here = s.server.as_ref().is_some_and(|y| y.id == x.id);
            let (pick, id, name) = (x.clone(), x.id.clone(), x.name.clone());
            let mut acts = row().gap(6.0);
            if !here {
                acts = acts.child(button("Switch").on_press(move |s: &mut App| s.connect(pick.clone())).build(k).key(format!("switch-{id}")));
            }
            acts = acts.child(button("Remove").on_press(move |s: &mut App| s.ask = Some(Ask::Forget { id: id.clone(), name: name.clone() })).build(k).key(format!("forget-{}", x.id)));
            line(t, &x.name, &if x.ssh.is_empty() { x.base.clone() } else { format!("SSH to {}", x.ssh) }, acts)
        })
        .collect();
    servers.push(row().child(button("Add a server").icon(&icons::PLUS).on_press(|s: &mut App| s.screen = Screen::Connect).build(k).key("add-server")));

    let agents: Vec<El> = s
        .providers
        .iter()
        .map(|p| {
            let name = if p.s("displayName").is_empty() { p.s("driver") } else { p.s("displayName") };
            let state = match (p.b("enabled"), p.b("installed"), p.s("status")) {
                (false, _, _) => "Off".to_owned(),
                (_, false, _) => "Not installed on the server".into(),
                (_, _, "ready") => format!("Ready{}", if p.s("version").is_empty() { String::new() } else { format!(", version {}", p.s("version")) }),
                _ if !p.s("message").is_empty() => p.s("message").into(),
                (_, _, other) => other.into(),
            };
            let (id, on) = (p.s("instanceId").to_owned(), p.b("enabled"));
            // Only agents the server's settings name can be switched from here.
            let known = s.settings["providerInstances"].has(&id);
            let control = if known { Switch::new(on).label(name).hide_label().on_toggle(move |s: &mut App| toggle_agent(s, &id, !on)).build(k).key(format!("agent-{}", p.s("instanceId"))) } else { el() };
            line(t, name, &state, control)
        })
        .collect();

    let archived: Vec<El> = match &s.archived {
        None => vec![row().child(button("Show archived threads").on_press(|s: &mut App| s.load_archived()).build(k).key("load-archived"))],
        Some(all) if all.is_empty() => vec![text("Nothing is archived").font(k.ty.text_small).color(k.c.text_faint)],
        Some(all) => all
            .iter()
            .take(200)
            .map(|x| {
                let id = x.s("id").to_owned();
                let key = format!("unarchive-{id}");
                line(t, x.s("title"), s.shell.project_name(x.s("projectId")), button("Restore").on_press(move |s: &mut App| restore(s, &id)).build(k).key(key))
            })
            .collect(),
    };

    let mut c = col().w_full().max_w(680.0).gap(28.0).py(28.0).child(look).child(section(t, "Servers", servers));
    if !agents.is_empty() {
        c = c.child(section(t, "Agents on this server", agents));
    }
    if s.online() {
        c = c.child(section(t, "Archive", archived));
    }
    c = c.child(section(t, "Keys", KEYS.iter().map(|(k2, what)| row().h(24.0).center_y().child(text(*what).font(k.ty.text_small).color(k.c.text_base).grow(1.0)).child(text(keys(k2)).font(t.small()).color(k.c.text_muted))).collect()));
    let about = col()
        .gap(4.0)
        .child(row().gap(8.0).center_y().child(icon(&icons::HALYARD, 18.0).color(t.accent)).child(text(format!("Halyard {}", env!("CARGO_PKG_VERSION"))).font(TextStyle::new(14.0, 600.0)).color(k.c.text_base)))
        .child(text("An unofficial client for T3 Code servers. Not affiliated with or endorsed by T3 Tools, Inc.").font(t.small()).color(k.c.text_muted).wrap());
    col().key("settings-page").w_full().h_full().min_h(0.0).items_center().px(24.0).scroll(ScrollSpec { stick_bottom: false }).child(c.child(about)).scroll_bar(k)
}

const KEYS: [(&str, &str); 10] = [
    ("K", "Find a thread or command"),
    ("N", "New thread"),
    ("1 to 9", "Open a thread by its place"),
    ("Shift+[ and ]", "Previous and next thread"),
    ("F", "Search threads"),
    ("L", "Write a message"),
    ("D", "Changes and files"),
    ("E", "Files"),
    ("J", "Terminal"),
    ("Enter", "Send into the running turn"),
];

fn toggle_agent(s: &mut App, id: &str, on: bool) {
    let mut instance = s.settings["providerInstances"][id].clone();
    instance["enabled"] = on.into();
    let patch: Value = json!({"patch": {"providerInstances": {id: instance}}});
    s.call("server.updateSettings", patch, |s, r, _| {
        if let Err(e) = r {
            s.toast(e, true);
        }
    });
}

fn restore(s: &mut App, id: &str) {
    let gone = id.to_owned();
    s.command_then(id, "thread.unarchive", json!({}), move |s, ok, _| {
        if let Some(all) = s.archived.as_mut().filter(|_| ok) {
            all.retain(|x| x.s("id") != gone);
        }
    });
}
