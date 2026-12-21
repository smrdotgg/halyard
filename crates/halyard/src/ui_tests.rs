//! The app as its window runs it, without a GPU: pressed and typed at, and read back as what
//! was drawn where.

use std::time::{Duration, Instant};

use halyard_core::config::Config;
use halyard_core::json::Json;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::{App, Ask, Open, Screen};
use crate::panel::Tab;
use crate::scenes;

const SIZE: (f32, f32) = (1240.0, 820.0);

fn window(app: App, size: (f32, f32), dark: bool) -> Runtime<App> {
    let mut rt = Runtime::new(app, crate::view::view, size, Env::new(dark, 2.0));
    rt.on_key = Some(crate::view::on_key);
    rt.poll = Some(crate::poll);
    settle(&mut rt);
    rt
}

fn scene(name: &str, size: (f32, f32), dark: bool) -> Runtime<App> {
    let mut app = App::with(Config::default(), std::env::temp_dir().join("halyard-never-written"));
    scenes::ALL.iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1(&mut app);
    window(app, size, dark)
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn shortcut(rt: &mut Runtime<App>, c: char) {
    let mac = cfg!(target_os = "macos");
    rt.key(KeyEvent { key: Key::Command(c), mods: Mods { shift: false, cmd: true, alt: false, ctrl: !mac, logo: mac } });
    settle(rt);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn write(rt: &mut Runtime<App>, words: &str) {
    for c in words.chars() {
        rt.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
        rt.frame(1.0 / 60.0);
    }
    settle(rt);
}

fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("nothing keyed {key} on screen"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    settle(rt);
}

/// Runs frames until `ready`, or fails with what the app was showing.
fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ready(&rt.state) {
        let toasts: Vec<&str> = rt.state.toasts.iter().map(|t| t.text.as_str()).collect();
        assert!(Instant::now() < end, "still waiting for {what}; notices {toasts:?}; vcs {}; draft {:?}; runs {:?}; error {:?}", rt.state.vcs, rt.state.draft().edit.text, rt.state.thread.as_ref().map(|t| t.runs.values().map(|r| r.s("status")).collect::<Vec<_>>()), rt.state.connect_error);
        std::thread::sleep(Duration::from_millis(15));
        rt.frame(1.0 / 60.0);
    }
    settle(rt);
}

#[test]
fn every_scene_keeps_its_controls_inside_the_window() {
    for size in [SIZE, (720.0, 460.0)] {
        for dark in [false, true] {
            for (name, _) in scenes::ALL {
                let rt = scene(name, size, dark);
                let keys: &[&str] = match *name {
                    "connect" => &["connect-field", "connect-go"],
                    "settings" => &["settings"],
                    "palette" => &["palette"],
                    "approval" => &["approval", "composer"],
                    "question" => &["question-answer", "composer"],
                    "new" => &["composer", "send"],
                    "terminal" => &["terminal", "composer", "stop"],
                    _ => &["composer", "stop", "tool-panel"],
                };
                for key in keys {
                    let (r, opacity) = rt.presented(key).unwrap_or_else(|| panic!("{name} {size:?}: no {key}"));
                    let inside = r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= size.0 + 0.5 && r[1] + r[3] <= size.1 + 0.5;
                    assert!(inside && r[2] > 8.0 && r[3] > 8.0 && opacity > 0.9, "{name} {size:?}: {key} at {r:?}, opacity {opacity}");
                }
            }
        }
    }
}

#[test]
fn the_palette_finds_a_thread_and_opens_it() {
    let mut rt = scene("thread", SIZE, true);
    shortcut(&mut rt, 'k');
    assert!(rt.state.palette.is_some());
    write(&mut rt, "invoice");
    press(&mut rt, Key::Enter);
    assert!(rt.state.palette.is_none());
    assert_eq!(rt.state.thread_id(), "t2");
}

#[test]
fn escape_closes_what_is_on_top_first() {
    let mut rt = scene("settings", SIZE, true);
    shortcut(&mut rt, 'k');
    press(&mut rt, Key::Escape);
    assert!(rt.state.palette.is_none() && rt.state.screen == Screen::Settings);
    press(&mut rt, Key::Escape);
    assert!(rt.state.screen == Screen::Threads);
}

#[test]
fn a_draft_stays_with_its_thread() {
    let mut rt = scene("thread", SIZE, false);
    click(&mut rt, "composer");
    write(&mut rt, "half a thought");
    click(&mut rt, "thread-t3");
    assert_eq!(rt.state.draft().edit.text, "");
    click(&mut rt, "thread-t1");
    assert_eq!(rt.state.draft().edit.text, "half a thought");
}

#[test]
fn a_second_message_can_be_typed_right_after_the_first() {
    let mut rt = scene("thread", SIZE, false);
    click(&mut rt, "composer");
    write(&mut rt, "one");
    press(&mut rt, Key::Enter);
    write(&mut rt, "two");
    assert_eq!(rt.state.draft().edit.text, "two");
    click(&mut rt, "send");
    write(&mut rt, "three");
    assert_eq!(rt.state.draft().edit.text, "three");
}

#[test]
fn searching_narrows_the_list() {
    let mut rt = scene("thread", SIZE, false);
    shortcut(&mut rt, 'f');
    write(&mut rt, "chart");
    assert!(rt.presented("thread-t3").is_some());
    assert!(rt.presented("thread-t5").is_none());
}

/// Works through a real server with a scripted agent: `HALYARD_LIVE` is a pairing link to one
/// that holds nothing of value, `HALYARD_LIVE_ROOT` a git folder it may write in.
#[test]
fn a_whole_session_against_a_live_server() {
    let Ok(link) = std::env::var("HALYARD_LIVE") else { return };
    let dir = std::env::temp_dir().join(format!("halyard-ui-{}", halyard_core::uuid()));
    let mut rt = window(App::with(Config::default(), dir.clone()), SIZE, true);

    // Pair.
    assert!(rt.state.screen == Screen::Connect);
    click(&mut rt, "connect-field");
    rt.paste(link);
    click(&mut rt, "connect-go");
    until(&mut rt, "the thread list", |s| s.online() && s.shell.ready && !s.providers.is_empty());

    // The first screen is ready to write in: a project and a model are chosen.
    assert!(!rt.state.fresh.project.is_empty() && !rt.state.fresh.model.is_null());

    // Start a thread that asks for approval, and allow it.
    click(&mut rt, "composer");
    let fake = rt.state.providers.iter().find(|p| p.s("instanceId").contains("fake")).expect("the scripted agent").clone();
    rt.state.set_model(serde_json::json!({"instanceId": fake["instanceId"], "model": "fake-1"}));
    rt.state.fresh.runtime = "approval-required".into();
    rt.state.fresh.worktree = false;
    write(&mut rt, "plan and approve this");
    press(&mut rt, Key::Enter);
    until(&mut rt, "the approval", |s| s.thread.as_ref().is_some_and(|t| t.pending().is_some()));
    assert!(rt.presented("approval").is_some());
    click(&mut rt, "decide-accept");
    let idle = |s: &App| s.thread.as_ref().is_some_and(|t| t.loaded && t.active_run().is_none() && t.turns() > 0);
    until(&mut rt, "the answer", idle);
    let thread = rt.state.thread_id().to_owned();

    // Queue a message behind a slow one, then stop.
    write(&mut rt, "slow please");
    press(&mut rt, Key::Enter);
    until(&mut rt, "the slow run", |s| s.thread.as_ref().is_some_and(|t| t.active_run().is_some()));
    write(&mut rt, "then this");
    rt.state.set_pref("followUp", "queue");
    press(&mut rt, Key::Enter);
    until(&mut rt, "the queue", |s| s.thread.as_ref().is_some_and(|t| t.queued().len() == 1));
    assert!(rt.presented("queue").is_some());
    click(&mut rt, "stop");
    until(&mut rt, "the stop", |s| s.thread.as_ref().is_some_and(|t| t.active_run().is_none()));

    // A command in the terminal changes a file, and the change shows in the diff.
    shortcut(&mut rt, 'j');
    let mark = format!("mark{}", std::process::id());
    until(&mut rt, "a prompt", |s| s.term.screen.screen().contents().contains('$'));
    write(&mut rt, &format!("echo {mark} >> README.md; echo ran-$((40+2))"));
    press(&mut rt, Key::Enter);
    until(&mut rt, "the command's output", |s| s.term.screen.screen().contents().contains("ran-42"));
    shortcut(&mut rt, 'j');
    shortcut(&mut rt, 'd');
    assert!(rt.state.panel.tab == Tab::Changes);
    until(&mut rt, "the diff", |s| s.panel.diff.files().iter().any(|f| format!("{f:?}").contains("README.md")));
    shortcut(&mut rt, 'e');
    until(&mut rt, "the file tree", |s| !s.panel.visible_files().is_empty());
    click(&mut rt, "path-README.md");
    until(&mut rt, "the file", |s| s.panel.file.as_ref().is_some_and(|f| f.1.contains(&mark)));

    // Committing works; pushing with nowhere to push to says why.
    until(&mut rt, "the changed state", |s| s.vcs.b("hasWorkingTreeChanges"));
    rt.state.git("commit", "Mark the readme");
    until(&mut rt, "the commit", |s| !s.panel.git_busy);
    assert!(rt.state.toasts.iter().all(|t| !t.error), "{:?}", rt.state.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
    rt.state.git("push", "");
    until(&mut rt, "the refusal", |s| !s.panel.git_busy);
    assert!(rt.state.toasts.iter().any(|t| t.error), "a failed push says so");
    println!("push said {:?}", rt.state.toasts.last().map(|t| &t.text));

    // Renaming, putting away and taking that back.
    click(&mut rt, "title");
    assert!(matches!(rt.state.ask, Some(Ask::Rename { .. })));
    write(&mut rt, "Named by the test ");
    press(&mut rt, Key::Enter);
    until(&mut rt, "the new name", |s| s.shell.threads.get(&thread).is_some_and(|r| r.title().contains("Named by the test")));

    // Signing in is remembered.
    let kept = Config::load(&dir);
    assert_eq!(kept.servers.len(), 1);
    let mut again = window(App::with(kept, dir.clone()), SIZE, true);
    again.state.set_waker(std::sync::Arc::new(|| {}));
    until(&mut again, "the second start", |s| s.online() && s.shell.threads.contains_key(&thread));
    let _ = std::fs::remove_dir_all(dir);
}

/// The same, reached through `ssh`: `HALYARD_LIVE_SSH` is a host this machine can sign in to.
#[test]
fn long_threads_and_worktrees_over_ssh() {
    let Ok(host) = std::env::var("HALYARD_LIVE_SSH") else { return };
    let dir = std::env::temp_dir().join(format!("halyard-ui-{}", halyard_core::uuid()));
    let mut rt = window(App::with(Config::default(), dir.clone()), SIZE, true);
    click(&mut rt, "connect-field");
    rt.paste(host.clone());
    click(&mut rt, "connect-go");
    until(&mut rt, "the thread list", |s| s.online() && s.shell.ready && !s.providers.is_empty());
    assert_eq!(rt.state.config.servers[0].ssh, host);

    // More turns than the server sends at once.
    let turns = 12;
    let fake = rt.state.providers.iter().find(|p| p.s("instanceId").contains("fake")).expect("the scripted agent")["instanceId"].clone();
    let start = |rt: &mut Runtime<App>, worktree: bool| {
        shortcut(rt, 'n');
        rt.state.set_model(serde_json::json!({"instanceId": fake, "model": "fake-1"}));
        rt.state.fresh.runtime = "full-access".into();
        rt.state.fresh.worktree = worktree;
    };
    start(&mut rt, false);
    for n in 1..=turns {
        write(&mut rt, &format!("m{n}"));
        press(&mut rt, Key::Enter);
        until(&mut rt, "a turn to end", |s| s.thread.as_ref().is_some_and(|t| t.loaded && t.runs.len() == n && t.runs.values().all(|r| r.s("status") == "completed")));
    }
    let long = rt.state.thread_id().to_owned();
    let said = |s: &App| -> Vec<String> { s.thread.iter().flat_map(|t| &t.items).filter(|i| i.kind() == "user_message").map(|i| i.raw.s("text").to_owned()).collect() };
    let all: Vec<String> = (1..=turns).map(|n| format!("m{n}")).collect();
    assert_eq!(said(&rt.state), all);

    // A thread in a worktree of its own.
    start(&mut rt, true);
    write(&mut rt, "tool");
    press(&mut rt, Key::Enter);
    until(&mut rt, "the worktree's turn", |s| s.thread.as_ref().is_some_and(|t| t.loaded && t.turns() > 0 && t.active_run().is_none()) && !s.meta().s("worktreePath").is_empty());
    let tree = rt.state.cwd();
    until(&mut rt, "the worktree's branch", |s| s.cwd() == tree && s.vcs.s("refName") == s.meta().s("branch"));
    let apart = rt.state.thread_id().to_owned();

    // Reopened, the long thread arrives in parts and ends up whole and in order.
    click(&mut rt, &format!("thread-{long}"));
    until(&mut rt, "the long thread", |s| s.thread.as_ref().is_some_and(|t| t.loaded));
    println!("opened with {} of {turns} messages", said(&rt.state).len());
    assert!(said(&rt.state).ends_with(&all[turns - 5..]));
    rt.state.load_older();
    until(&mut rt, "the start of the thread", |s| s.thread.as_ref().is_some_and(|t| t.cursor.is_empty() && !t.loading_history));
    assert_eq!(said(&rt.state), all);

    // Settled threads leave the list and come back.
    let shelf = |s: &App, id: &str| s.shell.threads[id].section(s.now);
    use halyard_core::store::Section;
    click(&mut rt, &format!("thread-{apart}"));
    let menu_id = apart.clone();
    rt.state.put_away(&menu_id, "thread.settle", serde_json::json!({}), &mut rune::Tx::default());
    until(&mut rt, "the settling", |s| shelf(s, &apart) == Section::Settled);
    assert_ne!(rt.state.thread_id(), apart);
    let undo = rt.state.toasts.iter().find(|t| t.text == "Settled").expect("a way back").id;
    click(&mut rt, &format!("undo-{undo}"));
    until(&mut rt, "the undoing", |s| shelf(s, &apart) == Section::Active);
    assert!(rt.state.toasts.iter().all(|t| !t.error), "{:?}", rt.state.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_snooze_menu_opens_where_it_was_asked_for() {
    let mut rt = scene("thread", SIZE, true);
    let (x, y) = rt.find("snooze-t3").expect("the row's button");
    click(&mut rt, "snooze-t3");
    assert!(matches!(rt.state.open, Some(Open::Snooze { .. })));
    let at = rt.state.menu_point;
    assert!((at.0 - x).abs() < 1.0 && (at.1 - y).abs() < 1.0, "{at:?} for a press at {x},{y}");
}
