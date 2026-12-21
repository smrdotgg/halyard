//! What is being written: the message, its files, and the model and modes it will run with.

use std::path::PathBuf;

use halyard_core::json::Json;
use halyard_core::uuid;
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use crate::app::App;

const MAX_FILE: usize = 50 << 20;

#[derive(Clone)]
pub struct Attached {
    pub id: u64,
    pub name: String,
    /// What the message will carry; null until the upload ends.
    pub sent: Value,
}

#[derive(Clone)]
pub struct Draft {
    pub edit: TextEdit,
    pub files: Vec<Attached>,
    /// The queued message this rewrites.
    pub editing: Option<String>,
}

impl Default for Draft {
    fn default() -> Draft {
        Draft { edit: TextEdit::new(""), files: Vec::new(), editing: None }
    }
}

impl Draft {
    pub fn uploading(&self) -> bool {
        self.files.iter().any(|f| f.sent.is_null())
    }
    pub fn empty(&self) -> bool {
        self.edit.text.trim().is_empty() && self.files.is_empty()
    }
}

/// How the thread being drafted will start.
#[derive(Clone, Default)]
pub struct Fresh {
    pub project: String,
    pub model: Value,
    pub runtime: String,
    pub plan: bool,
    pub worktree: bool,
    /// The branch a new worktree starts from; empty for the current one.
    pub branch: String,
}

pub const ACCESS: [(&str, &str, &str); 4] = [
    ("approval-required", "Ask first", "Asks before commands and edits"),
    ("auto-accept-edits", "Edits allowed", "Edits files freely, asks before commands"),
    ("auto", "Auto", "The agent decides when to ask"),
    ("full-access", "Full access", "Never asks"),
];

fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "txt" | "md" | "log" | "csv" | "rs" | "ts" | "tsx" | "js" | "py" | "toml" | "yaml" | "yml" | "sh" => "text/plain",
        _ => "application/octet-stream",
    }
}

impl App {
    /// Every place keeps its own draft: each thread, and the new-thread screen.
    pub fn draft_key(&self) -> String {
        self.thread.as_ref().map_or("new".into(), |t| t.id.clone())
    }

    pub fn draft(&self) -> &Draft {
        static NONE: std::sync::OnceLock<Draft> = std::sync::OnceLock::new();
        self.drafts.get(&self.draft_key()).unwrap_or_else(|| NONE.get_or_init(Draft::default))
    }

    pub fn draft_mut(&mut self) -> &mut Draft {
        let key = self.draft_key();
        self.drafts.entry(key).or_default()
    }

    // ---- Model and modes ----

    pub fn model(&self) -> &Value {
        if self.thread.is_some() { &self.meta()["modelSelection"] } else { &self.fresh.model }
    }

    pub fn runtime(&self) -> &str {
        if self.thread.is_some() { self.meta().s("runtimeMode") } else { &self.fresh.runtime }
    }

    pub fn planning(&self) -> bool {
        if self.thread.is_some() { self.meta().s("interactionMode") == "plan" } else { self.fresh.plan }
    }

    pub fn provider(&self, instance: &str) -> Option<&Value> {
        self.providers.iter().find(|p| p.s("instanceId") == instance)
    }

    /// The providers whose models can be picked now.
    pub fn usable(&self) -> impl Iterator<Item = &Value> {
        self.providers.iter().filter(|p| p.b("enabled") && p.b("installed") && !p.list("models").is_empty() && p.s("availability") != "unavailable")
    }

    fn info(&self, model: &Value) -> Option<&Value> {
        self.provider(model.s("instanceId"))?.list("models").iter().find(|m| m.s("slug") == model.s("model"))
    }

    pub fn model_exists(&self, model: &Value) -> bool {
        self.info(model).is_some()
    }

    pub fn model_name(&self, model: &Value) -> String {
        self.info(model).map_or_else(|| if model.s("model").is_empty() { "Pick a model".into() } else { model.s("model").into() }, |m| m.s("name").into())
    }

    pub fn default_model(&self) -> Option<Value> {
        let p = self.usable().find(|p| p.s("status") == "ready").or_else(|| self.usable().next())?;
        let models = p.list("models");
        let m = models.iter().find(|m| m.b("isDefault")).or(models.first())?;
        Some(json!({"instanceId": p["instanceId"], "model": m["slug"]}))
    }

    /// The model's own controls, such as how hard it thinks.
    pub fn options(&self) -> &[Value] {
        self.info(self.model()).map_or(&[], |m| m["capabilities"].list("optionDescriptors"))
    }

    pub fn option_value(&self, option: &Value) -> Value {
        if let Some(o) = self.model().list("options").iter().find(|o| o.s("id") == option.s("id")) {
            return o["value"].clone();
        }
        if option.has("currentValue") {
            return option["currentValue"].clone();
        }
        match option.s("type") {
            "boolean" => false.into(),
            _ => option.list("options").iter().find(|o| o.b("isDefault")).or(option.list("options").first()).map_or(Value::Null, |o| o["id"].clone()),
        }
    }

    pub fn set_model(&mut self, model: Value) {
        self.open = None;
        if let Some(t) = &self.thread {
            let id = t.id.clone();
            self.command(&id, "thread.model-selection.set", json!({"modelSelection": model}));
        } else {
            self.fresh.model = model;
        }
    }

    pub fn set_option(&mut self, id: &str, value: Value) {
        let mut model = self.model().clone();
        let mut all: Vec<Value> = model.list("options").iter().filter(|o| o.s("id") != id).cloned().collect();
        all.push(json!({"id": id, "value": value}));
        model["options"] = all.into();
        self.set_model(model);
    }

    pub fn set_access(&mut self, mode: &str) {
        self.open = None;
        if let Some(t) = &self.thread {
            let id = t.id.clone();
            self.command(&id, "thread.runtime-mode.set", json!({"runtimeMode": mode}));
        } else {
            self.fresh.runtime = mode.into();
        }
    }

    pub fn set_plan(&mut self, on: bool) {
        if let Some(t) = &self.thread {
            let id = t.id.clone();
            self.command(&id, "thread.interaction-mode.set", json!({"interactionMode": if on { "plan" } else { "default" }}));
        } else {
            self.fresh.plan = on;
        }
    }

    // ---- Files ----

    pub fn attach_paths(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            let name = path.file_name().map_or("file".into(), |n| n.to_string_lossy().into_owned());
            match std::fs::metadata(&path) {
                Ok(m) if m.is_dir() => self.toast(format!("{name} is a folder"), true),
                Ok(m) if m.len() as usize > MAX_FILE => self.toast(format!("{name} is over 50 MB"), true),
                Ok(_) => match std::fs::read(&path) {
                    Ok(bytes) => self.attach(name, bytes),
                    Err(e) => self.toast(format!("{name}: {e}"), true),
                },
                Err(e) => self.toast(format!("{name}: {e}"), true),
            }
        }
    }

    pub fn attach(&mut self, name: String, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return self.toast(format!("{name} is empty"), true);
        }
        if !self.online() {
            return self.toast("Not connected", true);
        }
        let key = self.draft_key();
        let draft = self.draft_mut();
        let id = draft.files.iter().map(|f| f.id).max().unwrap_or(0) + 1;
        draft.files.push(Attached { id, name: name.clone(), sent: Value::Null });
        self.upload(name.clone(), mime(&name).into(), bytes, move |s, r| {
            let Some(draft) = s.drafts.get_mut(&key) else { return };
            match r {
                Ok(sent) => draft.files.iter_mut().filter(|f| f.id == id).for_each(|f| f.sent = sent.clone()),
                Err(e) => {
                    draft.files.retain(|f| f.id != id);
                    s.toast(format!("{name}: {e}"), true);
                }
            }
        });
    }

    // ---- Sending ----

    pub fn can_send(&self) -> bool {
        let d = self.draft();
        self.online() && !d.empty() && !d.uploading() && (self.thread.is_some() || (!self.fresh.project.is_empty() && self.fresh.model.is_object()))
    }

    /// Sends the draft. While a turn runs it waits behind it, or with `steer` goes into it.
    /// Whether a message sent now waits for the running turn instead of joining it. `flip` is the
    /// shortcut key, which does what the setting does not. A waiting approval is always answered
    /// at once: the message takes its place.
    pub fn queues(&self, flip: bool) -> bool {
        let asked = self.thread.as_ref().and_then(|t| t.pending()).is_some_and(|i| i.kind() == "approval_request");
        !asked && (self.config.prefs.s("followUp") == "queue") != flip
    }

    pub fn send(&mut self, flip: bool, tx: &mut Tx) {
        if !self.can_send() {
            let d = self.draft();
            if d.uploading() {
                self.toast("Still uploading", false);
            } else if !d.empty() && !self.online() {
                self.toast("Not connected", true);
            } else if !d.empty() && self.thread.is_none() {
                self.toast(if self.fresh.project.is_empty() { "Add a project first" } else { "No agent is ready on this server" }, true);
            }
            return;
        }
        let key = self.draft_key();
        let draft = self.drafts.remove(&key).unwrap_or_default();
        self.suggest = None;
        let text = draft.edit.text.trim().to_owned();
        let files: Vec<Value> = draft.files.iter().map(|f| f.sent.clone()).collect();
        let restore = move |s: &mut App, draft: Draft| {
            let now = s.drafts.entry(key).or_default();
            if now.empty() {
                *now = draft;
            }
        };
        let Some(t) = &self.thread else { return self.launch(text, files, draft, restore, tx) };
        let id = t.id.clone();
        if let Some(run) = draft.editing.clone() {
            self.command_then(&id, "queued-run.edit", json!({"runId": run, "text": text, "attachments": files}), move |s, ok, _| {
                if !ok {
                    restore(s, draft);
                }
            });
            return;
        }
        let mut fields = json!({"createdBy": "user", "creationSource": "web", "messageId": uuid(), "text": text, "attachments": files});
        if t.active_run().is_some() && self.queues(flip) {
            fields["dispatchMode"] = json!({"type": "queue_after_active"});
        } else {
            // The server joins the running turn, or waits for it when that agent cannot be joined.
            fields["dispatchMode"] = json!({"type": "start_immediately"});
            fields["deliveryIntent"] = "auto".into();
        }
        self.command_then(&id, "message.dispatch", fields, move |s, ok, _| {
            if !ok {
                restore(s, draft);
            }
        });
        tx.scroll_to_bottom("timeline");
        tx.focus("composer", false);
    }

    fn launch(&mut self, text: String, files: Vec<Value>, draft: Draft, restore: impl FnOnce(&mut App, Draft) + 'static, tx: &mut Tx) {
        let f = self.fresh.clone();
        let id = uuid();
        let line = text.lines().next().unwrap_or("");
        let title: String = if line.is_empty() { "New thread".into() } else { line.chars().take(60).collect() };
        let place = if f.worktree {
            let base = if f.branch.is_empty() { self.vcs.s("refName") } else { &f.branch };
            json!({"type": "worktree", "baseRef": if base.is_empty() { "HEAD" } else { base }})
        } else {
            json!({"type": "root"})
        };
        let payload = json!({
            "commandId": uuid(), "threadId": id, "projectId": f.project, "title": title, "generateTitle": true, "modelSelection": f.model, "runtimeMode": f.runtime,
            "interactionMode": if f.plan { "plan" } else { "default" }, "workspaceStrategy": place, "initialMessage": {"text": text, "attachments": files},
        });
        let opened = id.clone();
        self.call("orchestration.launchThread", payload, move |s, r, tx| {
            if let Err(e) = r {
                s.toast(e, true);
                restore(s, draft);
                if s.thread_id() == opened {
                    s.new_thread(Some(f.project), tx);
                }
            } else if s.thread_id() == opened {
                // The first subscription may have asked before the thread was there.
                s.thread = None;
                s.open_thread(&opened, tx);
            }
        });
        self.open_thread(&id, tx);
    }

    pub fn edit_queued(&mut self, run: &str, text: &str, tx: &mut Tx) {
        let d = self.draft_mut();
        d.edit = TextEdit::new(text);
        d.editing = Some(run.into());
        tx.focus("composer", false);
    }
}
