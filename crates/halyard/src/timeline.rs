//! The conversation: what was said, what was done, and what is happening now.

use std::borrow::Cow;
use std::rc::Rc;

use halyard_core::json::Json;
use halyard_core::store::Item;
use halyard_core::time;
use rune::{El, GrowthSpec, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::markdown::Markdown;
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, ScrollBar, Spinner};
use serde_json::Value;

use crate::app::{App, Ask};
use crate::icons;
use crate::panel::Scope;
use crate::rows::{Kind, RowSpec};
use crate::theme::Theme;

/// The widest a line of the conversation runs.
pub const MEASURE: f32 = 760.0;

pub fn view(s: &App, t: &Theme) -> El {
    let k = &t.k;
    let shell = col().key("timeline-area").w_full().grow(1.0).min_h(40.0);
    let thread = s.thread.as_ref().expect("a thread is open");
    if !thread.loaded {
        let inside = if thread.error.is_empty() { Spinner::new().size(18.0).build(k) } else { text(thread.error.clone()).font(t.body()).color(k.c.text_muted) };
        return shell.child(col().grow(1.0).center().child(inside));
    }
    let theme = Rc::new(t.clone());
    let rows = col()
        .key("timeline-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.rows.len(),
            90.0,
            |s: &App, i| Cow::Borrowed(s.rows.get(i).map_or("", |r| r.key.as_str())),
            move |s: &App, i| {
                let Some(spec) = s.rows.get(i) else { return el() };
                let live = matches!(spec.kind, Kind::Working { .. });
                let version = (spec.version, theme.id, if live { s.now / 1000 } else { 0 }, s.panel.scope == Scope::Uncommitted);
                rune::memo(spec.key.clone(), version, || {
                    let gap = if matches!(spec.kind, Kind::User(_)) { 14.0 } else { 6.0 };
                    row().w_full().justify_center().px(24.0).pt(gap).pb(gap).child(col().w_full().max_w(MEASURE).child(draw(s, &theme, spec)))
                })
            },
        );
    let list = col()
        .key("timeline")
        .role("log")
        .label("Conversation")
        .w_full()
        .h_full()
        .pt(16.0)
        .pb(12.0)
        .selection_group(true)
        .child(rows)
        .scroll(ScrollSpec { stick_bottom: true })
        .on_far_from_bottom(80.0, |s: &mut App, far| s.away = far)
        .on_near_top(400.0, |s: &mut App, near| {
            if near {
                s.load_older();
            }
        });
    let mut shell = shell.child(list.scroll_bar(k));
    if s.away {
        shell = shell.child(
            row().pin(Some(0.0), None, Some(0.0), Some(10.0)).justify_center().child(
                Button::new("Latest").icon(&icons::ARROW_DOWN).control_size(ControlSize::Regular).on_press(|_: &mut App, tx: &mut Tx| tx.scroll_to_bottom("timeline")).build(k).key("latest").radius(14.0),
            ),
        );
    }
    shell
}

fn draw(s: &App, t: &Theme, spec: &RowSpec) -> El {
    let thread = s.thread.as_ref().expect("a thread is open");
    let item = |i: usize| &thread.items[i];
    match &spec.kind {
        Kind::Older => row().justify_center().py(6.0).child(if thread.loading_history {
            Spinner::new().size(14.0).build(&t.k)
        } else {
            Button::new("Show earlier").variant(ButtonVariant::GhostMuted).on_press(|s: &mut App| s.load_older()).build(&t.k).key("older-load")
        }),
        Kind::User(i) => user(s, t, item(*i)),
        Kind::Reply(i) => reply(t, item(*i)),
        Kind::Work { steps, hidden } => work(s, t, &spec.key, &steps.iter().map(|&i| item(i)).collect::<Vec<_>>(), *hidden),
        Kind::Fold { open, steps, took, stopped } => fold(t, &spec.key, *open, *steps, *took, *stopped),
        Kind::Plan(i) => plan(s, t, item(*i)),
        Kind::Todo(i) => todo(t, item(*i).raw.list("steps")),
        Kind::Files(i) => files(t, thread, item(*i)),
        Kind::Notice(i) => notice(t, item(*i)),
        Kind::Settled(i) => settled(t, thread, item(*i)),
        Kind::Working { since } => row()
            .gap(8.0)
            .center_y()
            .child(Spinner::new().size(14.0).color(t.accent).essential(true).build(&t.k))
            .child(text(format!("Working for {}", time::took((s.now - since).max(0)))).font(t.small()).color(t.k.c.text_muted)),
    }
}

/// Opens a link from the conversation: a web page in the browser, a path in the panel.
pub fn follow(s: &mut App, to: &str, tx: &mut Tx) {
    if to.starts_with("http://") || to.starts_with("https://") || to.starts_with("mailto:") {
        if tx.open_url(to).is_err() {
            s.toast("Could not open the link", true);
        }
        return;
    }
    let path = to.trim_start_matches("file://");
    let path = path.split_once('#').map_or(path, |(p, _)| p);
    // `src/app.ts:12` names a line.
    let path = path.rsplit_once(':').filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit())).map_or(path, |(p, _)| p);
    s.open_file(path);
}

pub fn prose(t: &Theme, key: String, src: &str, streaming: bool) -> El {
    Markdown::new(src).key(key).selectable(true).streaming(streaming).wrap_code(true).on_link_tx(|s: &mut App, to: &str, tx: &mut Tx| follow(s, to, tx)).build(&sized(t))
}

/// The kit with its reading text at the size picked in Settings.
fn sized(t: &Theme) -> rune_kit::Kit {
    let mut k = t.k.clone();
    k.ty.body = t.body();
    k.ty.mono = t.mono();
    k
}

fn copy_button(t: &Theme, id: &str) -> El {
    let id = id.to_owned();
    let key = format!("copy-{id}");
    IconButton::new(&icons::COPY)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Copy")
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let found = s.thread.as_ref().and_then(|t| t.items.iter().find(|i| i.id() == id)).map(|i| if i.kind() == "proposed_plan" { i.raw.s("markdown") } else { i.raw.s("text") }.to_owned());
            if let Some(text) = found {
                tx.copy(text);
                s.toast("Copied", false);
            }
        })
        .build(&t.k)
        .key(key)
}

fn user(s: &App, t: &Theme, item: &Item) -> El {
    let k = &t.k;
    let mut bubble = col().max_w(620.0).px(14.0).py(10.0).gap(8.0).radius(14.0).fill(t.bubble);
    let words = item.raw.s("text");
    if !words.is_empty() {
        bubble = bubble.child(text(words.to_owned()).font(t.body()).color(k.c.text_base).wrap_anywhere().selectable(true));
    }
    let files = item.raw.list("attachments");
    if !files.is_empty() {
        bubble = bubble.child(row().gap(6.0).flex_wrap().children(files.iter().map(|f| {
            row().gap(6.0).center_y().px(8.0).h(26.0).radius(7.0).fill(t.card).child(icon(&icons::CLIP, 12.0).color(k.c.icon_muted)).child(text(f.s("name").to_owned()).font(t.small()).color(k.c.text_muted))
        })));
    }
    let mut under = row().gap(4.0).justify_end().center_y().h(24.0).group_opacity(0.0, 1.0);
    let at = time::parse(item.raw.s("startedAt")).unwrap_or(0);
    under = under.child(text(time::ago(at, s.now)).font(t.small()).color(k.c.text_faint)).child(copy_button(t, item.id()));
    // The checkpoint taken before this message is where going back to it lands.
    let before = s.thread.as_ref().and_then(|th| {
        let run = th.runs.get(item.raw.s("runId"))?.n("ordinal") as i64;
        th.checkpoints.values().find(|c| c.s("status") == "ready" && c.n("ordinalWithinScope") as i64 == run - 1)
    });
    if let Some(c) = before.filter(|_| s.thread.as_ref().is_some_and(|th| th.active_run().is_none())) {
        let (scope, checkpoint) = (c.s("scopeId").to_owned(), c.s("id").to_owned());
        under = under.child(
            IconButton::new(&icons::UNDO)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label("Go back to before this message")
                .on_press(move |s: &mut App| s.ask = Some(Ask::Rollback { scope: scope.clone(), checkpoint: checkpoint.clone() }))
                .build(k)
                .help("Go back to before this message")
                .key(format!("rollback-{}", item.id())),
        );
    }
    col().w_full().items_end().gap(2.0).hover_group().child(bubble).child(under)
}

fn reply(t: &Theme, item: &Item) -> El {
    let streaming = item.raw.b("streaming");
    let mut c = col().w_full().gap(2.0).hover_group().child(prose(t, format!("md-{}", item.id()), item.raw.s("text"), streaming));
    if !streaming {
        c = c.child(row().h(24.0).ml(-6.0).group_opacity(0.0, 1.0).child(copy_button(t, item.id())));
    }
    c
}

fn fold(t: &Theme, key: &str, open: bool, steps: usize, took: i64, stopped: bool) -> El {
    let k = &t.k;
    let me = key.to_owned();
    let words = if took > 0 { format!("{} {}", if stopped { "Stopped after" } else { "Worked for" }, time::took(took)) } else { "Worked".into() };
    row()
        .key(format!("press-{key}"))
        .role("button")
        .label(words.clone())
        .expanded(open)
        .focusable(true)
        .w_full()
        .h(28.0)
        .gap(8.0)
        .center_y()
        .on_press(move |s: &mut App| s.toggle_row(&me))
        .child(text(words).font(k.ty.text_xsmall_medium).color(k.c.text_muted))
        .child(text(if steps == 1 { "1 step".into() } else { format!("{steps} steps") }).font(t.small()).color(k.c.text_faint))
        .child(icon(if open { &icons::DOWN } else { &icons::RIGHT }, 12.0).color(k.c.icon_faint))
        .child(el().h(1.0).grow(1.0).fill(t.line))
}

/// What a step did: its icon, the verb, and what it was done to.
fn describe(item: &Item) -> (&'static rune::Icon, String, String) {
    let r = &item.raw;
    let title = r.s("title").to_owned();
    let one = |s: &str| s.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_owned();
    match item.kind() {
        "command_execution" => {
            let said = if r.s("description").is_empty() { title } else { r.s("description").into() };
            (&icons::TERMINAL, if said.is_empty() || said == r.s("input") { "Ran".into() } else { said }, one(r.s("input")))
        }
        "file_change" => {
            let verb = match r.s("operation") {
                "create" | "add" | "write" => "Created",
                "delete" | "remove" => "Deleted",
                "move" | "rename" => "Moved",
                _ => "Edited",
            };
            (&icons::PENCIL, verb.into(), r.s("fileName").into())
        }
        "file_search" => (&icons::SEARCH, "Searched files".into(), r.s("pattern").into()),
        "web_search" => (&icons::GLOBE, "Searched the web".into(), r.list("patterns").iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")),
        "reasoning" => (&icons::THOUGHT, if r.b("streaming") { "Thinking".into() } else { "Thought".into() }, one(r.s("text")).replace("**", "")),
        "subagent" => (&icons::AGENT, if title.is_empty() { "Subagent".into() } else { title }, one(r.s("prompt"))),
        _ => {
            let name = if title.is_empty() { r.s("toolName").to_owned() } else { title };
            let input = &r["input"];
            let hint = ["path", "file_path", "query", "url", "command", "pattern"].iter().map(|k| input.s(k)).find(|v| !v.is_empty()).unwrap_or("");
            (&icons::WRENCH, if name.is_empty() { "Used a tool".into() } else { name }, one(hint))
        }
    }
}

fn work(s: &App, t: &Theme, key: &str, steps: &[&Item], hidden: usize) -> El {
    let k = &t.k;
    let mut list = col().w_full().gap(1.0);
    if hidden > 0 {
        let me = key.to_owned();
        list = list.child(row().child(Button::new(format!("{hidden} earlier")).variant(ButtonVariant::GhostFaint).control_size(ControlSize::Small).on_press(move |s: &mut App| s.toggle_row(&me)).build(k).key(format!("more-{key}"))));
    }
    list.children(steps[hidden..].iter().map(|i| step(s, t, i)))
}

fn step(s: &App, t: &Theme, item: &Item) -> El {
    let k = &t.k;
    let id = item.id().to_owned();
    let open = s.expanded.contains(&id);
    let r = &item.raw;
    let (glyph, verb, what) = describe(item);
    let failed = r.s("status") == "failed" || r.b("outputIndicatesFailure") || (r.has("exitCode") && r.n("exitCode") != 0.0);
    let busy = matches!(r.s("status"), "running" | "pending" | "in_progress");
    let ink = if failed { k.c.danger.fg } else { k.c.text_muted };
    let mark = if busy { Spinner::new().size(13.0).build(k) } else { icon(glyph, 14.0).color(if failed { k.c.danger.icon } else { k.c.icon_faint }) };
    let mut line = row()
        .key(format!("step-{id}"))
        .role("button")
        .label(format!("{verb} {what}"))
        .expanded(open)
        .focusable(true)
        .w_full()
        .min_h(26.0)
        .px(6.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .hover(k.c.hover)
        .child(mark)
        .child(text(verb).font(t.small()).color(ink))
        .child(text(what).font(TextStyle { size: 12.0, line_height: 16.0, ..t.mono() }).color(k.c.text_faint).truncate().grow(1.0).min_w(0.0));
    let press = id.clone();
    line = line.on_press(move |s: &mut App| s.toggle_row(&press));
    if r.n("additions") + r.n("deletions") > 0.0 {
        line = line.child(counts(t, r.n("additions"), r.n("deletions")));
    }
    if !open {
        return line;
    }
    let full = s.details.get(&id).unwrap_or(r);
    col().w_full().child(line).child(col().w_full().pl(28.0).pt(2.0).pb(8.0).gap(8.0).child(detail(t, &id, item.kind(), full)))
}

pub fn counts(t: &Theme, added: f64, removed: f64) -> El {
    let c = &t.k.c;
    let part = |sign: &str, n: f64, ink| (n > 0.0).then(|| text(format!("{sign}{n}")).font(t.small()).color(ink));
    row().gap(5.0).children(part("+", added, c.success.fg)).children(part("−", removed, c.danger.fg))
}

/// The text of a tool's input or output, whatever shape it came in.
fn plain(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => serde_json::to_string_pretty(v).unwrap_or_default(),
    }
}

fn block(t: &Theme, words: &str) -> El {
    const MOST: usize = 24_000;
    let words = words.trim_end();
    // The end of a long output is where the result is.
    let cut = words.len().saturating_sub(MOST);
    let cut = (cut..words.len()).find(|&i| words.is_char_boundary(i)).unwrap_or(0);
    let shown = if cut > 0 { format!("…\n{}", &words[cut..]) } else { words.to_owned() };
    col()
        .w_full()
        .max_h(320.0)
        .px(12.0)
        .py(9.0)
        .radius(8.0)
        .fill(t.raised)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(text(shown).font(t.mono()).color(t.k.c.text_muted).wrap_anywhere().selectable(true))
        .scroll_bar(&t.k)
}

fn detail(t: &Theme, id: &str, kind: &str, r: &Value) -> El {
    let mut c = col().w_full().gap(6.0);
    match kind {
        "command_execution" => {
            let out = r.s("output");
            c = c.child(block(t, &format!("$ {}{}{}", r.s("input"), if out.is_empty() { "" } else { "\n\n" }, out)));
        }
        "file_change" => {
            let mut patch = r.s("diffStr").to_owned();
            if patch.is_empty() {
                patch = r.list("changes").iter().map(|c| c.s("diffStr")).collect::<Vec<_>>().join("\n");
            }
            if patch.is_empty() && (r.has("oldStr") || r.has("newStr")) {
                let mark = |sign: &str, s: &str| s.lines().map(|l| format!("{sign}{l}\n")).collect::<String>();
                patch = mark("-", r.s("oldStr")) + &mark("+", r.s("newStr"));
            }
            c = c.child(if patch.is_empty() { block(t, r.s("fileName")) } else { prose(t, format!("patch-{id}"), &format!("~~~~diff\n{}\n~~~~", patch.trim_end()), false) });
        }
        "reasoning" => c = c.child(prose(t, format!("why-{id}"), r.s("text"), r.b("streaming"))),
        "file_search" | "web_search" => {
            let lines: Vec<String> = r.list("results").iter().take(60).map(|x| [x.s("fileName"), x.s("path"), x.s("title"), x.s("url")].into_iter().find(|v| !v.is_empty()).map_or_else(|| plain(x), str::to_owned)).collect();
            c = c.child(block(t, &if lines.is_empty() { "No results".to_owned() } else { lines.join("\n") }));
        }
        "subagent" => {
            c = c.child(block(t, r.s("prompt")));
            if !r.s("result").is_empty() {
                c = c.child(prose(t, format!("sub-{id}"), r.s("result"), false));
            }
            let child = r.s("childThreadId").to_owned();
            if !child.is_empty() {
                c = c.child(row().child(Button::new("Open its thread").control_size(ControlSize::Small).on_press(move |s: &mut App, tx: &mut Tx| s.open_thread(&child, tx)).build(&t.k).key(format!("child-{id}"))));
            }
        }
        _ => {
            for part in [plain(&r["input"]), plain(&r["output"])] {
                if !part.is_empty() && part != "{}" {
                    c = c.child(block(t, &part));
                }
            }
        }
    }
    c
}

fn plan(s: &App, t: &Theme, item: &Item) -> El {
    let k = &t.k;
    let latest = s.thread.as_ref().and_then(|th| th.items.iter().rev().find(|i| i.kind() == "proposed_plan")).is_some_and(|i| i.id() == item.id());
    let idle = s.thread.as_ref().is_some_and(|th| th.active_run().is_none());
    let mut card = col()
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .radius(12.0)
        .border(1.0, t.line)
        .child(row().gap(8.0).center_y().child(icon(&icons::LIST, 15.0).color(t.accent)).child(text("Plan").font(k.ty.ui_medium).color(k.c.text_base).grow(1.0)).child(copy_button(t, item.id())))
        .child(prose(t, format!("plan-{}", item.id()), item.raw.s("markdown"), item.raw.b("streaming")));
    if latest && idle && s.planning() {
        card = card.child(
            row().gap(8.0).justify_end().child(
                Button::new("Build it")
                    .variant(ButtonVariant::Contrast)
                    .on_press(|s: &mut App, tx: &mut Tx| {
                        s.set_plan(false);
                        s.draft_mut().edit = rune::TextEdit::new("Go ahead with this plan.");
                        s.send(false, tx);
                    })
                    .build(k)
                    .key("build-plan"),
            ),
        );
    }
    card
}

pub fn todo(t: &Theme, steps: &[Value]) -> El {
    let k = &t.k;
    let done = steps.iter().filter(|x| x.s("status") == "completed").count();
    let line = |x: &Value| {
        let (mark, ink) = match x.s("status") {
            "completed" => (icon(&icons::CHECK, 13.0).color(k.c.success.icon), k.c.text_faint),
            "running" | "in_progress" => (Spinner::new().size(12.0).color(t.accent).build(k), k.c.text_base),
            _ => (el().w(9.0).h(9.0).radius(4.5).border(1.5, k.c.icon_faint), k.c.text_muted),
        };
        row().gap(9.0).items_start().child(row().w(14.0).h(20.0).center().child(mark)).child(text(x.s("text").to_owned()).font(k.ty.text_small).color(ink).wrap().grow(1.0).min_w(0.0))
    };
    col()
        .w_full()
        .padding(14.0)
        .gap(6.0)
        .radius(12.0)
        .border(1.0, t.line)
        .child(row().gap(8.0).child(text("Steps").font(k.ty.text_xsmall_medium).color(k.c.text_muted)).child(text(format!("{done} of {}", steps.len())).font(t.small()).color(k.c.text_faint)))
        .children(steps.iter().map(line))
}

fn files(t: &Theme, thread: &halyard_core::store::Thread, item: &Item) -> El {
    let k = &t.k;
    let files = item.raw.list("files");
    let sum = |key: &str| if item.raw.has("filesTotal") { item.raw["filesTotal"].n(key) } else { files.iter().map(|f| f.n(key)).sum() };
    let n = if item.raw.has("filesTotal") { item.raw["filesTotal"].n("count") as usize } else { files.len() };
    let turn = thread.checkpoints.get(item.raw.s("checkpointId")).map_or(0, |c| c.n("appRunOrdinal") as i64);
    let view = Button::new("View changes").control_size(ControlSize::Small).on_press(move |s: &mut App| s.show_scope(if turn > 0 { Scope::Turn(turn) } else { Scope::Thread })).build(k).key(format!("view-{}", item.id()));
    let mut card = col().w_full().px(14.0).py(10.0).gap(4.0).radius(12.0).border(1.0, t.line).child(
        row()
            .gap(8.0)
            .center_y()
            .h(26.0)
            .child(text(if n == 1 { "1 file changed".into() } else { format!("{n} files changed") }).font(k.ty.text_small_medium).color(k.c.text_base))
            .child(counts(t, sum("additions"), sum("deletions")))
            .child(el().grow(1.0))
            .child(view),
    );
    card = card.children(files.iter().take(8).map(|f| {
        let (dir, name) = f.s("path").rsplit_once('/').unwrap_or(("", f.s("path")));
        row()
            .gap(8.0)
            .center_y()
            .h(22.0)
            .child(text(name.to_owned()).font(k.ty.text_small).color(k.c.text_muted))
            .child(text(dir.to_owned()).font(t.small()).color(k.c.text_faint).truncate().grow(1.0).min_w(0.0))
            .child(counts(t, f.n("additions"), f.n("deletions")))
    }));
    if n > 8 {
        card = card.child(text(format!("and {} more", n - 8)).font(t.small()).color(k.c.text_faint));
    }
    card
}

fn notice(t: &Theme, item: &Item) -> El {
    let k = &t.k;
    let r = &item.raw;
    let quiet = |words: String| {
        row().w_full().gap(10.0).center_y().h(26.0).child(el().h(1.0).grow(1.0).fill(t.line)).child(text(words).font(t.small()).color(k.c.text_faint).truncate()).child(el().h(1.0).grow(1.0).fill(t.line))
    };
    let loud = |glyph, words: &str, c: &rune_kit::StateColors| {
        row().w_full().gap(10.0).items_start().px(14.0).py(10.0).radius(10.0).fill(c.bg).child(row().h(20.0).center_y().child(icon(glyph, 15.0).color(c.icon))).child(text(words.to_owned()).font(k.ty.text_small).color(c.fg).wrap_anywhere().selectable(true).grow(1.0).min_w(0.0))
    };
    match item.kind() {
        "error" => loud(&icons::ALERT, r["failure"].s("message"), &k.c.danger),
        "system_notice" => loud(&icons::ALERT, r.s("message"), if r.s("level") == "error" { &k.c.danger } else { &k.c.info }),
        "compaction" => quiet(if r.n("beforeTokenCount") > 0.0 { format!("Context shortened from {}k tokens", (r.n("beforeTokenCount") / 1000.0).round()) } else { "Context shortened".into() }),
        "handoff" => quiet(format!("Handed to {}", if r.s("toModel").is_empty() { r.s("toProviderInstanceId") } else { r.s("toModel") })),
        "fork" => quiet("Forked here".into()),
        "thread_created" => quiet("Started another thread".into()),
        _ => quiet("Stopped".into()),
    }
}

fn settled(t: &Theme, thread: &halyard_core::store::Thread, item: &Item) -> El {
    let r = &item.raw;
    let request = thread.requests.get(r.s("requestId"));
    let decision = request.map_or("", |q| q.s("decision"));
    let (glyph, words) = if item.kind() == "user_input_request" {
        (&icons::LIST, r.list("questions").iter().map(|q| q.s("question")).collect::<Vec<_>>().join(" "))
    } else {
        let what = if r.s("prompt").is_empty() { r.s("title") } else { r.s("prompt") };
        let said = match decision {
            "decline" | "cancel" => "Declined",
            "" => "Asked for approval",
            _ => "Allowed",
        };
        (&icons::SHIELD, format!("{said}  {what}"))
    };
    row().gap(8.0).center_y().min_h(24.0).px(6.0).child(icon(glyph, 14.0).color(t.k.c.icon_faint)).child(text(words).font(t.small()).color(t.k.c.text_muted).truncate().grow(1.0).min_w(0.0))
}
