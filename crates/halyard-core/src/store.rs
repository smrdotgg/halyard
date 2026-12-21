//! The live model of what a server says: its projects and threads, and the open thread's rows.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use crate::json::Json;
use crate::time;

fn at(v: &Value, key: &str) -> i64 {
    time::parse(v.s(key)).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Pinned,
    Active,
    Snoozed,
    Settled,
}

/// What a thread wants from the person, most pressing first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attention {
    Approval,
    Question,
    Working,
    Failed,
    Done,
    None,
}

/// A thread's line in the list.
#[derive(Clone, Debug)]
pub struct Row(pub Value);

impl Row {
    pub fn id(&self) -> &str {
        self.0.s("id")
    }
    pub fn title(&self) -> &str {
        let t = self.0.s("title");
        if t.is_empty() { "Untitled" } else { t }
    }
    pub fn project(&self) -> &str {
        self.0.s("projectId")
    }
    pub fn working(&self) -> bool {
        matches!(self.0.s("status"), "preparing" | "starting" | "running" | "queued" | "waiting")
    }
    pub fn attention(&self) -> Attention {
        if self.0.has("pendingRuntimeRequest") {
            return if self.0["pendingRuntimeRequest"].s("kind") == "user_input" { Attention::Question } else { Attention::Approval };
        }
        if self.working() {
            return Attention::Working;
        }
        let finished = at(&self.0, "latestRunCompletedAt");
        if finished == 0 || finished <= at(&self.0, "lastVisitedAt") {
            return Attention::None;
        }
        match self.0.s("status") {
            "failed" => Attention::Failed,
            "interrupted" | "cancelled" => Attention::None,
            _ if self.0.b("latestRunQuiet") => Attention::None,
            _ => Attention::Done,
        }
    }
    pub fn section(&self, now: i64) -> Section {
        if at(&self.0, "snoozedUntil") > now {
            Section::Snoozed
        } else if self.0.s("settledOverride") == "settled" {
            Section::Settled
        } else if self.0.has("pinnedAt") {
            Section::Pinned
        } else {
            Section::Active
        }
    }
    /// When something last happened that a person would sort by, rather than every token.
    pub fn activity(&self) -> i64 {
        ["latestUserMessageAt", "latestRunCompletedAt", "createdAt"].iter().map(|k| at(&self.0, k)).max().unwrap_or(0)
    }
    /// Whether it belongs in the list, not under the thread that started it.
    pub fn listed(&self) -> bool {
        let line = &self.0["lineage"];
        line.s("relationshipToParent") != "subagent" && !line.b("sideChat") && !self.0.has("archivedAt") && !self.0.has("deletedAt")
    }
}

/// Every project and thread the server lists.
#[derive(Default)]
pub struct Shell {
    pub projects: BTreeMap<String, Value>,
    pub threads: HashMap<String, Row>,
    pub ready: bool,
}

impl Shell {
    fn project(&mut self, p: &Value) {
        if p.has("deletedAt") || p.has("archivedAt") {
            self.projects.remove(p.s("id"));
        } else {
            self.projects.insert(p.s("id").into(), p.clone());
        }
    }

    pub fn apply(&mut self, item: &Value) {
        match item.s("kind") {
            // One with resolved roots only fills in repository names.
            "snapshot" if item.has("resolvedRepositoryIdentityRoots") => item["snapshot"].list("projects").iter().for_each(|p| self.project(p)),
            "snapshot" => {
                self.projects.clear();
                self.threads.clear();
                item["snapshot"].list("projects").iter().for_each(|p| self.project(p));
                for t in item["snapshot"].list("threads") {
                    self.threads.insert(t.s("id").into(), Row(t.clone()));
                }
                self.ready = true;
            }
            "project.updated" => self.project(&item["project"]),
            "project.removed" => drop(self.projects.remove(item.s("projectId"))),
            "thread.updated" => {
                let t = &item["thread"];
                if item.s("location") == "archive" {
                    self.threads.remove(t.s("id"));
                } else {
                    self.threads.insert(t.s("id").into(), Row(t.clone()));
                }
            }
            "thread.patched" => {
                if let (Some(row), Some(patch)) = (self.threads.get_mut(item.s("threadId")), item["patch"].as_object()) {
                    for (k, v) in patch {
                        row.0[k] = v.clone();
                    }
                }
            }
            "thread.removed" => drop(self.threads.remove(item.s("threadId"))),
            _ => {}
        }
    }

    pub fn project_name(&self, id: &str) -> &str {
        self.projects.get(id).map_or("", |p| if p.s("title").is_empty() { p.s("workspaceRoot") } else { p.s("title") })
    }

    /// The listed threads of a section, newest activity first; pinned ones in the user's order.
    pub fn section(&self, section: Section, now: i64) -> Vec<&Row> {
        let mut rows: Vec<&Row> = self.threads.values().filter(|r| r.listed() && r.section(now) == section).collect();
        rows.sort_by(|a, b| {
            let order = if section == Section::Pinned { a.0.s("pinOrderKey").cmp(b.0.s("pinOrderKey")) } else { std::cmp::Ordering::Equal };
            order.then(b.activity().cmp(&a.activity())).then(a.id().cmp(b.id()))
        });
        rows
    }
}

/// One row of a thread. `rev` changes whenever what it shows does.
#[derive(Clone, Debug)]
pub struct Item {
    pub raw: Value,
    pub rev: u64,
    /// This thread's own, rather than inherited from the one it was forked from.
    local: bool,
    /// The length of its text as the server counts it, in UTF-16 units.
    units: usize,
}

impl Item {
    pub fn id(&self) -> &str {
        self.raw.s("id")
    }
    pub fn kind(&self) -> &str {
        self.raw.s("type")
    }
    fn field(&self) -> &'static str {
        if self.kind() == "proposed_plan" { "markdown" } else { "text" }
    }
}

/// The open thread: its rows, turns, requests and what it is doing.
#[derive(Default)]
pub struct Thread {
    pub id: String,
    pub raw: Value,
    pub items: Vec<Item>,
    pub runs: BTreeMap<String, Value>,
    pub requests: BTreeMap<String, Value>,
    pub checkpoints: BTreeMap<String, Value>,
    messages: HashMap<String, String>,
    pub context: Value,
    pub cursor: String,
    pub loaded: bool,
    pub loading_history: bool,
    pub error: String,
    rev: u64,
}

impl Thread {
    pub fn new(id: &str) -> Thread {
        Thread { id: id.into(), ..Thread::default() }
    }

    fn item(&mut self, raw: &Value, local: bool) -> Item {
        self.rev += 1;
        let mut item = Item { raw: raw.clone(), rev: self.rev, local, units: 0 };
        item.units = item.raw.s(item.field()).encode_utf16().count();
        // The server leaves out a message's text when it already sent it as a message.
        if item.raw.has("textOmitted") && item.raw.s("text").is_empty() && let Some(t) = self.messages.get(item.raw.s("messageId")) {
            item.raw["text"] = t.clone().into();
            item.units = t.encode_utf16().count();
        }
        item
    }

    /// Applies one stream item. False when this model lost track and needs a fresh snapshot.
    pub fn apply(&mut self, item: &Value) -> bool {
        match item.s("kind") {
            "snapshot" => self.snapshot(item),
            "event" => self.event(&item["event"]),
            "text-delta" => return self.delta(item),
            _ => {}
        }
        true
    }

    fn snapshot(&mut self, item: &Value) {
        let p = &item["projection"];
        let rev = self.rev;
        *self = Thread { id: std::mem::take(&mut self.id), raw: p["thread"].clone(), rev, loaded: true, ..Thread::default() };
        let index = |list: &[Value]| list.iter().map(|v| (v.s("id").to_owned(), v.clone())).collect::<BTreeMap<_, _>>();
        self.runs = index(p.list("runs"));
        self.requests = index(p.list("runtimeRequests"));
        self.checkpoints = index(p.list("checkpoints"));
        p.list("messages").iter().for_each(|m| self.message(m));
        p.list("providerThreads").iter().for_each(|t| self.usage(t));
        self.prepend(p.list("visibleTurnItems"));
        self.cursor = if item.b("hasMoreHistory") { item.s("historyCursor").into() } else { String::new() };
    }

    fn message(&mut self, m: &Value) {
        self.messages.insert(m.s("id").into(), m.s("text").into());
    }

    fn usage(&mut self, t: &Value) {
        if t["contextUsage"].n("usedTokens") > 0.0 {
            self.context = t["contextUsage"].clone();
        }
    }

    /// Puts a page of older rows before the ones already here.
    pub fn prepend(&mut self, rows: &[Value]) {
        let known: std::collections::HashSet<String> = self.items.iter().map(|i| i.id().to_owned()).collect();
        let mut older: Vec<Item> = rows.iter().filter(|r| r.has("item") && !known.contains(r["item"].s("id"))).map(|r| self.item(&r["item"], r.s("visibility") == "local")).collect();
        older.append(&mut self.items);
        self.items = older;
    }

    fn event(&mut self, e: &Value) {
        let (kind, p) = (e.s("type"), &e["payload"]);
        let id = p.s("id").to_owned();
        match kind {
            "turn-item.updated" => self.upsert(p),
            "run.created" | "run.updated" => drop(self.runs.insert(id, p.clone())),
            "message.updated" => self.message(p),
            "runtime-request.updated" => drop(self.requests.insert(id, p.clone())),
            "checkpoint.captured" => drop(self.checkpoints.insert(id, p.clone())),
            "provider-thread.updated" => self.usage(p),
            _ if kind.starts_with("thread.") && id == self.id => {
                if let Some(fields) = p.as_object() {
                    for (k, v) in fields {
                        self.raw[k] = v.clone();
                    }
                }
            }
            _ => {}
        }
    }

    pub fn upsert(&mut self, raw: &Value) {
        let next = self.item(raw, true);
        let ordinal = raw.n("ordinal");
        let found = self.items.iter().rposition(|i| i.id() == next.id());
        if let Some(i) = found {
            if self.items[i].raw.n("ordinal") == ordinal {
                self.items[i] = next;
                return;
            }
            self.items.remove(i);
        }
        let mut to = self.items.len();
        while to > 0 && self.items[to - 1].local && self.items[to - 1].raw.n("ordinal") > ordinal {
            to -= 1;
        }
        // An update to a row above the loaded window belongs to history that is not here yet.
        if found.is_none() && to == 0 && !self.cursor.is_empty() && !self.items.is_empty() {
            return;
        }
        self.items.insert(to, next);
    }

    fn delta(&mut self, d: &Value) -> bool {
        let id = if d.s("target") == "turn-item" { d.s("id") } else { d.s("mirrorItemId") };
        if id.is_empty() {
            return true;
        }
        let Some(item) = self.items.iter_mut().rev().find(|i| i.id() == id) else { return false };
        if d.get("offset").and_then(Value::as_u64) != Some(item.units as u64) {
            return false;
        }
        let (field, chunk) = (item.field(), d.s("chunk"));
        if let Some(Value::String(text)) = item.raw.get_mut(field) {
            text.push_str(chunk);
        } else {
            item.raw[field] = chunk.into();
        }
        item.units += chunk.encode_utf16().count();
        if d.b("done") {
            item.raw["streaming"] = false.into();
            item.raw["status"] = "completed".into();
            let done = if d.has("updatedAt") { d["updatedAt"].clone() } else { d["occurredAt"].clone() };
            item.raw["completedAt"] = done;
        }
        self.rev += 1;
        item.rev = self.rev;
        true
    }

    pub fn active_run(&self) -> Option<&Value> {
        self.runs.values().filter(|r| matches!(r.s("status"), "preparing" | "starting" | "running" | "waiting")).max_by(|a, b| a.n("ordinal").total_cmp(&b.n("ordinal")))
    }

    /// Messages waiting for the turn to end, the next one first: each run's id and text.
    pub fn queued(&self) -> Vec<(&str, &str)> {
        let mut runs: Vec<&Value> = self.runs.values().filter(|r| r.s("status") == "queued").collect();
        runs.sort_by(|a, b| {
            let pos = |r: &Value| if r.has("queuePosition") { r.n("queuePosition") } else { r.n("ordinal") };
            pos(a).total_cmp(&pos(b))
        });
        runs.iter().map(|r| (r.s("id"), self.messages.get(r.s("userMessageId")).map_or("", String::as_str))).collect()
    }

    /// Whether a row is part of the conversation: not queued, withdrawn or rolled back.
    pub fn shows(&self, item: &Item) -> bool {
        let Some(run) = self.runs.get(item.raw.s("runId")) else { return true };
        match run.s("status") {
            "rolled_back" => false,
            "queued" => item.kind() != "user_message",
            "cancelled" if !run.has("startedAt") => item.kind() != "user_message" || item.raw.s("inputIntent") != "queued_turn",
            _ => true,
        }
    }

    /// The oldest request waiting for an answer, with the row that explains it.
    pub fn pending(&self) -> Option<&Item> {
        self.items.iter().find(|i| matches!(i.kind(), "approval_request" | "user_input_request") && self.requests.get(i.raw.s("requestId")).is_some_and(|r| r.s("status") == "pending"))
    }

    /// How many turns have a checkpoint: what the diff requests count in.
    pub fn turns(&self) -> i64 {
        self.checkpoints.values().map(|c| c.n("appRunOrdinal") as i64).max().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot(items: Value) -> Value {
        json!({"kind": "snapshot", "hasMoreHistory": false, "projection": {"thread": {"id": "t"}, "visibleTurnItems": items}})
    }
    fn row(id: &str, ordinal: i64, text: &str) -> Value {
        json!({"visibility": "local", "item": {"id": id, "type": "assistant_message", "ordinal": ordinal, "text": text, "streaming": true}})
    }

    #[test]
    fn text_arrives_in_pieces_counted_in_utf16() {
        let mut t = Thread::new("t");
        t.apply(&snapshot(json!([row("a", 1, "hi 🚀")])));
        let delta = |offset, chunk, done| json!({"kind": "text-delta", "target": "turn-item", "id": "a", "offset": offset, "chunk": chunk, "done": done});
        assert!(t.apply(&delta(5, " ok", false)));
        assert!(t.apply(&delta(8, ".", true)));
        assert_eq!(t.items[0].raw.s("text"), "hi 🚀 ok.");
        assert!(!t.items[0].raw.b("streaming"));
        assert!(!t.apply(&delta(3, "lost", false)), "a gap asks for a fresh snapshot");
    }

    #[test]
    fn rows_stay_in_the_servers_order() {
        let mut t = Thread::new("t");
        t.apply(&snapshot(json!([row("a", 1, ""), row("c", 3, "")])));
        for (id, ordinal) in [("b", 2), ("d", 4), ("a", 5)] {
            t.upsert(&row(id, ordinal, "")["item"]);
        }
        assert_eq!(t.items.iter().map(Item::id).collect::<Vec<_>>(), ["b", "c", "d", "a"]);
    }

    #[test]
    fn sections_and_attention_follow_the_row() {
        let mut s = Shell::default();
        let thread = |id: &str, extra: Value| {
            let mut t = json!({"id": id, "createdAt": "2026-01-01T00:00:00.000Z", "status": "completed"});
            for (k, v) in extra.as_object().unwrap() {
                t[k] = v.clone();
            }
            t
        };
        s.apply(&json!({"kind": "snapshot", "snapshot": {"projects": [], "threads": [
            thread("done", json!({"latestRunCompletedAt": "2026-01-02T00:00:00.000Z"})),
            thread("pin", json!({"pinnedAt": "2026-01-02T00:00:00.000Z"})),
            thread("old", json!({"settledOverride": "settled"})),
            thread("child", json!({"lineage": {"relationshipToParent": "subagent"}})),
        ]}}));
        let ids = |x| s.section(x, 0).iter().map(|r| r.id().to_owned()).collect::<Vec<_>>();
        assert_eq!((ids(Section::Active), ids(Section::Pinned), ids(Section::Settled)), (vec!["done".to_owned()], vec!["pin".to_owned()], vec!["old".to_owned()]));
        assert_eq!(s.threads["done"].attention(), Attention::Done);
        s.apply(&json!({"kind": "thread.patched", "threadId": "done", "patch": {"status": "running"}}));
        assert_eq!(s.threads["done"].attention(), Attention::Working);
    }
}
