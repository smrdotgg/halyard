//! Suggestions while typing: files after `@`, commands after `/`, skills after `$`.

use halyard_core::json::Json;
use rune::{Key, KeyEvent, Tx};
use serde_json::json;

use crate::app::App;

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub insert: String,
    pub label: String,
    pub detail: String,
}

pub struct Suggest {
    pub sign: char,
    /// Where the sign is in the draft, in bytes.
    from: usize,
    pub query: String,
    pub items: Vec<Choice>,
    pub active: usize,
    /// Left with Escape: stays away until the word changes sign.
    hidden: bool,
}

/// The word being typed when it starts with a sign: where it starts, the sign and the rest.
fn word(text: &str, caret: usize) -> Option<(usize, char, &str)> {
    let before = text.get(..caret)?;
    let from = before.rfind(char::is_whitespace).map_or(0, |i| i + before[i..].chars().next().map_or(1, char::len_utf8));
    let word = &before[from..];
    let sign = word.chars().next()?;
    // A command only means something at the start; a path has slashes of its own.
    let fits = match sign {
        '@' => true,
        '/' => from == 0 && !word[1..].contains('/'),
        '$' => word[1..].chars().all(|c| c.is_alphanumeric() || "-_:".contains(c)),
        _ => false,
    };
    fits.then(|| (from, sign, &word[1..]))
}

fn rank(name: &str, query: &str) -> Option<usize> {
    let (n, q) = (name.to_lowercase(), query.to_lowercase());
    n.find(&q)
}

impl App {
    pub fn suggestions(&self) -> Option<&Suggest> {
        self.suggest.as_ref().filter(|s| !s.hidden && !s.items.is_empty())
    }

    /// Looks again after the draft or its caret changed.
    pub fn draft_changed(&mut self) {
        let d = &self.draft().edit;
        let Some((from, sign, query)) = word(&d.text, d.focus) else {
            self.suggest = None;
            return;
        };
        let query = query.to_owned();
        let hidden = self.suggest.as_ref().is_some_and(|s| s.hidden && s.from == from && s.sign == sign);
        let old = self.suggest.take().filter(|s| s.from == from && s.sign == sign);
        let mut items: Vec<(usize, Choice)> = Vec::new();
        let provider = self.provider(self.model().s("instanceId"));
        match sign {
            '/' => {
                for (name, detail) in [("plan", "Plan before changing anything"), ("build", "Leave plan mode")] {
                    items.extend(rank(name, &query).map(|r| (r, Choice { insert: String::new(), label: format!("/{name}"), detail: detail.into() })));
                }
                for c in provider.map_or(&[][..], |p| p.list("slashCommands")) {
                    items.extend(rank(c.s("name"), &query).map(|r| (r, Choice { insert: format!("/{} ", c.s("name")), label: format!("/{}", c.s("name")), detail: c.s("description").into() })));
                }
            }
            '$' => {
                for c in provider.map_or(&[][..], |p| p.list("skills")).iter().filter(|c| c.b("enabled")) {
                    let detail = if c.s("shortDescription").is_empty() { c.s("description") } else { c.s("shortDescription") };
                    items.extend(rank(c.s("name"), &query).map(|r| (r, Choice { insert: format!("${} ", c.s("name")), label: c.s("name").into(), detail: detail.into() })));
                }
            }
            _ => {
                let cwd = self.cwd();
                if !cwd.is_empty() {
                    let asked = query.clone();
                    self.call("projects.searchEntries", json!({"cwd": cwd, "query": query, "limit": 20}), move |s, r, _| {
                        let (Some(g), Ok(v)) = (&mut s.suggest, r) else { return };
                        if g.sign != '@' || g.query != asked {
                            return;
                        }
                        let choice = |e: &serde_json::Value| {
                            let path = e.s("path");
                            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
                            Choice { insert: format!("@{path} "), label: name.into(), detail: dir.into() }
                        };
                        g.items = v.list("entries").iter().map(choice).collect();
                        g.active = 0;
                    });
                }
            }
        }
        items.sort_by_key(|(r, _)| *r);
        let mut items: Vec<Choice> = items.into_iter().map(|(_, c)| c).take(40).collect();
        // The files found for the shorter word stay up until the new ones arrive.
        if sign == '@' {
            items = old.map_or(Vec::new(), |o| o.items);
        }
        self.suggest = Some(Suggest { sign, from, query, items, active: 0, hidden });
    }

    pub fn choose_suggestion(&mut self, at: usize) {
        let Some(g) = self.suggest.take() else { return };
        let Some(c) = g.items.get(at).cloned() else { return };
        if g.sign == '/' && c.insert.is_empty() {
            self.set_plan(c.label == "/plan");
        }
        let d = &mut self.draft_mut().edit;
        let caret = d.focus;
        let text = format!("{}{}{}", &d.text[..g.from], c.insert, &d.text[caret..]);
        *d = rune::TextEdit::new(text);
        d.set_caret(g.from + c.insert.len());
    }

    /// The keys the open list takes from the composer.
    pub fn suggestion_key(&mut self, ev: &KeyEvent, _: &mut Tx) -> bool {
        if self.suggestions().is_none() {
            return false;
        }
        let g = self.suggest.as_mut().expect("a list is open");
        let n = g.items.len();
        match ev.key {
            Key::Down => g.active = (g.active + 1) % n,
            Key::Up => g.active = (g.active + n - 1) % n,
            Key::Escape => g.hidden = true,
            Key::Enter | Key::Tab if !ev.mods.shift => {
                let at = g.active;
                self.choose_suggestion(at);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_a_suggestion_only_where_its_sign_means_something() {
        let at_end = |t: &'static str| word(t, t.len());
        assert_eq!(at_end("look at @src/a"), Some((8, '@', "src/a")));
        assert_eq!(at_end("/pl"), Some((0, '/', "pl")));
        assert_eq!(at_end("see /pl"), None);
        assert_eq!(at_end("/usr/bin"), None);
        assert_eq!(at_end("run $review"), Some((4, '$', "review")));
        assert_eq!(at_end("me@example.com"), None);
        assert_eq!(word("@ab cd", 2), Some((0, '@', "a")));
        assert_eq!(at_end("漢 @x"), Some((4, '@', "x")));
    }
}
