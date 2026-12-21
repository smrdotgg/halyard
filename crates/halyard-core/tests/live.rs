//! Against a real server, when one is given: `HALYARD_LIVE` is a pairing link to a throwaway
//! T3 Code server with a project and the fake agent from `scripts/fake-acp.mjs`. It replaces the
//! server's agent settings, so never point it at one you use.

use std::sync::Arc;
use std::time::{Duration, Instant};

use halyard_core::conn::{Conn, Event};
use halyard_core::json::Json;
use halyard_core::link::{self, Target};
use halyard_core::store::{Shell, Thread};
use halyard_core::{api, time, uuid};
use serde_json::{Value, json};

struct Client {
    conn: Conn,
    shell: Shell,
    thread: Thread,
    shell_id: u64,
    thread_id: u64,
}

impl Client {
    /// Takes events in until `done`, which sees every reply too.
    fn until(&mut self, what: &str, mut done: impl FnMut(&Client, Option<(u64, &Result<Value, String>)>) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            let mut reply = None;
            match self.conn.events.recv_timeout(Duration::from_millis(200)) {
                Ok(Event::Item { id, value }) if id == self.shell_id => self.shell.apply(&value),
                Ok(Event::Item { id, value }) if id == self.thread_id => assert!(self.thread.apply(&value), "lost track at {value}"),
                Ok(Event::Reply { id, result }) => reply = Some((id, result)),
                Ok(Event::Blocked(why)) => panic!("{why}"),
                _ => {}
            }
            if done(self, reply.as_ref().map(|(id, r)| (*id, r))) {
                return;
            }
        }
        panic!("never happened: {what}");
    }

    fn call(&mut self, tag: &str, payload: Value) -> Value {
        let sent = self.conn.call(tag, payload);
        let mut got = Value::Null;
        self.until(tag, |_, r| match r {
            Some((id, r)) if id == sent => {
                got = r.clone().unwrap_or_else(|e| panic!("{tag}: {e}"));
                true
            }
            _ => false,
        });
        got
    }

    fn send(&mut self, text: &str) {
        let id = self.thread.id.clone();
        self.call("orchestration.dispatchCommand", json!({"type": "message.dispatch", "commandId": uuid(), "threadId": id, "messageId": uuid(), "text": text, "attachments": [],
            "createdBy": "user", "creationSource": "web", "dispatchMode": {"type": "start_immediately"}, "deliveryIntent": "auto"}));
    }

    fn idle(&self) -> bool {
        self.thread.active_run().is_none() && !self.thread.runs.is_empty()
    }
}

#[test]
fn a_whole_conversation_with_a_real_server() {
    let Ok(given) = std::env::var("HALYARD_LIVE") else { return };
    let Ok(Target::Pairing { base, code }) = link::parse(&given) else { panic!("not a pairing link") };
    let server = api::pair(&base, &base, &code, None).unwrap();
    assert!(matches!(api::pair(&base, &base, &code, None), Err(api::Error::Auth(_))), "a code works once");

    let mut c = Client { conn: Conn::start(server.clone(), Arc::new(|| {})), shell: Shell::default(), thread: Thread::default(), shell_id: 0, thread_id: 0 };
    loop {
        if let Event::Online { .. } = c.conn.events.recv_timeout(Duration::from_secs(20)).unwrap() {
            break;
        }
    }
    c.shell_id = c.conn.stream("orchestration.subscribeShell", json!({"requestCompletionMarker": true, "omitIdleSubagents": true, "acceptShellDeltas": true}));
    c.until("the shell loads", |c, _| c.shell.ready);
    if c.shell.projects.is_empty() {
        let root = std::env::var("HALYARD_LIVE_ROOT").unwrap();
        c.call("projects.mutate", json!({"type": "project.create", "commandId": uuid(), "projectId": uuid(), "title": "Demo", "workspaceRoot": root}));
        c.until("the project is listed", |c, _| !c.shell.projects.is_empty());
    }
    let project = c.shell.projects.values().next().expect("the server has a project").clone();

    let node = std::env::var("HALYARD_NODE").unwrap();
    let agent = std::env::var("HALYARD_FAKE_AGENT").unwrap();
    c.call("server.updateSettings", json!({"patch": {"providerInstances": {"fake-acp": {"driver": "acpRegistry", "displayName": "Fake Agent", "enabled": true, "config": {"source": "local", "commandPath": node, "commandArgs": [agent]}}}}}));

    let thread = uuid();
    c.call("orchestration.launchThread", json!({"commandId": uuid(), "threadId": thread, "projectId": project.s("id"), "title": "Live test", "generateTitle": false,
        "modelSelection": {"instanceId": "fake-acp", "model": "fake-1"}, "runtimeMode": "approval-required", "interactionMode": "default",
        "workspaceStrategy": {"type": "root"}, "initialMessage": {"text": "tool please", "attachments": []}}));
    c.thread = Thread::new(&thread);
    c.thread_id = c.conn.stream("orchestration.subscribeThread", json!({"threadId": thread, "requestCompletionMarker": true, "acceptBoundedSnapshot": true, "acceptTextDeltas": true, "acceptPrunedOffWindowMessages": true}));
    c.until("the first turn ends", |c, _| c.idle());
    c.until("it is listed", |c, _| c.shell.threads.contains_key(&thread));
    let kinds: Vec<&str> = c.thread.items.iter().map(|i| i.kind()).collect();
    assert!(kinds.contains(&"user_message") && kinds.contains(&"assistant_message"), "{kinds:?}");
    println!("kinds {kinds:?}");

    c.send("approve this");
    c.until("it asks", |c, _| c.thread.pending().is_some());
    let request = c.thread.pending().unwrap().raw.s("requestId").to_owned();
    c.call("orchestration.dispatchCommand", json!({"type": "runtime-request.respond", "commandId": uuid(), "threadId": thread, "requestId": request, "decision": "accept"}));
    c.until("the answer is taken", |c, _| c.thread.pending().is_none() && c.idle());

    c.send("slow one");
    c.until("it runs", |c, _| c.thread.active_run().is_some_and(|r| r.s("status") == "running"));
    let run = c.thread.active_run().unwrap().s("id").to_owned();
    c.call("orchestration.dispatchCommand", json!({"type": "run.interrupt", "commandId": uuid(), "threadId": thread, "runId": run, "holdQueue": true}));
    c.until("it stops", |c, _| c.idle());

    let until = time::iso(time::now_ms() + 3_600_000);
    c.call("orchestration.dispatchCommand", json!({"type": "thread.snooze", "commandId": uuid(), "threadId": thread, "snoozedUntil": until}));
    c.until("it is snoozed", |c, _| c.shell.threads[&thread].0.s("snoozedUntil") == until);

    let up = c.call("attachments.createUploadUrl", json!({"type": "file", "name": "a.txt", "mimeType": "text/plain", "sizeBytes": 5}));
    api::upload(&base, up.s("relativeUrl"), "text/plain", b"hello").unwrap();
    let page = c.call("projects.searchEntries", json!({"cwd": project.s("workspaceRoot"), "query": "", "limit": 20}));
    assert!(!page.list("entries").is_empty());
    if let Ok(to) = std::env::var("HALYARD_CAPTURE") {
        let refs = c.call("vcs.listRefs", json!({"cwd": project.s("workspaceRoot")}));
        let diff = c.call("review.getDiffPreview", json!({"cwd": project.s("workspaceRoot")}));
        let files = c.call("projects.listEntries", json!({"cwd": project.s("workspaceRoot")}));
        let items: Vec<&Value> = c.thread.items.iter().map(|i| &i.raw).collect();
        let row = &c.shell.threads[&thread].0;
        std::fs::write(to, serde_json::to_string_pretty(&json!({"items": items, "runs": c.thread.runs, "checkpoints": c.thread.checkpoints, "requests": c.thread.requests, "thread": c.thread.raw, "row": row, "project": project, "refs": refs, "diff": diff, "files": files, "upload": up, "entries": page})).unwrap()).unwrap();
    }
}
