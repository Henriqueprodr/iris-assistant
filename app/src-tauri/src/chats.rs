//! Conversations, each kept as its own file (chats/<id>.json) so you can go back to an
//! earlier one. A chat also carries how it works: Assist or Full Access, memory on or off,
//! the project it belongs to and the skills attached to it.

use crate::paths;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
pub struct ChatItem {
    pub user: bool,
    pub text: String,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub next: Vec<String>,
    pub at: DateTime<Local>,
    /// A screenshot went with this question.
    #[serde(default)]
    pub screen: bool,
}

/// How far the assistant may go in a chat.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Access {
    /// Looks, answers, points and guides; never operates the Mac.
    #[default]
    Assist,
    /// Computer use: operates the Mac itself.
    FullAccess,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Chat {
    pub id: String,
    pub title: String,
    /// The title was written by the model (not just the first words).
    #[serde(default)]
    pub titled: bool,
    pub created: DateTime<Local>,
    pub updated: DateTime<Local>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub access: Access,
    #[serde(default = "yes")]
    pub memory: bool,
    #[serde(default)]
    pub skills: Vec<String>,
    /// Model for this chat (empty = the one in Settings).
    #[serde(default)]
    pub model: String,
    /// Reasoning effort for this chat (empty = the one in Settings).
    #[serde(default)]
    pub effort: String,
    #[serde(default)]
    pub items: Vec<ChatItem>,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Clone)]
pub struct ChatSummary {
    pub id: String,
    pub title: String,
    pub updated: DateTime<Local>,
    pub project: Option<String>,
    pub count: usize,
}

impl Chat {
    pub fn new(access: Access, memory: bool, project: Option<String>, skills: Vec<String>) -> Self {
        let now = Local::now();
        let id = format!("{}-{:04x}", now.format("%Y%m%d-%H%M%S"), rand::random::<u16>());
        Self { id, title: String::new(), titled: false, created: now, updated: now, project, access, memory, skills, model: String::new(), effort: String::new(), items: Vec::new() }
    }

    pub fn summary(&self) -> ChatSummary {
        ChatSummary { id: self.id.clone(), title: self.display_title(), updated: self.updated, project: self.project.clone(), count: self.items.len() }
    }

    /// The title, or the first words of the first question until there is one.
    pub fn display_title(&self) -> String {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        let first = self.items.iter().find(|i| i.user).map(|i| i.text.as_str()).unwrap_or("New chat");
        let t: String = first.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.chars().count() > 40 {
            format!("{}…", t.chars().take(40).collect::<String>().trim_end())
        } else {
            t
        }
    }

    /// Drops the item at `index` and everything after it (an edited question, a regenerated answer).
    pub fn rewind(&mut self, index: usize) {
        self.items.truncate(index.min(self.items.len()));
    }

    /// The question an answer at `index` replied to: (its index, its text).
    pub fn question_before(&self, index: usize) -> Option<(usize, String)> {
        self.items.iter().enumerate().take(index.min(self.items.len())).rev().find(|(_, i)| i.user).map(|(k, i)| (k, i.text.clone()))
    }

    pub fn save(&self) {
        if self.items.is_empty() {
            // an empty chat isn't worth a file (and one edited back to nothing loses its file)
            let _ = std::fs::remove_file(path(&self.id));
            return;
        }
        let _ = std::fs::create_dir_all(dir());
        if let Ok(t) = serde_json::to_string(self) {
            let tmp = dir().join(format!(".{}.tmp", self.id));
            if std::fs::write(&tmp, t).is_ok() {
                let _ = std::fs::rename(&tmp, path(&self.id));
            }
        }
    }
}

pub fn dir() -> PathBuf {
    paths::data_dir().join("chats")
}

fn path(id: &str) -> PathBuf {
    dir().join(format!("{}.json", id.replace(['/', '\\'], "")))
}

pub fn load(id: &str) -> Option<Chat> {
    std::fs::read_to_string(path(id)).ok().and_then(|t| serde_json::from_str(&t).ok())
}

/// Every saved chat, newest first.
pub fn load_all() -> Vec<Chat> {
    let mut v: Vec<Chat> = std::fs::read_dir(dir())
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
                .filter_map(|e| std::fs::read_to_string(e.path()).ok())
                .filter_map(|t| serde_json::from_str(&t).ok())
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a: &Chat, b: &Chat| b.updated.cmp(&a.updated));
    v
}

pub fn delete(id: &str) {
    let _ = std::fs::remove_file(path(id));
}

/// The single chat.json from before chats had their own files becomes the first chat.
pub fn migrate_legacy() {
    let old = paths::data_dir().join("chat.json");
    let Ok(t) = std::fs::read_to_string(&old) else { return };
    let items: Vec<ChatItem> = serde_json::from_str(&t).unwrap_or_default();
    if !items.is_empty() {
        let mut c = Chat::new(Access::Assist, true, None, Vec::new());
        c.created = items[0].at;
        c.updated = items.last().map(|i| i.at).unwrap_or(c.created);
        c.id = format!("{}-0000", c.created.format("%Y%m%d-%H%M%S"));
        c.items = items;
        c.save();
    }
    let _ = std::fs::rename(&old, paths::data_dir().join("chat.json.migrated"));
}

/// Prompt for a short chat title.
pub const TITLE_PROMPT: &str = "Write a title for this conversation in 2 to 6 words, like a chat list in a messaging app. \
No quotes, no trailing punctuation, no emoji. Reply with the title only.";

pub fn clean_title(raw: &str) -> String {
    let t = raw.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().trim_matches(['"', '\'', '.', '*', '#', ' ']);
    t.chars().take(60).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(user: bool, text: &str) -> ChatItem {
        ChatItem { user, text: text.into(), notes: vec![], next: vec![], at: Local::now(), screen: false }
    }

    #[test]
    fn rewind_and_regenerate_find_the_right_question() {
        let mut c = Chat::new(Access::Assist, true, None, vec![]);
        c.items = vec![item(true, "a"), item(false, "A"), item(true, "b"), item(false, "B")];
        assert_eq!(c.question_before(3), Some((2, "b".into())));
        assert_eq!(c.question_before(1), Some((0, "a".into())));
        assert_eq!(c.question_before(0), None);
        c.rewind(2);
        assert_eq!(c.items.len(), 2);
        assert_eq!(c.items[1].text, "A");
    }

    #[test]
    fn titles_fall_back_to_the_first_question() {
        let mut c = Chat::new(Access::Assist, true, None, vec![]);
        c.items = vec![item(true, "what is   the weather like in Lisbon today and tomorrow and the day after")];
        assert!(c.display_title().starts_with("what is the weather"));
        assert!(c.display_title().ends_with('…'));
        assert_eq!(clean_title("\"Lisbon weather.\"\n"), "Lisbon weather");
    }
}
