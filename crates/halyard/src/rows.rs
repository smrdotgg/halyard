//! The open thread as the lines the timeline draws: messages, and the work between them folded.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use halyard_core::json::Json;
use halyard_core::store::Thread;
use halyard_core::time;

/// How many steps of a running turn stay in view.
const LIVE: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Loads the page before this one.
    Older,
    User(usize),
    Reply(usize),
    /// Steps the agent took, by their place in the thread. `hidden` are the earlier ones.
    Work { steps: Vec<usize>, hidden: usize },
    /// A finished turn's steps behind one line.
    Fold { open: bool, steps: usize, took: i64, stopped: bool },
    Plan(usize),
    Todo(usize),
    Files(usize),
    Notice(usize),
    /// A question or approval that was dealt with.
    Settled(usize),
    Working { since: i64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowSpec {
    pub key: String,
    /// Changes whenever the row has to be drawn again.
    pub version: u64,
    pub kind: Kind,
}

fn is_work(kind: &str) -> bool {
    matches!(kind, "command_execution" | "file_change" | "file_search" | "web_search" | "dynamic_tool" | "reasoning" | "subagent")
}

fn kind_of(kind: &str, at: usize) -> Option<Kind> {
    Some(match kind {
        "user_message" => Kind::User(at),
        "assistant_message" => Kind::Reply(at),
        "proposed_plan" => Kind::Plan(at),
        "todo_list" => Kind::Todo(at),
        "checkpoint" => Kind::Files(at),
        "error" | "system_notice" | "compaction" | "handoff" | "fork" | "thread_created" | "run_interrupt_result" => Kind::Notice(at),
        "approval_request" | "user_input_request" => Kind::Settled(at),
        _ => return None,
    })
}

pub fn build(t: &Thread, open: &HashSet<String>) -> Vec<RowSpec> {
    let mut rows: Vec<RowSpec> = Vec::new();
    if !t.cursor.is_empty() {
        rows.push(RowSpec { key: "older".into(), version: t.loading_history.into(), kind: Kind::Older });
    }
    let pending = t.pending().map(|i| i.id().to_owned());
    let shown: Vec<usize> = (0..t.items.len())
        .filter(|&i| {
            let item = &t.items[i];
            let empty = match item.kind() {
                "reasoning" | "assistant_message" => item.raw.s("text").trim().is_empty() && !item.raw.has("textOmitted") && item.raw.list("attachments").is_empty(),
                "checkpoint" => item.raw.list("files").is_empty() && !item.raw.b("filesOmitted"),
                _ => false,
            };
            !empty && t.shows(item) && pending.as_deref() != Some(item.id())
        })
        .collect();
    let version = |steps: &[usize], extra: u64| {
        let mut h = DefaultHasher::new();
        extra.hash(&mut h);
        for &i in steps {
            (t.items[i].rev, open.contains(t.items[i].id())).hash(&mut h);
        }
        h.finish()
    };
    let active = t.active_run().map(|r| r.s("id").to_owned());

    let mut from = 0;
    while from < shown.len() {
        // A turn: every row in a line that belongs to the same run.
        let run = t.items[shown[from]].raw.s("runId");
        let mut to = from + 1;
        while to < shown.len() && t.items[shown[to]].raw.s("runId") == run {
            to += 1;
        }
        let turn = &shown[from..to];
        from = to;
        let live = active.as_deref() == Some(run);
        let last_reply = turn.iter().rposition(|&i| t.items[i].kind() == "assistant_message");
        let mut folded: Vec<usize> = Vec::new();
        if !live && let Some(end) = last_reply {
            folded = turn[..end].iter().copied().filter(|&i| is_work(t.items[i].kind()) || t.items[i].kind() == "assistant_message").collect();
        }
        let fold = format!("fold:{run}");
        let unfolded = open.contains(&fold);
        let mut told = false;
        let mut steps: Vec<usize> = Vec::new();
        let flush = |steps: &mut Vec<usize>, rows: &mut Vec<RowSpec>| {
            if steps.is_empty() {
                return;
            }
            let key = format!("work:{}", t.items[steps[0]].id());
            let all = open.contains(&key);
            let hidden = if live && !all { steps.len().saturating_sub(LIVE) } else { 0 };
            rows.push(RowSpec { key, version: version(steps, hidden as u64), kind: Kind::Work { steps: std::mem::take(steps), hidden } });
        };
        for &i in turn {
            let item = &t.items[i];
            if folded.contains(&i) {
                if !told {
                    told = true;
                    let r = t.runs.get(run);
                    let at = |k: &str| r.and_then(|r| time::parse(r.s(k)));
                    let took = at("completedAt").zip(at("startedAt")).map_or(0, |(b, a)| (b - a).max(0));
                    let stopped = r.is_some_and(|r| r.s("status") == "interrupted");
                    rows.push(RowSpec { key: fold.clone(), version: version(&[], u64::from(unfolded) + 2 * took as u64), kind: Kind::Fold { open: unfolded, steps: folded.len(), took, stopped } });
                }
                if !unfolded {
                    continue;
                }
            }
            if is_work(item.kind()) {
                steps.push(i);
                continue;
            }
            let Some(kind) = kind_of(item.kind(), i) else { continue };
            flush(&mut steps, &mut rows);
            rows.push(RowSpec { key: item.id().into(), version: version(&[i], live.into()), kind });
        }
        flush(&mut steps, &mut rows);
    }
    if let Some(run) = t.active_run()
        && pending.is_none()
    {
        let since = ["startedAt", "requestedAt"].iter().find_map(|k| time::parse(run.s(k))).unwrap_or(0);
        rows.push(RowSpec { key: "working".into(), version: since as u64, kind: Kind::Working { since } });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn thread(status: &str) -> Thread {
        let item = |id: &str, kind: &str, n: i64| json!({"visibility": "local", "item": {"id": id, "type": kind, "ordinal": n, "runId": "r", "text": id, "input": id}});
        let items: Vec<Value> = vec![
            item("ask", "user_message", 1),
            item("think", "reasoning", 2),
            item("ls", "command_execution", 3),
            item("note", "assistant_message", 4),
            item("edit", "file_change", 5),
            item("done", "assistant_message", 6),
        ];
        let mut t = Thread::new("t");
        t.apply(&json!({"kind": "snapshot", "projection": {"thread": {"id": "t"}, "visibleTurnItems": items,
            "runs": [{"id": "r", "status": status, "startedAt": "2026-01-01T00:00:00.000Z", "completedAt": "2026-01-01T00:00:09.000Z"}]}}));
        t
    }
    fn keys(rows: &[RowSpec]) -> Vec<&str> {
        rows.iter().map(|r| r.key.as_str()).collect()
    }

    #[test]
    fn a_finished_turn_folds_to_its_answer() {
        let t = thread("completed");
        let rows = build(&t, &HashSet::new());
        assert_eq!(keys(&rows), ["ask", "fold:r", "done"]);
        assert_eq!(rows[1].kind, Kind::Fold { open: false, steps: 4, took: 9000, stopped: false });
        let open = HashSet::from(["fold:r".to_owned()]);
        assert_eq!(keys(&build(&t, &open)), ["ask", "fold:r", "work:think", "note", "work:edit", "done"]);
    }

    #[test]
    fn a_running_turn_shows_its_steps() {
        assert_eq!(keys(&build(&thread("running"), &HashSet::new())), ["ask", "work:think", "note", "work:edit", "done", "working"]);
    }

    #[test]
    fn a_row_is_drawn_again_only_when_it_changed() {
        let mut t = thread("running");
        let before = build(&t, &HashSet::new());
        t.apply(&json!({"kind": "text-delta", "target": "turn-item", "id": "done", "offset": 4, "chunk": "!"}));
        let after = build(&t, &HashSet::new());
        let changed: Vec<&str> = before.iter().zip(&after).filter(|(a, b)| a.version != b.version).map(|(a, _)| a.key.as_str()).collect();
        assert_eq!(changed, ["done"]);
    }
}
