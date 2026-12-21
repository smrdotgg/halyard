//! Where messages are written: the box, its pickers, and what the agent is waiting on above it.

use halyard_core::json::Json;
use halyard_core::store::Item;
use rune::{ClipboardContent, Color, El, FileDialogOptions, Key, KeyEvent, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Menu, MenuItem, Spinner, TextArea, TextInput};
use serde_json::{Value, json};

use crate::app::{App, Open};
use crate::draft::ACCESS;
use crate::icons;
use crate::theme::{Lift, Theme};
use crate::timeline::MEASURE;
use crate::view::tool;

/// The composer and what waits above it. `room` is the height that something the agent asks may
/// take before it scrolls.
pub fn dock(s: &App, t: &Theme, room: f32, layer: &mut Vec<El>) -> El {
    let mut c = col().w_full().max_w(MEASURE + 24.0).gap(8.0);
    let pending = s.thread.as_ref().and_then(|th| th.pending());
    if let Some(item) = pending {
        c = c.child(if item.kind() == "user_input_request" { question(s, t, item, room) } else { approval(t, item, room) });
    }
    if let Some(q) = queue(s, t) {
        c = c.child(q);
    }
    c = c.child(card(s, t, layer)).child(place(s, t, layer));
    row().key("composer-dock").w_full().justify_center().px(16.0).pb(10.0).child(c)
}

fn press(ev: &KeyEvent) -> bool {
    ev.key == Key::Enter
}

fn card(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let k = &t.k;
    let d = s.draft();
    let running = s.thread.as_ref().is_some_and(|th| th.active_run().is_some());
    let hint = if running { "Send a follow-up" } else { "Ask for anything, @ for files, / for commands" };
    let input = TextArea::new(&d.edit)
        .plain()
        .auto_grow(2, 14)
        .placeholder(hint)
        .label("Message")
        .width(None)
        .on_edit(|s: &mut App| &mut s.draft_mut().edit)
        .on_change(|s: &mut App, _: &mut Tx| s.draft_changed())
        .on_key(|s: &mut App, ev, tx| {
            if s.suggestion_key(ev, tx) {
                return true;
            }
            match ev.key {
                Key::Enter if ev.mods.shift || ev.mods.alt => {
                    s.draft_mut().edit.insert("\n");
                    true
                }
                _ if press(ev) => {
                    s.send(ev.mods.cmd || ev.mods.ctrl, tx);
                    true
                }
                _ => false,
            }
        })
        .on_input_paste(|s: &mut App, c: &ClipboardContent, _: &mut Tx| {
            if let Some(image) = c.image() {
                s.attach("Pasted image.png".into(), image.png().to_vec());
                return true;
            }
            if !c.files().is_empty() {
                s.attach_paths(c.files().to_vec());
                return true;
            }
            false
        })
        .build(k)
        .key("composer");
    let mut card = col()
        .key("composer-card")
        .w_full()
        .radius(16.0)
        .fill(if t.dark { t.raised } else { t.card })
        .border(1.0, k.c.border_base)
        .on_drop_files(|s: &mut App, files: &[std::path::PathBuf], _: &mut Tx| s.attach_paths(files.to_vec()));
    if d.editing.is_some() {
        card = card.child(
            row().px(14.0).pt(10.0).gap(8.0).center_y().child(text("Editing a queued message").font(k.ty.text_xsmall_medium).color(t.accent).grow(1.0)).child(
                Button::new("Cancel").variant(ButtonVariant::Ghost).control_size(ControlSize::Small).on_press(|s: &mut App| *s.draft_mut() = Default::default()).build(k).key("edit-cancel"),
            ),
        );
    }
    if !d.files.is_empty() {
        card = card.child(row().px(12.0).pt(10.0).gap(6.0).flex_wrap().children(d.files.iter().map(|f| {
            let id = f.id;
            let mark = if f.sent.is_null() { Spinner::new().size(12.0).build(k) } else { icon(&icons::CLIP, 12.0).color(k.c.icon_muted) };
            row().key(format!("file-{id}")).h(28.0).pl(9.0).pr(3.0).gap(6.0).center_y().radius(8.0).fill(k.c.hover).child(mark).child(text(f.name.clone()).font(t.small()).color(k.c.text_base).max_w(220.0).truncate()).child(
                IconButton::new(&icons::CLOSE).variant(IconButtonVariant::GhostMuted).control_size(ControlSize::Mini).label(format!("Remove {}", f.name)).on_press(move |s: &mut App| s.draft_mut().files.retain(|f| f.id != id)).build(k),
            )
        })));
    }
    card = card.child(el().w_full().px(14.0).pt(12.0).pb(4.0).child(input));

    let attach = tool(t, &icons::PLUS, "Attach files", "attach")
        .on_press(|_: &mut App, tx: &mut Tx| {
            tx.open_files(FileDialogOptions { title: "Attach files".into(), ..Default::default() }, |s: &mut App, picked, _| match picked {
                Ok(Some(paths)) => s.attach_paths(paths),
                Ok(None) => {}
                Err(e) => s.toast(format!("Could not open the file picker: {e}"), true),
            });
        })
        .build(k)
        .key("attach");
    let mut bar = row().w_full().px(8.0).pb(8.0).gap(2.0).center_y().child(attach).child(model_menu(s, t, layer));
    for o in s.options().iter().take(3) {
        bar = bar.child(option_menu(s, t, o, layer));
    }
    let plan = s.planning();
    let mut plan_button = Button::new("Plan").icon(&icons::LIST).variant(if plan { ButtonVariant::Neutral } else { ButtonVariant::GhostMuted }).control_size(ControlSize::Regular);
    plan_button = plan_button.on_press(move |s: &mut App| s.set_plan(!plan));
    bar = bar.child(plan_button.build(k).help(if plan { "Plans first. Press to let it build." } else { "Plan before changing anything" }).key("plan")).child(access_menu(s, t, layer)).child(el().grow(1.0));
    if let Some(c) = context(s, t) {
        bar = bar.child(c);
    }
    if running && d.empty() {
        bar = bar.child(round(t, &icons::STOP, "Stop", true).on_press(|s: &mut App| s.stop()).key("stop"));
    } else {
        let label = if !running { "Send" } else if s.queues(false) { "Queue" } else { "Steer" };
        bar = bar.child(round(t, &icons::SEND, label, s.can_send()).on_press(|s: &mut App, tx: &mut Tx| s.send(false, tx)).key("send"));
    }
    card = card.child(bar);
    if let Some(list) = suggestions(s, t) {
        layer.push(list);
    }
    card
}

fn round(t: &Theme, glyph: &'static rune::Icon, label: &str, on: bool) -> El {
    let (fill, ink) = if on { (t.accent, t.on_accent) } else { (t.k.c.hover, t.k.c.icon_faint) };
    row()
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .w(32.0)
        .h(32.0)
        .ml(6.0)
        .center()
        .radius(16.0)
        .fill(fill)
        .hover(Color::WHITE.alpha(0.12))
        .press(Color::BLACK.alpha(0.12))
        .child(icon(glyph, 16.0).color(ink))
}

/// How full the model's context is, once that matters.
fn context(s: &App, t: &Theme) -> Option<El> {
    let c = &s.thread.as_ref()?.context;
    let (used, most) = (c.n("usedTokens"), c.n("maxTokens"));
    let part = used / most;
    if !(most > 0.0 && part.is_finite()) {
        return None;
    }
    let ink = if part > 0.85 { t.k.c.warning.fg } else { t.k.c.text_faint };
    Some(text(format!("{:.0}%", part * 100.0)).font(t.small()).color(ink).px(4.0).help(format!("{:.0}k of {:.0}k tokens of context used", used / 1000.0, most / 1000.0)).key("context"))
}

fn picker(label: String, key: &str, open: Open, t: &Theme) -> El {
    Button::new(label).variant(ButtonVariant::GhostMuted).control_size(ControlSize::Regular).on_press(move |s: &mut App| s.show_menu(open.clone())).build(&t.k).key(key.to_owned())
}

fn model_menu(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let trigger = picker(s.model_name(s.model()), "model", Open::Models, t);
    let mut m = Menu::new("model-menu").trigger(trigger).open(s.open == Some(Open::Models)).min_width(240.0).on_close(|s: &mut App| s.open = None);
    if s.open == Some(Open::Models) {
        for p in s.usable() {
            let name = if p.s("displayName").is_empty() { p.s("driver") } else { p.s("displayName") };
            m = m.group_label(if p.s("status") == "ready" { name.to_owned() } else { format!("{name} (not ready)") });
            for model in p.list("models").iter().filter(|m| !m.b("isLegacy")) {
                let pick = json!({"instanceId": p["instanceId"], "model": model["slug"]});
                let now = s.model().s("instanceId") == p.s("instanceId") && s.model().s("model") == model.s("slug");
                m = m.item(MenuItem::new(model.s("name")).key(format!("{}:{}", p.s("instanceId"), model.s("slug"))).checked(now).on_select(move |s: &mut App| s.set_model(pick.clone())));
            }
        }
    }
    m.build(&t.k, layer)
}

fn option_menu(s: &App, t: &Theme, o: &Value, layer: &mut Vec<El>) -> El {
    let id = o.s("id").to_owned();
    let now = s.option_value(o);
    if o.s("type") == "boolean" {
        let on = now == Value::Bool(true);
        return Button::new(o.s("label"))
            .variant(if on { ButtonVariant::Neutral } else { ButtonVariant::GhostMuted })
            .control_size(ControlSize::Regular)
            .on_press({
                let id = id.clone();
                move |s: &mut App| s.set_option(&id, (!on).into())
            })
            .build(&t.k)
            .help(o.s("description").to_owned())
            .key(format!("option-{id}"));
    }
    let label = o.list("options").iter().find(|c| c["id"] == now).map_or(o.s("label"), |c| c.s("label"));
    let open = Open::Option(id.clone());
    let mut m = Menu::new(format!("option-menu-{id}")).trigger(picker(label.to_owned(), &format!("option-{id}"), open.clone(), t)).open(s.open.as_ref() == Some(&open)).group_label(o.s("label")).on_close(|s: &mut App| s.open = None);
    for c in o.list("options") {
        let (id, value) = (id.clone(), c["id"].clone());
        m = m.item(MenuItem::new(c.s("label")).checked(value == now).on_select(move |s: &mut App| s.set_option(&id, value.clone())));
    }
    m.build(&t.k, layer)
}

fn access_menu(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let now = s.runtime();
    let label = ACCESS.iter().find(|a| a.0 == now).map_or("Access", |a| a.1);
    let allowed = s.provider(s.model().s("instanceId")).map_or(&[][..], |p| p.list("supportedRuntimeModes"));
    let mut m = Menu::new("access-menu").trigger(picker(label.into(), "access", Open::Access, t)).open(s.open == Some(Open::Access)).min_width(260.0).on_close(|s: &mut App| s.open = None);
    for (mode, name, about) in ACCESS.iter().filter(|a| allowed.is_empty() || allowed.iter().any(|x| x == a.0)) {
        m = m.item(MenuItem::new(*name).description(*about).checked(*mode == now).on_select(move |s: &mut App| s.set_access(mode)));
    }
    m.build(&t.k, layer)
}

/// Under the box: the project and folder the work happens in, and its branch.
fn place(s: &App, t: &Theme, layer: &mut Vec<El>) -> El {
    let k = &t.k;
    let fresh = s.thread.is_none();
    let mut bar = row().w_full().h(28.0).px(6.0).gap(2.0).center_y();
    let small = |label: String, i, key: &str, open: Open| Button::new(label).icon(i).variant(ButtonVariant::GhostFaint).control_size(ControlSize::Small).on_press(move |s: &mut App| s.show_menu(open.clone())).build(k).key(key.to_owned());
    if fresh && !s.fresh.project.is_empty() {
        let mut m = Menu::new("place-project")
            .trigger(small(s.shell.project_name(&s.fresh.project).to_owned(), &icons::FOLDER, "place-project-open", Open::Attach))
            .open(s.open == Some(Open::Attach))
            .on_close(|s: &mut App| s.open = None);
        for (id, p) in &s.shell.projects {
            let pick = id.clone();
            m = m.item(MenuItem::new(p.s("title")).checked(*id == s.fresh.project).on_select(move |s: &mut App| {
                s.open = None;
                s.choose_project(&pick);
            }));
        }
        bar = bar.child(m.build(k, layer));
    }
    if s.vcs.b("isRepo") {
        let tree = if fresh { s.fresh.worktree } else { !s.meta().s("worktreePath").is_empty() };
        let label = if tree { "Worktree" } else { "Main checkout" };
        if fresh {
            let m = Menu::new("place-tree").trigger(small(label.into(), &icons::TREE, "place-tree-open", Open::Workspace)).open(s.open == Some(Open::Workspace)).min_width(260.0).on_close(|s: &mut App| s.open = None);
            let pick = |name: &str, about: &str, on: bool| {
                MenuItem::new(name).description(about).checked(tree == on).on_select(move |s: &mut App| {
                    s.fresh.worktree = on;
                    s.open = None;
                })
            };
            bar = bar.child(m.item(pick("Main checkout", "Works in the project's folder", false)).item(pick("New worktree", "Works in a copy on its own branch", true)).build(k, layer));
        } else {
            bar = bar.child(row().gap(5.0).px(8.0).center_y().child(icon(&icons::TREE, 13.0).color(k.c.icon_faint)).child(text(label).font(t.small()).color(k.c.text_faint)));
        }
        bar = bar.child(el().grow(1.0));
        let head = s.vcs.s("refName");
        let branch = if fresh && tree && !s.fresh.branch.is_empty() { &s.fresh.branch } else { head };
        let label = if branch.is_empty() { "Detached".into() } else if fresh && tree { format!("From {branch}") } else { branch.to_owned() };
        let trigger = Button::new(label)
            .icon(&icons::BRANCH)
            .variant(ButtonVariant::GhostFaint)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut App| {
                s.load_refs();
                s.show_menu(Open::Branches);
            })
            .build(k)
            .key("branch");
        let mut m = Menu::new("branch-menu").trigger(trigger).open(s.open == Some(Open::Branches)).max_width(380.0).on_close(|s: &mut App| s.open = None);
        if s.refs.is_empty() {
            m = m.group_label("Loading…");
        }
        for r in &s.refs {
            let name = r.s("name").to_owned();
            m = m.item(MenuItem::new(name.clone()).checked(name == branch).on_select(move |s: &mut App| s.switch_branch(&name)));
        }
        bar = bar.child(m.build(k, layer));
    }
    bar
}

fn suggestions(s: &App, t: &Theme) -> Option<El> {
    let k = &t.k;
    let g = s.suggestions()?;
    let from = g.active.saturating_sub(7);
    let list = g.items.iter().enumerate().skip(from).take(8).map(|(i, c)| {
        let mut line = row()
            .key(format!("suggest-{i}"))
            .role("option")
            .label(c.label.clone())
            .h(32.0)
            .px(10.0)
            .gap(10.0)
            .center_y()
            .radius(7.0)
            .hover(k.c.hover)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.choose_suggestion(i);
                tx.focus("composer", false);
            })
            .child(text(c.label.clone()).font(k.ty.text_small_medium).color(k.c.text_base))
            .child(text(c.detail.clone()).font(t.small()).color(k.c.text_faint).truncate().grow(1.0).min_w(0.0));
        if i == g.active {
            line = line.fill(t.selected);
        }
        line
    });
    Some(
        col()
            .key("suggestions")
            .role("listbox")
            .label("Suggestions")
            .above("composer-card", 6.0)
            .w(460.0)
            .padding(5.0)
            .radius(12.0)
            .fill(k.c.layer_01)
            .border(1.0, k.c.border_base)
        .lift(&k.elevation.floating)
            .children(list),
    )
}

fn queue(s: &App, t: &Theme) -> Option<El> {
    let k = &t.k;
    let thread = s.thread.as_ref()?;
    let waiting = thread.queued();
    if waiting.is_empty() {
        return None;
    }
    let active = thread.active_run().map(|r| r.s("id").to_owned());
    let id = thread.id.clone();
    let rows = waiting.into_iter().map(|(run, words)| {
        let small = |i, label: &str| IconButton::new(i).variant(IconButtonVariant::GhostMuted).control_size(ControlSize::Small).label(label);
        let (run, edit) = (run.to_owned(), words.to_owned());
        let mut line = row().key(format!("queued-{run}")).h(32.0).px(10.0).gap(4.0).center_y().child(icon(&icons::QUEUE, 14.0).color(k.c.icon_faint)).child(
            text(words.lines().next().unwrap_or("").to_owned()).font(k.ty.text_small).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0).px(6.0),
        );
        if let Some(target) = active.clone() {
            let (id, run) = (id.clone(), run.clone());
            line = line.child(small(&icons::STEER, "Send now").on_press(move |s: &mut App| s.command(&id, "queued-message.promote-to-steer", json!({"queuedRunId": run, "targetRunId": target}))).build(k).help("Send into the running turn").key(format!("steer-{edit}")));
        } else {
            let (id, run) = (id.clone(), run.clone());
            line = line.child(small(&icons::SEND, "Send now").on_press(move |s: &mut App| s.command(&id, "queued-run.start", json!({"runId": run}))).build(k).help("Send now"));
        }
        let (gone, again) = (run.clone(), run);
        let id = id.clone();
        line.child(small(&icons::PENCIL, "Edit").on_press(move |s: &mut App, tx: &mut Tx| s.edit_queued(&again, &edit, tx)).build(k).help("Edit"))
            .child(small(&icons::TRASH, "Remove").on_press(move |s: &mut App| s.command(&id, "queued-run.cancel", json!({"runId": gone}))).build(k).help("Remove"))
    });
    Some(col().key("queue").w_full().py(4.0).radius(12.0).border(1.0, t.line).children(rows))
}

fn approval(t: &Theme, item: &Item, room: f32) -> El {
    let k = &t.k;
    let r = &item.raw;
    let head = match r.s("requestKind") {
        "command" => "Run this command?",
        "file-read" => "Read this file?",
        "file-change" => "Make this change?",
        _ => "Allow this?",
    };
    let what = if r.s("prompt").is_empty() { r.s("title") } else { r.s("prompt") };
    let mut card = col()
        .key("approval")
        .role("group")
        .label(head)
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .radius(14.0)
        .fill(if t.dark { t.raised } else { t.card })
        .border(1.0, k.c.warning.border)
        .child(row().gap(8.0).center_y().child(icon(&icons::SHIELD, 16.0).color(k.c.warning.icon)).child(text(head).font(k.ty.ui_medium).color(k.c.text_base)));
    if !what.is_empty() {
        card = card.child(col().w_full().max_h((room - 110.0).clamp(36.0, 180.0)).px(12.0).py(9.0).radius(8.0).fill(k.c.hover).scroll(Default::default()).child(text(what.to_owned()).font(t.mono()).color(k.c.text_base).wrap_anywhere().selectable(true)));
    }
    if !r.s("reason").is_empty() {
        card = card.child(text(r.s("reason").to_owned()).font(k.ty.text_small).color(k.c.text_muted).wrap());
    }
    // The agent may word its own choices; otherwise the usual four.
    let own: Vec<(String, String, bool)> = r.list("options").iter().map(|o| (o.s("decision").into(), o.s("label").into(), false)).collect();
    let usual = [("decline", "Decline"), ("acceptForSession", "Allow for this session"), ("accept", "Allow once")];
    let choices = if own.is_empty() { usual.iter().map(|(d, l)| ((*d).into(), (*l).into(), *d == "accept")).collect() } else { own };
    card.child(row().gap(8.0).justify_end().flex_wrap().children(choices.into_iter().map(|(decision, label, main): (String, String, bool)| {
        let request = r.s("requestId").to_owned();
        let main = main || decision == "accept";
        let key = format!("decide-{decision}");
        Button::new(label).variant(if main { ButtonVariant::Contrast } else { ButtonVariant::Neutral }).on_press(move |s: &mut App| s.decide(&request, &decision)).build(k).key(key)
    })))
}

fn question(s: &App, t: &Theme, item: &Item, room: f32) -> El {
    let k = &t.k;
    let request = item.raw.s("requestId").to_owned();
    let mut card = col().key("question").role("group").label("The agent has a question").w_full().max_h(room.clamp(110.0, 460.0)).padding(14.0).gap(12.0).radius(14.0).fill(if t.dark { t.raised } else { t.card }).border(1.0, t.accent).scroll(Default::default());
    for q in item.raw.list("questions") {
        let id = q.s("id").to_owned();
        let many = q.b("multiSelect");
        let none = (std::collections::HashSet::new(), rune::TextEdit::new(""));
        let (picked, typed) = s.answers.get(&id).unwrap_or(&none);
        card = card.child(text(q.s("question").to_owned()).font(k.ty.ui_medium).color(k.c.text_base).wrap());
        card = card.child(col().w_full().gap(4.0).children(q.list("options").iter().map(|o| {
            let value = if o.s("value").is_empty() { o.s("label") } else { o.s("value") }.to_owned();
            let on = picked.contains(&value);
            let (id, key) = (id.clone(), format!("answer-{id}-{value}"));
            let mark = el().w(14.0).h(14.0).radius(if many { 4.0 } else { 7.0 }).border(if on { 5.0 } else { 1.5 }, if on { t.accent } else { k.c.icon_faint });
            let mut words = col().grow(1.0).min_w(0.0).child(text(o.s("label").to_owned()).font(k.ty.text_small_medium).color(k.c.text_base).wrap());
            if !o.s("description").is_empty() {
                words = words.child(text(o.s("description").to_owned()).font(t.small()).color(k.c.text_muted).wrap());
            }
            row()
                .key(key)
                .role(if many { "checkbox" } else { "radio" })
                .label(o.s("label"))
                .checked(on)
                .focusable(true)
                .w_full()
                .px(10.0)
                .py(7.0)
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .fill(if on { t.selected } else { k.c.hover })
                .on_press(move |s: &mut App| {
                    let (picked, _) = s.answers.entry(id.clone()).or_insert_with(|| (Default::default(), rune::TextEdit::new("")));
                    if !picked.remove(&value) {
                        if !many {
                            picked.clear();
                        }
                        picked.insert(value.clone());
                    }
                })
                .child(mark)
                .child(words)
        })));
        if q.get("allowCustomAnswer").and_then(Value::as_bool).unwrap_or(true) {
            let (own, send) = (id.clone(), request.clone());
            card = card.child(
                TextInput::new(typed)
                    .placeholder("Something else")
                    .label("Your own answer")
                    .width(None)
                    .on_edit(move |s: &mut App| &mut s.answers.entry(own.clone()).or_insert_with(|| (Default::default(), rune::TextEdit::new(""))).1)
                    .on_submit(move |s: &mut App, _: &mut Tx| s.answer(&send))
                    .build(k)
                    .key(format!("own-{id}")),
            );
        }
    }
    let skip = request.clone();
    card.child(
        row()
            .gap(8.0)
            .justify_end()
            .child(Button::new("Skip").variant(ButtonVariant::Ghost).on_press(move |s: &mut App| s.dismiss_question(&skip)).build(k).key("question-skip"))
            .child(Button::new("Answer").variant(ButtonVariant::Contrast).on_press(move |s: &mut App| s.answer(&request)).build(k).key("question-answer")),
    )
}
