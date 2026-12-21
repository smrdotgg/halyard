//! Pictures of the app with made-up content, for `--snap` and the tests.

use halyard_core::config::Server;
use halyard_core::store::Thread;
use halyard_core::time;
use rune::Tx;
use rune_kit::diff;
use serde_json::{Value, json};

use crate::app::{App, Link, Open, Screen};
use crate::panel::Tab;
use crate::rows;

pub const ALL: &[(&str, fn(&mut App))] = &[
    ("thread", thread),
    ("light", |s| {
        s.config.set_pref("theme", "light".into());
        thread(s);
    }),
    ("dark", |s| {
        s.config.set_pref("theme", "dark".into());
        thread(s);
    }),
    ("changes", |s| {
        thread(s);
        changes(s);
    }),
    ("terminal", |s| {
        thread(s);
        s.term.open = true;
        s.term.apply(&json!({"type": "output", "data": "\u{1b}[32m~/tide\u{1b}[0m $ cargo test\r\n   \u{1b}[1;32mCompiling\u{1b}[0m tide v0.3.1\r\ntest tables::spring ... \u{1b}[32mok\u{1b}[0m\r\ntest tables::neap ... \u{1b}[31mFAILED\u{1b}[0m\r\n漢字 ok\r\n\u{1b}[32m~/tide\u{1b}[0m $ "}));
    }),
    ("approval", |s| {
        thread(s);
        ask(s, json!({"id": "a", "type": "approval_request", "ordinal": 90, "runId": "r2", "requestId": "q", "requestKind": "command", "prompt": "rm -rf target/tables && cargo run --release"}));
    }),
    ("question", |s| {
        thread(s);
        ask(
            s,
            json!({"id": "a", "type": "user_input_request", "ordinal": 90, "runId": "r2", "requestId": "q", "questions": [{"id": "unit", "header": "Unit", "question": "Which unit should heights print in?",
                "options": [{"label": "Metres", "description": "What the tables use"}, {"label": "Feet", "description": "What charts here use"}], "multiSelect": false}]}),
        );
    }),
    ("new", base),
    ("menu", |s| {
        thread(s);
        s.open = Some(Open::Thread { id: "t2".into(), at: (180.0, 210.0) });
    }),
    ("palette", |s| {
        thread(s);
        crate::overlays::toggle_palette(s, &mut Tx::default());
    }),
    ("settings", |s| {
        base(s);
        s.screen = Screen::Settings;
    }),
    ("connect", |s| {
        s.demo = true;
        s.config = Default::default();
        s.screen = Screen::Connect;
    }),
];

const DAY: i64 = 86_400_000;

fn ago(ms: i64) -> String {
    time::iso(time::now_ms() - ms)
}

fn base(s: &mut App) {
    s.demo = true;
    s.screen = Screen::Threads;
    s.link = Link::Online;
    let server = Server { id: "demo".into(), name: "harbour".into(), base: "http://127.0.0.1:3773".into(), token: String::new(), ssh: "me@harbour".into() };
    s.config.servers = vec![server.clone()];
    s.server = Some(server);
    s.providers = vec![json!({"instanceId": "one", "driver": "one", "displayName": "Agent One", "enabled": true, "installed": true, "status": "ready", "version": "2.4.0",
        "models": [{"slug": "large", "name": "One Large", "isDefault": true, "capabilities": {"optionDescriptors": [{"id": "effort", "label": "Effort", "type": "select", "options": [{"id": "low", "label": "Low"}, {"id": "high", "label": "High", "isDefault": true}]}]}}, {"slug": "small", "name": "One Small"}],
        "slashCommands": [{"name": "review", "description": "Review the changes"}], "skills": []})];
    let row = |id: &str, title: &str, project: &str, at: i64, extra: Value| {
        let mut t = json!({"id": id, "title": title, "projectId": project, "createdAt": ago(at), "status": "completed", "latestUserMessageAt": ago(at), "lineage": {}, "branch": "main",
            "modelSelection": {"instanceId": "one", "model": "large"}, "runtimeMode": "approval-required", "interactionMode": "default"});
        for (k, v) in extra.as_object().into_iter().flatten() {
            t[k] = v.clone();
        }
        t
    };
    s.shell.apply(&json!({"kind": "snapshot", "snapshot": {
        "projects": [{"id": "p", "title": "tide", "workspaceRoot": "/home/me/tide"}, {"id": "q", "title": "chandlery", "workspaceRoot": "/home/me/chandlery"}],
        "threads": [
            row("t0", "Release checklist for 0.4", "p", 3 * DAY, json!({"pinnedAt": ago(DAY)})),
            row("t1", "Read tide tables from the new source", "p", 60_000, json!({"status": "running"})),
            row("t2", "Invoice totals are off by a penny", "q", 900_000, json!({"pendingRuntimeRequest": {"kind": "command"}})),
            row("t3", "Speed up the chart renderer", "p", 7_200_000, json!({"latestRunCompletedAt": ago(3_600_000), "worktreePath": "/w/chart", "branch": "faster-charts", "pullRequests": [{"number": 41}]})),
            row("t4", "Why does the import fail on Mondays?", "q", DAY, json!({"status": "failed", "latestRunCompletedAt": ago(DAY)})),
            row("t5", "Tidy the README", "p", 2 * DAY, json!({})),
            row("t6", "Upgrade the date library", "q", 4 * DAY, json!({"snoozedUntil": time::iso(time::now_ms() + DAY)})),
            row("t7", "Name the moons", "p", 9 * DAY, json!({"settledOverride": "settled"})),
        ]}}));
    s.shelves.insert("Snoozed");
    s.choose_project("p");
    s.vcs = json!({"isRepo": true, "refName": "main", "hasWorkingTreeChanges": true, "hasUpstream": true});
}

fn thread(s: &mut App) {
    base(s);
    let item = |id: &str, kind: &str, n: i64, run: &str, extra: Value| {
        let mut i = json!({"id": id, "type": kind, "ordinal": n, "runId": run, "status": "completed", "startedAt": ago(100_000)});
        for (k, v) in extra.as_object().into_iter().flatten() {
            i[k] = v.clone();
        }
        json!({"visibility": "local", "item": i})
    };
    let mut t = Thread::new("t1");
    t.apply(&json!({"kind": "snapshot", "projection": {
        "thread": {"id": "t1", "title": "Read tide tables from the new source", "projectId": "p", "modelSelection": {"instanceId": "one", "model": "large"}, "runtimeMode": "approval-required", "interactionMode": "default"},
        "providerThreads": [{"contextUsage": {"usedTokens": 48_000, "maxTokens": 200_000}}],
        "runs": [
            {"id": "r1", "ordinal": 1, "status": "completed", "startedAt": ago(400_000), "completedAt": ago(318_000)},
            {"id": "r2", "ordinal": 2, "status": "running", "startedAt": ago(42_000)},
        ],
        "runtimeRequests": [{"id": "q", "status": "pending"}],
        "checkpoints": [{"id": "c0", "scopeId": "s", "ordinalWithinScope": 0, "status": "ready"}, {"id": "c1", "scopeId": "s", "ordinalWithinScope": 1, "status": "ready", "appRunOrdinal": 1}],
        "visibleTurnItems": [
            item("u1", "user_message", 1, "r1", json!({"text": "The harbour office moved its tide tables. Can you read them from the new address?"})),
            item("w1", "command_execution", 2, "r1", json!({"input": "rg -n tables src", "exitCode": 0})),
            item("w2", "file_change", 3, "r1", json!({"fileName": "src/tables.rs", "additions": 14, "deletions": 6})),
            item("m1", "assistant_message", 4, "r1", json!({"text": "The tables now come from the new address, and the old one stays as a fallback.\n\n- `fetch` tries **both** in order\n- A failed read says which address it was\n\n```rust\nfor source in [NEW, OLD] {\n    if let Ok(table) = fetch(source) {\n        return Ok(table);\n    }\n}\n```\n\n| Station | High | Low |\n| --- | --- | --- |\n| North pier | 06:12 | 12:40 |\n| Inner basin | 06:31 | 12:58 |"})),
            item("f1", "checkpoint", 5, "r1", json!({"checkpointId": "c1", "files": [{"path": "src/tables.rs", "kind": "modified", "additions": 14, "deletions": 6}, {"path": "tests/tables.rs", "kind": "added", "additions": 31, "deletions": 0}]})),
            item("u2", "user_message", 6, "r2", json!({"text": "Now add the neap tides."})),
            item("d2", "todo_list", 7, "r2", json!({"steps": [{"id": "1", "text": "Find how spring tides are stored", "status": "completed"}, {"id": "2", "text": "Add neap tides beside them", "status": "running"}, {"id": "3", "text": "Test both", "status": "pending"}]})),
            item("k2", "reasoning", 8, "r2", json!({"text": "Neap tides fall a week after spring tides, so the same table can hold both."})),
            item("w3", "command_execution", 9, "r2", json!({"input": "cargo test tables", "exitCode": 101, "output": "test tables::neap ... FAILED"})),
            item("w4", "file_change", 10, "r2", json!({"fileName": "src/neap.rs", "operation": "create", "additions": 22, "deletions": 0, "status": "running"})),
        ]}}));
    s.rows = rows::build(&t, &s.expanded);
    s.thread = Some(t);
}

fn ask(s: &mut App, item: Value) {
    let t = s.thread.as_mut().expect("the scene opened a thread");
    t.upsert(&item);
    s.rows = rows::build(t, &s.expanded);
}

fn changes(s: &mut App) {
    s.inspector.set_open(true);
    s.panel.tab = Tab::Changes;
    s.panel.diff.set_files(diff::parse("diff --git a/src/tables.rs b/src/tables.rs\n--- a/src/tables.rs\n+++ b/src/tables.rs\n@@ -1,4 +1,6 @@\n use crate::fetch;\n-const SOURCE: &str = \"old\";\n+const NEW: &str = \"new\";\n+const OLD: &str = \"old\";\n \n pub fn read() -> Table {\n"));
}
