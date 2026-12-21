//! What the panel beside the conversation holds: changes, the server's files, the plan.

use std::collections::HashSet;

use halyard_core::json::Json;
use rune_kit::diff::{self, DiffState};
use serde_json::{Value, json};

use crate::app::App;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tab {
    #[default]
    Changes,
    Files,
    Plan,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Scope {
    /// Not committed yet.
    #[default]
    Uncommitted,
    /// Since the thread began.
    Thread,
    /// One turn, by its number.
    Turn(i64),
}

#[derive(Default)]
pub struct Panel {
    pub tab: Tab,
    pub scope: Scope,
    pub diff: DiffState,
    pub loading: bool,
    pub note: String,
    /// What is shown no longer matches the server.
    pub stale: bool,
    pub git_busy: bool,
    asked: u64,
    pub files: Vec<Value>,
    pub open_dirs: HashSet<String>,
    pub file: Option<(String, String)>,
}

impl Panel {
    /// Forgets the thread it was about, keeping how it was set up.
    pub fn clear(&mut self) {
        *self = Panel { tab: self.tab, asked: self.asked + 1, stale: true, ..Panel::default() };
    }

    /// The files to list: those whose folders are all open.
    pub fn visible_files(&self) -> Vec<(&str, bool, usize)> {
        let shown = |path: &str| path.match_indices('/').all(|(i, _)| self.open_dirs.contains(&path[..i]));
        self.files.iter().map(|f| (f.s("path"), f.s("kind") == "directory", f.s("path").matches('/').count())).filter(|(p, _, _)| shown(p)).collect()
    }
}

/// Orders paths as a tree: folders before files, each followed by what is in it.
fn tree_key(e: &Value) -> Vec<(bool, String)> {
    let path = e.s("path");
    let n = path.matches('/').count();
    path.split('/').enumerate().map(|(i, part)| (i == n && e.s("kind") != "directory", part.to_lowercase())).collect()
}

impl App {
    pub fn show_panel(&mut self, tab: Tab) {
        self.inspector.set_open(true);
        self.panel.tab = tab;
        self.panel.stale = true;
        self.refresh_panel();
    }

    pub fn toggle_panel(&mut self) {
        self.inspector.toggle();
        self.refresh_panel();
    }

    pub fn show_scope(&mut self, scope: Scope) {
        self.panel.scope = scope;
        self.show_panel(Tab::Changes);
    }

    pub fn refresh_panel(&mut self) {
        if !self.inspector.is_open() || !self.panel.stale || !self.online() {
            return;
        }
        self.refresh_vcs();
        let cwd = self.cwd();
        self.panel.asked += 1;
        let asked = self.panel.asked;
        match self.panel.tab {
            Tab::Plan => {}
            Tab::Files if !cwd.is_empty() => {
                self.panel.stale = false;
                self.call("projects.listEntries", json!({"cwd": cwd}), move |s, r, _| {
                    if s.panel.asked != asked {
                        return;
                    }
                    match r {
                        Ok(v) => {
                            s.panel.files = v.list("entries").to_vec();
                            s.panel.files.sort_by_cached_key(tree_key);
                            s.panel.note = if v.b("truncated") { "Too many files to list them all".into() } else { String::new() };
                        }
                        Err(e) => s.panel.note = e,
                    }
                });
            }
            Tab::Files => {}
            Tab::Changes => {
                let thread = self.thread_id().to_owned();
                let turns = self.thread.as_ref().map_or(0, |t| t.turns());
                let (tag, payload) = match self.panel.scope {
                    Scope::Uncommitted if cwd.is_empty() => return,
                    Scope::Uncommitted => ("review.getDiffPreview", json!({"cwd": cwd})),
                    _ if thread.is_empty() => return,
                    Scope::Thread => ("orchestration.getFullThreadDiff", json!({"threadId": thread, "toTurnCount": turns})),
                    Scope::Turn(n) => ("orchestration.getTurnDiff", json!({"threadId": thread, "fromTurnCount": n - 1, "toTurnCount": n})),
                };
                self.panel.stale = false;
                self.panel.loading = true;
                self.call(tag, payload, move |s, r, _| {
                    if s.panel.asked != asked {
                        return;
                    }
                    s.panel.loading = false;
                    let text = match r {
                        Err(e) => {
                            s.panel.note = e;
                            s.panel.diff = DiffState::new(Vec::new());
                            return;
                        }
                        Ok(v) if v.has("sources") => v.list("sources").iter().find(|x| x.s("kind") == "working-tree").map_or(String::new(), |x| x.s("diff").into()),
                        Ok(v) if !v.list("repositories").is_empty() => v.list("repositories").iter().map(|x| x.s("diff")).collect::<Vec<_>>().join("\n"),
                        Ok(v) => v.s("diff").to_owned(),
                    };
                    s.panel.note.clear();
                    s.spawn(
                        move || diff::parse(&text),
                        move |s, files, _| {
                            if s.panel.asked == asked {
                                s.panel.diff.set_files(files);
                                s.panel.diff.set_wrap(true);
                            }
                        },
                    );
                });
            }
        }
    }

    pub fn open_file(&mut self, path: &str) {
        let (cwd, path) = (self.cwd(), path.to_owned());
        // An absolute path inside the project, as an agent writes them.
        let path = path.strip_prefix(&format!("{cwd}/")).map_or(path.clone(), str::to_owned);
        self.inspector.set_open(true);
        if self.panel.tab != Tab::Files {
            self.panel.tab = Tab::Files;
            self.panel.stale = true;
            self.refresh_panel();
        }
        self.panel.file = Some((path.clone(), String::new()));
        self.call("projects.readFile", json!({"cwd": cwd, "relativePath": path}), move |s, r, _| {
            let Some((open, text)) = &mut s.panel.file else { return };
            if *open != path {
                return;
            }
            match r {
                Ok(v) => *text = if v.s("contents").is_empty() { v.s("content").into() } else { v.s("contents").into() },
                Err(e) => {
                    s.panel.file = None;
                    s.toast(e, true);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_read_as_a_tree_with_closed_folders_hidden() {
        let e = |p: &str, k: &str| json!({"path": p, "kind": k});
        let mut p = Panel { files: vec![e("a.md", "file"), e("src/b.rs", "file"), e("src/a", "directory"), e("src", "directory"), e("src/a/c.rs", "file")], ..Panel::default() };
        p.files.sort_by_cached_key(tree_key);
        let names = |p: &Panel| p.visible_files().iter().map(|f| f.0.to_owned()).collect::<Vec<_>>();
        assert_eq!(names(&p), ["src", "a.md"]);
        p.open_dirs.insert("src".into());
        assert_eq!(names(&p), ["src", "src/a", "src/b.rs", "a.md"]);
    }
}
