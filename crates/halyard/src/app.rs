//! What the window is showing, and everything it can do. The views only read this.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use halyard_core::config::{Config, Server};
use halyard_core::conn::{Conn, Event};
use halyard_core::json::Json;
use halyard_core::link::{self, Target};
use halyard_core::store::{Attention, Section, Shell, Thread};
use halyard_core::{api, config, time, tunnel, uuid};
use rune::{PointerPress, TextEdit, Tx, Waker};
use rune_kit::shell::PaneState;
use serde_json::{Value, json};

use crate::complete::Suggest;
use crate::draft::{Draft, Fresh};
use crate::panel::Panel;
use crate::rows::{self, RowSpec};
use crate::term::Term;

/// What to do with a request's answer.
type Then = Box<dyn FnOnce(&mut App, Result<Value, String>, &mut Tx)>;
/// What a background thread hands back to the app.
type Job = Box<dyn FnOnce(&mut App, &mut Tx) + Send>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Connect,
    Threads,
    Settings,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Link {
    Off,
    Connecting,
    Online,
    Offline { why: String, until: i64 },
    Blocked(String),
}

/// The one menu, popover or dialog that is open.
#[derive(Clone, PartialEq, Debug)]
pub enum Open {
    Thread { id: String, at: (f32, f32) },
    Snooze { id: String },
    Projects,
    Models,
    Option(String),
    Access,
    Workspace,
    Branches,
    Git,
    Attach,
}

pub enum Ask {
    Delete { id: String, title: String },
    Rename { id: String },
    Rollback { scope: String, checkpoint: String },
    Commit { action: &'static str },
    AddProject,
    Forget { id: String, name: String },
}

pub struct Toast {
    pub id: u64,
    pub text: String,
    pub error: bool,
    until: f64,
    pub undo: Option<Value>,
}

pub struct App {
    /// Whether the window is in front.
    pub focused: bool,
    /// What each thread last asked for, so only a change is announced.
    told: HashMap<String, Attention>,
    /// Shows made-up content: nothing is saved and no server is reached.
    pub demo: bool,
    pub config: Config,
    dir: PathBuf,
    pub screen: Screen,
    pub link: Link,
    pub server: Option<Server>,
    conn: Option<Conn>,
    base: String,
    waiting: HashMap<u64, Then>,
    jobs: (Sender<Job>, Receiver<Job>),
    waker: Option<Waker>,
    pub now: i64,
    clock: f64,

    pub shell: Shell,
    pub providers: Vec<Value>,
    pub settings: Value,
    pub vcs: Value,
    vcs_cwd: String,
    shell_stream: u64,
    config_stream: u64,
    thread_stream: u64,
    vcs_stream: u64,

    pub thread: Option<Thread>,
    pub rows: Vec<RowSpec>,
    pub dirty: bool,
    pub expanded: HashSet<String>,
    pub details: HashMap<String, Value>,
    pub away: bool,
    pub answers: HashMap<String, (HashSet<String>, TextEdit)>,

    pub fresh: Fresh,
    pub drafts: HashMap<String, Draft>,
    pub suggest: Option<Suggest>,
    pub refs: Vec<Value>,

    pub sidebar: PaneState,
    pub inspector: PaneState,
    pub panel: Panel,
    pub term: Term,
    pub search: TextEdit,
    pub shelves: HashSet<&'static str>,
    pub project_filter: Option<String>,
    pub open: Option<Open>,
    /// Where a menu opened from another menu goes.
    pub menu_point: (f32, f32),
    pub ask: Option<Ask>,
    pub ask_text: TextEdit,
    pub palette: Option<(TextEdit, usize)>,
    pub archived: Option<Vec<Value>>,

    pub connect_text: TextEdit,
    pub connect_error: String,
    pub connecting: bool,

    pub toasts: Vec<Toast>,
    next_toast: u64,
}

impl App {
    pub fn new() -> App {
        let dir = config::dir();
        let config = Config::load(&dir);
        App::with(config, dir)
    }

    pub fn with(config: Config, dir: PathBuf) -> App {
        let screen = if config.servers.is_empty() { Screen::Connect } else { Screen::Threads };
        App {
            focused: true,
            told: HashMap::new(),
            demo: false,
            dir,
            screen,
            link: Link::Off,
            server: None,
            conn: None,
            base: String::new(),
            waiting: HashMap::new(),
            jobs: channel(),
            waker: None,
            now: time::now_ms(),
            clock: 0.0,
            shell: Shell::default(),
            providers: Vec::new(),
            settings: Value::Null,
            vcs: Value::Null,
            vcs_cwd: String::new(),
            shell_stream: 0,
            config_stream: 0,
            thread_stream: 0,
            vcs_stream: 0,
            thread: None,
            rows: Vec::new(),
            dirty: false,
            expanded: HashSet::new(),
            details: HashMap::new(),
            away: false,
            answers: HashMap::new(),
            fresh: Fresh::default(),
            drafts: HashMap::new(),
            suggest: None,
            refs: Vec::new(),
            sidebar: PaneState::new(268.0).range(208.0, 420.0),
            inspector: PaneState::new(460.0).range(320.0, 900.0).collapsed(),
            panel: Panel::default(),
            term: Term::default(),
            search: TextEdit::new(""),
            shelves: HashSet::new(),
            project_filter: None,
            open: None,
            menu_point: (0.0, 0.0),
            ask: None,
            ask_text: TextEdit::new(""),
            palette: None,
            archived: None,
            connect_text: TextEdit::new(""),
            connect_error: String::new(),
            connecting: false,
            toasts: Vec::new(),
            next_toast: 0,
            config,
        }
    }

    // ---- Connecting ----

    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
        if self.demo {
            return;
        }
        let (jobs, wake) = (self.jobs.0.clone(), self.wake());
        rune_notify::on_click(move |click| {
            let id = click.get("thread").unwrap_or_default().to_owned();
            let _ = jobs.send(Box::new(move |s, tx| {
                rune_notify::bring_to_front();
                s.open_thread(&id, tx);
            }));
            wake();
        });
        let last = self.config.servers.iter().find(|s| s.id == self.config.last).or(self.config.servers.first()).cloned();
        if let Some(server) = last {
            self.connect(server);
        }
    }

    fn wake(&self) -> Arc<dyn Fn() + Send + Sync> {
        self.waker.clone().unwrap_or_else(|| Arc::new(|| {}))
    }

    /// Runs `work` on a thread of its own, then `then` with what it made.
    pub fn spawn<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static, then: impl FnOnce(&mut App, T, &mut Tx) + Send + 'static) {
        let (send, wake) = (self.jobs.0.clone(), self.wake());
        std::thread::spawn(move || {
            let made = work();
            let _ = send.send(Box::new(move |s: &mut App, tx: &mut Tx| then(s, made, tx)));
            wake();
        });
    }

    /// Leaves the server on screen: nothing of it may show under another one.
    fn disconnect(&mut self) {
        self.conn = None;
        self.server = None;
        self.link = Link::Off;
        self.waiting.clear();
        self.shell = Shell::default();
        self.told.clear();
        self.providers.clear();
        self.settings = Value::Null;
        self.archived = None;
        self.project_filter = None;
        self.fresh = Fresh::default();
        self.open = None;
        self.ask = None;
        self.leave_thread();
    }

    pub fn connect(&mut self, server: Server) {
        self.disconnect();
        self.config.last = server.id.clone();
        self.save();
        self.conn = Some(Conn::start(server.clone(), self.wake()));
        self.server = Some(server);
        self.link = Link::Connecting;
        self.screen = Screen::Threads;
    }

    pub fn retry(&mut self) {
        if let Some(c) = &self.conn {
            c.retry();
            self.link = Link::Connecting;
        }
    }

    /// Signs in with what was typed: a pairing link, or a machine reachable over SSH.
    pub fn submit_connect(&mut self) {
        if self.connecting {
            return;
        }
        let target = match link::parse(&self.connect_text.text) {
            Ok(t) => t,
            Err(e) => {
                self.connect_error = e;
                return;
            }
        };
        self.connecting = true;
        self.connect_error.clear();
        self.spawn(
            move || match target {
                Target::Pairing { base, code } => api::pair(&base, &base, &code, None),
                Target::Ssh(host) => tunnel::pair(&host),
            },
            |s, made, _| {
                s.connecting = false;
                match made {
                    Ok(server) => {
                        s.connect_text = TextEdit::new("");
                        s.config.put(server.clone());
                        s.connect(server);
                    }
                    Err(e) => s.connect_error = e.text().to_owned(),
                }
            },
        );
    }

    pub fn forget(&mut self, id: &str) {
        self.config.servers.retain(|s| s.id != id);
        if self.server.as_ref().is_some_and(|s| s.id == id) {
            self.disconnect();
        }
        self.save();
        if self.config.servers.is_empty() {
            self.screen = Screen::Connect;
        }
    }

    pub fn save(&mut self) {
        if self.demo {
            return;
        }
        if let Err(e) = self.config.save(&self.dir) {
            self.toast(format!("Could not save settings: {e}"), true);
        }
    }

    pub fn set_pref(&mut self, key: &str, value: impl Into<Value>) {
        self.config.set_pref(key, value.into());
        self.save();
    }

    // ---- Talking to the server ----

    pub fn online(&self) -> bool {
        self.link == Link::Online
    }

    pub fn call(&mut self, tag: &str, payload: Value, then: impl FnOnce(&mut App, Result<Value, String>, &mut Tx) + 'static) {
        if let Some(c) = &mut self.conn {
            let id = c.call(tag, payload);
            self.waiting.insert(id, Box::new(then));
        }
    }

    fn stream(&mut self, tag: &str, payload: Value) -> u64 {
        self.conn.as_mut().map_or(0, |c| c.stream(tag, payload))
    }

    fn cancel(&mut self, id: u64) {
        if let Some(c) = &self.conn && id > 0 {
            c.cancel(id);
        }
    }

    /// Sends a command about a thread; a refusal shows as a notice.
    pub fn command(&mut self, thread: &str, kind: &str, fields: Value) {
        self.command_then(thread, kind, fields, |_, _, _| {});
    }

    pub fn command_then(&mut self, thread: &str, kind: &str, fields: Value, done: impl FnOnce(&mut App, bool, &mut Tx) + 'static) {
        let mut payload = json!({"type": kind, "commandId": uuid(), "threadId": thread});
        for (k, v) in fields.as_object().into_iter().flatten() {
            payload[k] = v.clone();
        }
        self.call("orchestration.dispatchCommand", payload, move |s, r, tx| {
            let ok = r.is_ok();
            if let Err(e) = r {
                s.toast(e, true);
            }
            done(s, ok, tx);
        });
    }

    fn online_now(&mut self, base: String) {
        self.base = base;
        self.link = Link::Online;
        self.shell_stream = self.stream("orchestration.subscribeShell", json!({"requestCompletionMarker": true, "omitIdleSubagents": true, "acceptShellDeltas": true}));
        self.config_stream = self.stream("subscribeServerConfig", json!({}));
        self.vcs_stream = 0;
        self.vcs_cwd.clear();
        self.watch_thread();
        self.watch_vcs();
        if self.term.open {
            self.attach_terminal();
        }
    }

    /// Takes in what arrived since the last frame. True when something may have changed.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        self.clock = clock;
        let was = self.now;
        self.now = time::now_ms();
        let mut changed = was / 1000 != self.now / 1000;
        while let Ok(job) = self.jobs.1.try_recv() {
            job(self, tx);
            changed = true;
        }
        // A burst is taken in a slice at a time, so a long one never holds a frame back.
        for _ in 0..2000 {
            let Some(event) = self.conn.as_ref().and_then(|c| c.events.try_recv().ok()) else { break };
            self.take(event, tx);
            changed = true;
        }
        // The first screen is a new thread: it starts from the last project once those are known,
        // and gets its model once the agents are.
        if changed && self.thread.is_none() && self.shell.ready && !self.providers.is_empty() && (self.fresh.project.is_empty() || self.fresh.model.is_null()) {
            let project = if self.fresh.project.is_empty() { self.recent_project().unwrap_or_default() } else { self.fresh.project.clone() };
            if !project.is_empty() {
                self.choose_project(&project);
            }
        }
        // A new thread's folder is known only once it is made, and moves when it gets a worktree.
        if changed && self.thread.as_ref().is_none_or(|t| t.loaded) {
            self.watch_vcs();
        }
        let toasts = self.toasts.len();
        self.toasts.retain(|t| t.until > clock);
        changed |= toasts != self.toasts.len();
        if self.dirty {
            self.dirty = false;
            self.rows = self.thread.as_ref().map_or(Vec::new(), |t| rows::build(t, &self.expanded));
        }
        changed
    }

    fn take(&mut self, event: Event, tx: &mut Tx) {
        match event {
            Event::Connecting => self.link = Link::Connecting,
            Event::Online { base } => self.online_now(base),
            Event::Offline { why, retry_ms } => self.link = Link::Offline { why, until: self.now + retry_ms as i64 },
            Event::Blocked(why) => self.link = Link::Blocked(why),
            Event::Reply { id, result } => {
                if let Some(then) = self.waiting.remove(&id) {
                    then(self, result, tx);
                } else if id == self.thread_stream && let Err(e) = result {
                    if let Some(t) = &mut self.thread {
                        t.error = e;
                    }
                } else if id == self.term.stream {
                    self.term.stream = 0;
                }
            }
            Event::Item { id, value } => {
                if id == self.shell_stream {
                    self.shell.apply(&value);
                    self.announce();
                } else if id == self.thread_stream {
                    let fine = self.thread.as_mut().is_none_or(|t| t.apply(&value));
                    self.dirty = true;
                    if !fine {
                        self.watch_thread();
                    } else if value.s("kind") == "snapshot" || value["event"].s("type") == "checkpoint.captured" {
                        self.panel.stale = true;
                        self.refresh_panel();
                    }
                } else if id == self.config_stream {
                    self.take_config(&value);
                } else if id == self.vcs_stream {
                    for part in ["local", "remote"] {
                        if let Some(fields) = value.get(part).and_then(Value::as_object) {
                            if !self.vcs.is_object() {
                                self.vcs = json!({});
                            }
                            for (k, v) in fields {
                                self.vcs[k] = v.clone();
                            }
                        }
                    }
                } else if id == self.term.stream {
                    self.term.apply(&value);
                }
            }
        }
    }

    fn take_config(&mut self, item: &Value) {
        match item.s("type") {
            "snapshot" => {
                self.providers = item["config"].list("providers").to_vec();
                self.settings = item["config"]["settings"].clone();
            }
            "providerStatuses" => self.providers = item["payload"].list("providers").to_vec(),
            "settingsUpdated" => self.settings = item["payload"]["settings"].clone(),
            _ => {}
        }
    }

    /// Marks the thread on screen as seen, and tells of the others while the window is away.
    fn announce(&mut self) {
        if !self.shell.ready {
            return;
        }
        let first = self.told.is_empty();
        let now: HashMap<String, Attention> = self.shell.threads.values().filter(|r| r.listed()).map(|r| (r.id().to_owned(), r.attention())).collect();
        let was = std::mem::replace(&mut self.told, now);
        if self.reading() && matches!(self.told.get(self.thread_id()), Some(Attention::Done | Attention::Failed)) && self.told.get(self.thread_id()) != was.get(self.thread_id()) {
            self.visit();
        }
        if first || self.focused || self.demo || self.config.prefs.s("notify") == "off" {
            return;
        }
        for (id, a) in self.told.iter().filter(|(id, a)| was.get(*id) != Some(a)) {
            let what = match a {
                Attention::Done => "Finished",
                Attention::Failed => "Failed",
                Attention::Approval => "Needs approval",
                Attention::Question => "Has a question",
                Attention::Working | Attention::None => continue,
            };
            let title = self.shell.threads.get(id).map_or("", |r| r.title());
            let n = rune_notify::Notification::new(id, title).body(what).info("thread", id);
            // The first one may wait for the system's notification service.
            std::thread::spawn(move || rune_notify::post(&n));
        }
    }

    /// Whether the open thread is in front of someone.
    fn reading(&self) -> bool {
        self.focused && self.screen == Screen::Threads && self.thread.is_some()
    }

    pub fn window_focus(&mut self, on: bool) {
        self.focused = on;
        if on {
            self.panel.stale = true;
            self.refresh_panel();
            if self.reading() && matches!(self.told.get(self.thread_id()), Some(Attention::Done | Attention::Failed)) {
                self.visit();
            }
        }
    }

    // ---- Threads ----

    pub fn thread_id(&self) -> &str {
        self.thread.as_ref().map_or("", |t| t.id.as_str())
    }

    /// The open thread's fields: from its own stream once loaded, from the list until then.
    pub fn meta(&self) -> &Value {
        static NONE: Value = Value::Null;
        let Some(t) = &self.thread else { return &NONE };
        if t.loaded { &t.raw } else { self.shell.threads.get(&t.id).map_or(&NONE, |r| &r.0) }
    }

    pub fn project_id(&self) -> &str {
        if self.thread.is_some() { self.meta().s("projectId") } else { &self.fresh.project }
    }

    /// The folder on the server the open thread works in.
    pub fn cwd(&self) -> String {
        let tree = self.meta().s("worktreePath");
        if !tree.is_empty() { tree.into() } else { self.shell.projects.get(self.project_id()).map_or(String::new(), |p| p.s("workspaceRoot").into()) }
    }

    fn leave_thread(&mut self) {
        self.cancel(self.thread_stream);
        self.thread_stream = 0;
        self.close_terminal_view();
        self.thread = None;
        self.rows.clear();
        self.expanded.clear();
        self.details.clear();
        self.answers.clear();
        self.suggest = None;
        self.away = false;
        self.panel.clear();
    }

    fn watch_thread(&mut self) {
        let Some(id) = self.thread.as_ref().map(|t| t.id.clone()) else { return };
        self.cancel(self.thread_stream);
        self.thread_stream = self.stream(
            "orchestration.subscribeThread",
            json!({"threadId": id, "requestCompletionMarker": true, "acceptBoundedSnapshot": true, "acceptTextDeltas": true, "acceptPrunedOffWindowMessages": true}),
        );
    }

    /// Keeps the branch and change counts of the folder on screen current.
    pub fn watch_vcs(&mut self) {
        let cwd = self.cwd();
        if cwd == self.vcs_cwd || !self.online() {
            return;
        }
        self.cancel(self.vcs_stream);
        self.vcs = Value::Null;
        self.refs.clear();
        self.vcs_stream = if cwd.is_empty() { 0 } else { self.stream("subscribeVcsStatus", json!({"cwd": cwd, "omitWorkingTreeFiles": true})) };
        self.vcs_cwd = cwd;
    }

    /// Asks the server to look at the folder again now, for changes made outside an agent's turn.
    pub fn refresh_vcs(&mut self) {
        let cwd = self.cwd();
        if !cwd.is_empty() {
            self.call("vcs.refreshStatus", json!({"cwd": cwd}), |_, _, _| {});
        }
    }

    pub fn open_thread(&mut self, id: &str, tx: &mut Tx) {
        self.screen = Screen::Threads;
        self.open = None;
        self.palette = None;
        if self.thread_id() != id {
            self.leave_thread();
            self.thread = Some(Thread::new(id));
            self.watch_thread();
            self.watch_vcs();
            if self.term.open {
                self.attach_terminal();
            }
            if self.inspector.is_open() {
                self.refresh_panel();
            }
        }
        self.visit();
        tx.focus("composer", false);
    }

    /// Tells the server the open thread was seen, which clears its mark everywhere.
    pub fn visit(&mut self) {
        let id = self.thread_id().to_owned();
        if !id.is_empty() {
            let at = time::iso(self.now);
            // Not worth a notice when it fails: a thread just launched may not be there yet.
            self.call("orchestration.dispatchCommand", json!({"type": "thread.visit", "commandId": uuid(), "threadId": id, "visitedAt": at}), |_, _, _| {});
        }
    }

    pub fn new_thread(&mut self, project: Option<String>, tx: &mut Tx) {
        let current = Some(self.project_id().to_owned()).filter(|p| !p.is_empty());
        let pick = project.or(self.project_filter.clone()).or(current).or_else(|| self.recent_project());
        self.leave_thread();
        self.screen = Screen::Threads;
        self.open = None;
        self.palette = None;
        self.choose_project(&pick.unwrap_or_default());
        tx.focus("composer", false);
    }

    fn recent_project(&self) -> Option<String> {
        self.shell.threads.values().filter(|r| r.listed()).max_by_key(|r| r.activity()).map(|r| r.project().to_owned()).or_else(|| self.shell.projects.keys().next().cloned())
    }

    /// Starts the draft for `project` from its defaults, or from the last thread in it.
    pub fn choose_project(&mut self, project: &str) {
        let p = self.shell.projects.get(project).cloned().unwrap_or(Value::Null);
        let last = self.shell.threads.values().filter(|r| r.project() == project && r.listed()).max_by_key(|r| r.activity()).map(|r| r.0.clone()).unwrap_or(Value::Null);
        let keep = std::mem::take(&mut self.fresh);
        let model = [&keep.model, &p["defaultModelSelection"], &last["modelSelection"]].into_iter().find(|m| self.model_exists(m)).cloned().or_else(|| self.default_model()).unwrap_or(Value::Null);
        let mode = [keep.runtime.as_str(), last.s("runtimeMode"), "full-access"].into_iter().find(|m| !m.is_empty()).unwrap_or("").to_owned();
        let worktree = [p.s("defaultThreadEnvMode"), self.settings.s("defaultThreadEnvMode")].into_iter().find(|m| !m.is_empty()) == Some("worktree");
        self.fresh = Fresh { project: project.into(), model, runtime: mode, plan: keep.plan, worktree, branch: String::new() };
        self.watch_vcs();
    }

    pub fn rename(&mut self, id: &str, title: String) {
        if !title.trim().is_empty() {
            self.command(id, "thread.metadata.update", json!({"title": title.trim()}));
        }
    }

    /// Puts a thread aside, and moves on to the next one when it was the open one.
    pub fn put_away(&mut self, id: &str, kind: &'static str, fields: Value, tx: &mut Tx) {
        let next = (self.thread_id() == id).then(|| self.neighbour(id));
        let (id, undo, said) = (id.to_owned(), if kind == "thread.settle" { "thread.unsettle" } else { "thread.unsnooze" }, if kind == "thread.settle" { "Settled" } else { "Snoozed" });
        let undo = json!({"type": undo, "threadId": id, "reason": "user"});
        self.command_then(&id, kind, fields, move |s, ok, _| {
            if ok {
                s.toast_undo(said, undo);
            }
        });
        match next {
            Some(Some(to)) => self.open_thread(&to, tx),
            Some(None) => self.new_thread(None, tx),
            None => {}
        }
    }

    /// The active threads in the order the list shows them.
    pub fn order(&self) -> Vec<String> {
        let shown = |r: &&halyard_core::store::Row| self.project_filter.as_ref().is_none_or(|p| r.project() == p);
        [Section::Pinned, Section::Active].iter().flat_map(|s| self.shell.section(*s, self.now)).filter(shown).map(|r| r.id().to_owned()).collect()
    }

    fn neighbour(&self, id: &str) -> Option<String> {
        let order = self.order();
        let at = order.iter().position(|x| x == id)?;
        order.get(at + 1).or(at.checked_sub(1).and_then(|i| order.get(i))).cloned()
    }

    pub fn step_thread(&mut self, by: isize, tx: &mut Tx) {
        let order = self.order();
        if order.is_empty() {
            return;
        }
        let to = match order.iter().position(|x| x == self.thread_id()) {
            Some(at) => (at as isize + by).rem_euclid(order.len() as isize) as usize,
            None => 0,
        };
        self.open_thread(&order[to].clone(), tx);
    }

    pub fn load_older(&mut self) {
        let Some(t) = &mut self.thread else { return };
        let Some(server) = &self.server else { return };
        if t.cursor.is_empty() || t.loading_history {
            return;
        }
        t.loading_history = true;
        let (id, cursor, base, token) = (t.id.clone(), t.cursor.clone(), self.base.clone(), server.token.clone());
        let asked = id.clone();
        self.spawn(
            move || api::history(&base, &token, &id, &cursor),
            move |s, page, _| {
                let Some(t) = s.thread.as_mut().filter(|t| t.id == asked) else { return };
                t.loading_history = false;
                match page {
                    Ok(page) => {
                        let rows = if page.has("items") { page.list("items") } else { page.list("visibleTurnItems") };
                        t.prepend(rows);
                        t.cursor = if page.b("hasMoreHistory") || page.b("hasMore") { [page.s("historyCursor"), page.s("nextCursor")].concat() } else { String::new() };
                        s.dirty = true;
                    }
                    Err(e) => s.toast(e.text().to_owned(), true),
                }
            },
        );
    }

    pub fn toggle_row(&mut self, key: &str) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.into());
            self.fetch_detail(key);
        }
        self.dirty = true;
    }

    /// Long outputs and diffs stay on the server until someone opens the row.
    fn fetch_detail(&mut self, id: &str) {
        let Some(t) = &self.thread else { return };
        let Some(item) = t.items.iter().find(|i| i.id() == id) else { return };
        let short = item.raw.b("outputOmitted") || item.raw.b("textOmitted") || (item.kind() == "file_change" && !item.raw.has("diffStr") && !item.raw.has("changes"));
        if !short || self.details.contains_key(id) {
            return;
        }
        let (thread, id) = (t.id.clone(), id.to_owned());
        self.call("orchestration.getTurnItem", json!({"threadId": thread, "itemId": id}), move |s, r, _| {
            if let Ok(v) = r {
                s.details.insert(id, if v.has("item") { v["item"].clone() } else { v });
                s.dirty = true;
            }
        });
    }

    // ---- What the agent is asking ----

    pub fn decide(&mut self, request: &str, decision: &str) {
        let id = self.thread_id().to_owned();
        self.command(&id, "runtime-request.respond", json!({"requestId": request, "decision": decision}));
    }

    pub fn answer(&mut self, request: &str) {
        let Some(item) = self.thread.as_ref().and_then(|t| t.pending()).cloned() else { return };
        let mut answers = json!({});
        for q in item.raw.list("questions") {
            let empty = (HashSet::new(), TextEdit::new(""));
            let (picked, typed) = self.answers.get(q.s("id")).unwrap_or(&empty);
            let own = typed.text.trim();
            let mut all: Vec<String> = q.list("options").iter().map(|o| if o.s("value").is_empty() { o.s("label") } else { o.s("value") }).filter(|v| picked.contains(*v)).map(str::to_owned).collect();
            if !own.is_empty() {
                all.push(own.into());
            }
            if all.is_empty() {
                self.toast(format!("Answer “{}” first", q.s("header")), true);
                return;
            }
            answers[q.s("id")] = if q.b("multiSelect") { json!(all) } else { json!(all.last()) };
        }
        let id = self.thread_id().to_owned();
        self.answers.clear();
        self.command(&id, "runtime-request.respond", json!({"requestId": request, "answers": answers}));
    }

    pub fn dismiss_question(&mut self, request: &str) {
        let id = self.thread_id().to_owned();
        self.command(&id, "thread.user-input.dismiss", json!({"requestId": request}));
    }

    pub fn stop(&mut self) {
        let Some((id, run)) = self.thread.as_ref().and_then(|t| Some((t.id.clone(), t.active_run()?.s("id").to_owned()))) else { return };
        self.command(&id, "run.interrupt", json!({"runId": run, "holdQueue": true}));
    }

    // ---- Git and projects ----

    pub fn load_refs(&mut self) {
        let cwd = self.cwd();
        if cwd.is_empty() {
            return;
        }
        let asked = cwd.clone();
        self.call("vcs.listRefs", json!({"cwd": cwd, "limit": 100}), move |s, r, _| {
            if s.vcs_cwd == asked && let Ok(v) = r {
                s.refs = v.list("refs").to_vec();
            }
        });
    }

    pub fn switch_branch(&mut self, name: &str) {
        self.open = None;
        if self.thread.is_none() && self.fresh.worktree {
            self.fresh.branch = name.into();
            return;
        }
        let (cwd, said) = (self.cwd(), format!("On {name}"));
        self.call("vcs.switchRef", json!({"cwd": cwd, "refName": name}), move |s, r, _| match r {
            Ok(_) => s.toast(said, false),
            Err(e) => s.toast(e, true),
        });
    }

    pub fn git(&mut self, action: &str, message: &str) {
        self.open = None;
        let (cwd, id) = (self.cwd(), self.thread_id().to_owned());
        if action == "pull" {
            self.call("vcs.pull", json!({"cwd": cwd}), |s, r, _| match r {
                Ok(_) => s.toast("Pulled", false),
                Err(e) => s.toast(e, true),
            });
            return;
        }
        let mut payload = json!({"actionId": uuid(), "cwd": cwd, "action": action});
        if !message.trim().is_empty() {
            payload["commitMessage"] = message.trim().into();
        }
        if !id.is_empty() {
            payload["threadId"] = id.into();
        }
        self.panel.git_busy = true;
        let what = match action {
            "push" => "push",
            "create_pr" => "open a pull request",
            _ => "commit",
        };
        // Its progress events are stream items this app does not follow; the end is what counts.
        let sent = self.stream("git.runStackedAction", payload);
        self.waiting.insert(
            sent,
            Box::new(move |s, r, _| {
                s.panel.git_busy = false;
                s.refresh_vcs();
                s.panel.stale = true;
                s.refresh_panel();
                match r {
                    Ok(_) => s.toast("Done", false),
                    Err(e) => s.toast(format!("Could not {what}. {e}"), true),
                }
            }),
        );
    }

    pub fn add_project(&mut self, root: String) {
        let root = root.trim().trim_end_matches('/').to_owned();
        if root.is_empty() {
            return;
        }
        let id = uuid();
        let title = root.rsplit(['/', '\\']).next().unwrap_or(&root).to_owned();
        self.call("projects.mutate", json!({"type": "project.create", "commandId": uuid(), "projectId": id, "title": title, "workspaceRoot": root}), move |s, r, tx| match r {
            Ok(_) => s.new_thread(Some(id), tx),
            Err(e) => s.toast(e, true),
        });
    }

    pub fn load_archived(&mut self) {
        self.call("orchestration.getArchivedShellSnapshot", json!({}), |s, r, _| match r {
            Ok(v) => {
                let v = if v.has("snapshot") { v["snapshot"].clone() } else { v };
                s.archived = Some(if v.list("archivedThreads").is_empty() { v.list("threads").to_vec() } else { v.list("archivedThreads").to_vec() });
            }
            Err(e) => s.toast(e, true),
        });
    }

    // ---- Server terminal ----

    fn close_terminal_view(&mut self) {
        self.cancel(self.term.stream);
        self.term.stream = 0;
        self.term.reset();
    }

    /// Shows the open thread's terminal, which keeps running on the server when hidden.
    pub fn attach_terminal(&mut self) {
        let cwd = self.cwd();
        let thread = self.thread_id().to_owned();
        if thread.is_empty() || cwd.is_empty() {
            return;
        }
        self.close_terminal_view();
        let (cols, rows) = self.term.size;
        self.term.stream = self.stream("terminal.attach", json!({"threadId": thread, "terminalId": "default", "cwd": cwd, "cols": cols, "rows": rows, "restartIfNotRunning": true}));
    }

    pub fn terminal_call(&mut self, tag: &str, fields: Value) {
        let thread = self.thread_id().to_owned();
        let mut payload = json!({"threadId": thread, "terminalId": "default"});
        for (k, v) in fields.as_object().into_iter().flatten() {
            payload[k] = v.clone();
        }
        self.call(tag, payload, |s, r, _| {
            if let Err(e) = r {
                s.toast(e, true);
            }
        });
    }

    pub fn toggle_terminal(&mut self, tx: &mut Tx) {
        if self.thread.is_none() {
            return;
        }
        self.term.open = !self.term.open;
        if self.term.open {
            self.attach_terminal();
            tx.focus("terminal", false);
        } else {
            self.close_terminal_view();
            tx.focus("composer", false);
        }
    }

    // ---- Uploads ----

    /// Sends a file to the server ahead of the message it goes with.
    pub fn upload(&mut self, name: String, mime: String, bytes: Vec<u8>, then: impl FnOnce(&mut App, Result<Value, String>) + Send + 'static) {
        let kind = if matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp") { "image" } else { "file" };
        let ask = json!({"type": kind, "name": name, "mimeType": mime, "sizeBytes": bytes.len()});
        self.call("attachments.createUploadUrl", ask.clone(), move |s, r, _| match r {
            Err(e) => then(s, Err(e)),
            Ok(url) => {
                let (base, to) = (s.base.clone(), url.s("relativeUrl").to_owned());
                let mut made = ask;
                made["id"] = url["attachmentId"].clone();
                let mime = made.s("mimeType").to_owned();
                s.spawn(move || api::upload(&base, &to, &mime, &bytes), move |s, r, _| then(s, r.map(|()| made).map_err(|e| e.text().to_owned())));
            }
        });
    }

    // ---- Notices ----

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.next_toast += 1;
        self.toasts.push(Toast { id: self.next_toast, text: text.into(), error, until: self.clock + if error { 9.0 } else { 3.5 }, undo: None });
        let extra = self.toasts.len().saturating_sub(4);
        self.toasts.drain(..extra);
    }

    fn toast_undo(&mut self, text: &str, undo: Value) {
        self.toast(text, false);
        if let Some(t) = self.toasts.last_mut() {
            t.undo = Some(undo);
            t.until += 4.0;
        }
    }

    pub fn undo(&mut self, id: u64) {
        let Some(at) = self.toasts.iter().position(|t| t.id == id) else { return };
        if let Some(u) = self.toasts.remove(at).undo {
            let (thread, kind) = (u.s("threadId").to_owned(), u.s("type").to_owned());
            self.command(&thread, &kind, json!({"reason": "user"}));
        }
    }

    pub fn show_menu(&mut self, open: Open) {
        if open == Open::Git {
            self.refresh_vcs();
        }
        self.open = if self.open.as_ref() == Some(&open) { None } else { Some(open) };
    }

    pub fn menu_at(&mut self, id: &str, p: PointerPress) {
        self.open = Some(Open::Thread { id: id.into(), at: (p.x, p.y) });
    }
}
