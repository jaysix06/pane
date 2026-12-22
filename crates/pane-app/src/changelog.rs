//! What changed in each version: CHANGELOG.md, carried in the program so it
//! shows without a connection. After an update the UI opens it on what is
//! new since the version last run (`Settings::seen_version`); About opens it
//! whole; and an update on offer shows its GitHub notes the same way.
//!
//! Published as `shared("changelog")`: `{ entries, fresh, from }`, `fresh`
//! being how many of the first entries are new (0: nothing to announce).

use serde_json::{Value as Json, json};
use zgx_script::{ScriptHost, Value};

use crate::app::{self, AppRef};
use crate::updates::{current, parse_version};

const TEXT: &str = include_str!("../../../CHANGELOG.md");

/// A heading's items. `name` is an item's bold opening, `depth` 0 for a
/// plain paragraph, 1 for a list item, 2 for one inside another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub text: String,
    pub depth: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    pub intro: String,
    pub sections: Vec<(String, Vec<Item>)>,
}

fn plain(s: &str) -> String {
    s.replace("**", "").replace('`', "").trim().to_string()
}

/// Reads the markdown Pane's notes are written in. How to install, which
/// GitHub's notes end with, is left out.
pub fn parse_notes(markdown: &str) -> Notes {
    let mut notes = Notes::default();
    let mut skipping = false;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if let Some(title) = trimmed.strip_prefix("## ") {
            let title = plain(title);
            skipping = title.starts_with("Install /") || title == "Install";
            if !skipping {
                notes.sections.push((title, Vec::new()));
            }
            continue;
        }
        if skipping || trimmed.is_empty() {
            continue;
        }
        let (body, depth) = match trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            Some(rest) => (rest, if line.starts_with([' ', '\t']) { 2 } else { 1 }),
            None => (trimmed, 0),
        };
        let Some((_, items)) = notes.sections.last_mut() else {
            if !notes.intro.is_empty() {
                notes.intro.push(' ');
            }
            notes.intro.push_str(&plain(body));
            continue;
        };
        let (name, text) = match body.strip_prefix("**").and_then(|r| r.split_once("**")) {
            Some((name, text)) => (plain(name), plain(text)),
            None => (String::new(), plain(body)),
        };
        items.push(Item { name, text, depth });
    }
    notes.sections.retain(|(_, items)| !items.is_empty());
    notes
}

/// The changelog's versions, as (number, date, notes), newest first.
fn versions(text: &str) -> Vec<(String, String, Notes)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("# ") {
            let (number, date) = head.trim().split_once(' ').unwrap_or((head.trim(), ""));
            out.push((number.into(), date.trim().into(), String::new()));
        } else if let Some((_, _, body)) = out.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    out.into_iter().map(|(n, d, body)| (n, d, parse_notes(&body))).collect()
}

/// How many of `numbers` (newest first, none above `now`) are new to
/// someone who last ran `seen`. "" is a Pane from before it kept track: only
/// this version is new to them, as far as anyone can tell.
fn fresh(numbers: &[&str], seen: &str, now: &str) -> usize {
    match parse_version(seen) {
        Some(seen) => numbers.iter().take_while(|n| parse_version(n) > Some(seen)).count(),
        None => usize::from(numbers.first().is_some_and(|n| parse_version(n) == parse_version(now))),
    }
}

pub fn notes_json(version: &str, date: &str, notes: &Notes) -> Json {
    json!({
        "version": version,
        "date": date,
        "intro": notes.intro,
        "sections": notes.sections.iter().map(|(title, items)| json!({
            "title": title,
            "items": items.iter().map(|i| json!({ "name": i.name, "text": i.text, "depth": i.depth })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// Publishes the changelog, and notes that this version has been run.
/// `first_run`: Pane has no settings yet, so nothing is new to this person.
pub fn start(host: &ScriptHost, app: &AppRef, first_run: bool) {
    let now = current();
    let seen = app.borrow().settings.seen_version.clone();
    let mut all = versions(TEXT);
    all.retain(|(n, ..)| parse_version(n) <= parse_version(&now));
    let numbers: Vec<&str> = all.iter().map(|(n, ..)| n.as_str()).collect();
    let fresh = if first_run { 0 } else { fresh(&numbers, &seen, &now) };
    let entries: Vec<Json> = all.iter().map(|(n, d, notes)| notes_json(n, d, notes)).collect();
    host.shared("changelog", Value::Nil)
        .set(app::json_to_value(&json!({ "entries": entries, "fresh": fresh, "from": seen, "current": now })));
    if seen != now {
        app::set_setting(app, "seen_version", json!(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_notes() {
        let n = parse_notes(
            "A line\r\nabout it.\r\n\r\n## New\r\n- **Tabs.** Use `Ctrl+T`.\r\n  - **Inside:** more.\r\n- Plain.\r\n\r\n## Turn it on\r\nA paragraph.\r\n\r\n## Install / update\r\nRun it.\r\n",
        );
        assert_eq!(n.intro, "A line about it.");
        assert_eq!(n.sections.len(), 2, "how to install is left out");
        let new = &n.sections[0].1;
        assert_eq!(new[0], Item { name: "Tabs.".into(), text: "Use Ctrl+T.".into(), depth: 1 });
        assert_eq!((new[1].name.as_str(), new[1].depth), ("Inside:", 2));
        assert_eq!((new[2].name.as_str(), new[2].text.as_str()), ("", "Plain."));
        assert_eq!(n.sections[1].1[0].depth, 0);
    }

    #[test]
    fn announces_only_what_is_new() {
        let all = ["0.5.0", "0.4.1", "0.4.0"];
        assert_eq!(fresh(&all, "0.4.0", "0.5.0"), 2, "every version skipped over");
        assert_eq!(fresh(&all, "0.5.0", "0.5.0"), 0, "already seen");
        assert_eq!(fresh(&all, "", "0.5.0"), 1, "from a Pane that didn't keep track");
        assert_eq!(fresh(&all, "", "0.5.1"), 0, "a version without notes");
        assert_eq!(fresh(&all[1..], "0.5.0", "0.4.1"), 0, "gone back to an older one");
    }

    #[test]
    fn the_changelog_covers_this_version() {
        let all = versions(TEXT);
        let this = all.iter().find(|(n, ..)| n == env!("CARGO_PKG_VERSION"));
        assert!(this.is_some_and(|(.., notes)| !notes.sections.is_empty()), "add this version to CHANGELOG.md");
        assert!(all.windows(2).all(|w| parse_version(&w[0].0) > parse_version(&w[1].0)), "newest first");
    }
}
