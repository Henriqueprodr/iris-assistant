//! Memory: short notes about the person that carry over between chats, the way Claude Code keeps
//! its memory. Each note is a Markdown file with a little front matter, kept globally
//! (memory/global) or inside a project (projects/<id>/memory). A chat with memory on gets the
//! list of notes plus the few that best match the question (BM25), can read, save and forget
//! notes with tools, and after each answer a quick model call writes down anything new worth
//! keeping. No vector database: for a few hundred notes about one person, curated titled notes
//! and word matching recall as well and need no embeddings service.

use crate::paths;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

pub const KINDS: [&str; 5] = ["user", "preference", "fact", "project", "feedback"];
/// The list of notes in a prompt, at most this many characters.
const INDEX_BUDGET: usize = 4_000;
/// The notes shown in full, at most this many characters together.
const BODIES_BUDGET: usize = 3_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Note {
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub updated: DateTime<Local>,
    pub uses: u32,
    pub body: String,
    /// "" for global, otherwise the project id.
    pub scope: String,
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(60).collect()
}

pub fn dir(scope: &str) -> PathBuf {
    if scope.is_empty() {
        paths::data_dir().join("memory").join("global")
    } else {
        crate::projects::dir(scope).join("memory")
    }
}

fn file(scope: &str, name: &str) -> PathBuf {
    dir(scope).join(format!("{}.md", slug(name)))
}

fn parse(text: &str, scope: &str) -> Option<Note> {
    let rest = text.strip_prefix("---\n")?;
    let end = rest.find("\n---")?;
    let (head, body) = (&rest[..end], rest[end + 4..].trim_start_matches('\n'));
    let mut f: HashMap<&str, &str> = HashMap::new();
    for l in head.lines() {
        if let Some((k, v)) = l.split_once(':') {
            f.insert(k.trim(), v.trim());
        }
    }
    Some(Note {
        name: f.get("name").map(|s| slug(s)).filter(|s| !s.is_empty())?,
        description: f.get("description").unwrap_or(&"").to_string(),
        kind: f.get("type").unwrap_or(&"fact").to_string(),
        updated: f.get("updated").and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Local)).unwrap_or_else(Local::now),
        uses: f.get("uses").and_then(|s| s.parse().ok()).unwrap_or(0),
        body: body.trim_end().to_string(),
        scope: scope.to_string(),
    })
}

fn render(n: &Note) -> String {
    let one = |s: &str| s.replace('\n', " ");
    format!(
        "---\nname: {}\ndescription: {}\ntype: {}\nupdated: {}\nuses: {}\n---\n{}\n",
        n.name,
        one(&n.description),
        n.kind,
        n.updated.to_rfc3339(),
        n.uses,
        n.body.trim_end()
    )
}

pub fn load(scope: &str) -> Vec<Note> {
    let mut v: Vec<Note> = std::fs::read_dir(dir(scope))
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
                .filter_map(|e| std::fs::read_to_string(e.path()).ok().and_then(|t| parse(&t, scope)))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.uses.cmp(&a.uses).then(b.updated.cmp(&a.updated)));
    v
}

/// Global notes, plus the project's when there is one.
pub fn load_for(project: Option<&str>) -> Vec<Note> {
    let mut v = load("");
    if let Some(p) = project {
        v.extend(load(p));
    }
    v
}

pub fn save(n: &Note) -> Result<(), String> {
    let name = slug(&n.name);
    if name.is_empty() {
        return Err("A memory needs a name.".into());
    }
    let _ = std::fs::create_dir_all(dir(&n.scope));
    let mut n = n.clone();
    n.name = name;
    std::fs::write(file(&n.scope, &n.name), render(&n)).map_err(|e| e.to_string())
}

pub fn forget(scope: &str, name: &str) -> bool {
    std::fs::remove_file(file(scope, name)).is_ok()
}

pub fn forget_all(scope: &str) {
    let _ = std::fs::remove_dir_all(dir(scope));
}

pub fn find(project: Option<&str>, name: &str) -> Option<Note> {
    let name = slug(name);
    load_for(project).into_iter().find(|n| n.name == name)
}

fn bump(n: &Note) {
    let mut n = n.clone();
    n.uses += 1;
    let _ = std::fs::write(file(&n.scope, &n.name), render(&n));
}

// ---------------------------------------------------------------- recall

const STOP: &[&str] = &[
    "the", "a", "an", "and", "or", "of", "to", "in", "on", "for", "is", "are", "was", "it", "my", "me", "i", "you", "your", "with", "at", "this",
    "that", "what", "how", "do", "does", "be", "can", "could", "would", "should", "about", "from", "as", "by", "so", "if", "just", "please",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1 && !STOP.contains(w))
        .map(str::to_string)
        .collect()
}

/// The notes that best match `query` (BM25 over name, description and body; name and
/// description count twice), best first, at most `k`.
pub fn search<'a>(notes: &'a [Note], query: &str, k: usize) -> Vec<&'a Note> {
    let q = words(query);
    if q.is_empty() || notes.is_empty() {
        return Vec::new();
    }
    let docs: Vec<Vec<String>> = notes
        .iter()
        .map(|n| {
            let head = format!("{} {}", n.name.replace('-', " "), n.description);
            let mut w = words(&head);
            w.extend(words(&head));
            w.extend(words(&n.body));
            w
        })
        .collect();
    let avg = docs.iter().map(Vec::len).sum::<usize>() as f64 / docs.len() as f64;
    let n = docs.len() as f64;
    let mut scored: Vec<(f64, usize)> = docs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let mut score = 0.0;
            for t in &q {
                let df = docs.iter().filter(|x| x.contains(t)).count() as f64;
                if df == 0.0 {
                    continue;
                }
                let tf = d.iter().filter(|w| *w == t).count() as f64;
                let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
                score += idf * tf * 2.2 / (tf + 1.2 * (0.25 + 0.75 * d.len() as f64 / avg.max(1.0)));
            }
            (score, i)
        })
        .filter(|(s, _)| *s > 0.0)
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().take(k).map(|(_, i)| &notes[i]).collect()
}

/// One line per note: "[global] name (type): description".
pub fn index(notes: &[Note], budget: usize) -> String {
    let mut out = String::new();
    for n in notes {
        let line = format!("- [{}] {} ({}): {}\n", if n.scope.is_empty() { "global" } else { "project" }, n.name, n.kind, n.description);
        if out.len() + line.len() > budget {
            out.push_str(&format!("- …and {} more (use memory_search)\n", notes.len() - out.lines().count()));
            break;
        }
        out.push_str(&line);
    }
    out
}

/// The MEMORY part of the system prompt for a chat with memory on.
/// The notes that best match a question, in full, to go with the question itself. They're kept
/// out of the system prompt so that stays the same from one question to the next and is cached.
pub fn relevant_block(project: Option<&str>, question: &str) -> String {
    let notes = load_for(project);
    let best = search(&notes, question, 4);
    if best.is_empty() {
        return String::new();
    }
    let mut p = String::from("<memory_relevant>\nYour notes that look most relevant to this question, in full:\n");
    let mut used = 0;
    for n in best {
        if used + n.body.len() > BODIES_BUDGET {
            break;
        }
        used += n.body.len();
        p.push_str(&format!("<memory name=\"{}\">\n{}\n</memory>\n", n.name, n.body));
        bump(n);
    }
    p.push_str("</memory_relevant>\n\n");
    p
}

/// The memory part of the system prompt. With an empty `question` the matching notes are left
/// out (they come with the question instead, see `relevant_block`).
pub fn prompt_section(project: Option<&str>, question: &str, tools: bool) -> String {
    let notes = load_for(project);
    let mut p = String::from("\n\nMEMORY\nYou remember things about the user across chats.");
    if notes.is_empty() {
        p.push_str(" Nothing is saved yet.");
    } else {
        p.push_str(" What you have noted (name: what it's about):\n");
        p.push_str(&index(&notes, INDEX_BUDGET));
        let best = if question.trim().is_empty() { Vec::new() } else { search(&notes, question, 4) };
        if !best.is_empty() {
            p.push_str("The notes that look most relevant to this question, in full:\n");
            let mut used = 0;
            for n in best {
                if used + n.body.len() > BODIES_BUDGET {
                    break;
                }
                used += n.body.len();
                p.push_str(&format!("<memory name=\"{}\">\n{}\n</memory>\n", n.name, n.body));
                bump(n);
            }
        }
    }
    p.push_str("- Use what you remember naturally, without announcing that you remembered it. Newer things the user says win over old notes.");
    if tools {
        p.push_str(
            "\n- When they ask you to remember or forget something, or tell you a lasting fact or preference about themselves, their setup, people or projects, \
save it with memory_save (scope \"project\" for things that only matter in this project) or remove it with memory_forget. Fix a note that turns out wrong. \
Use memory_search or memory_read for notes not shown in full.",
        );
    }
    p
}

// ---------------------------------------------------------------- learning

/// System prompt for the quick pass after an answer that decides what to remember.
pub const LEARN_PROMPT: &str = "You maintain a personal assistant's long-term memory about its user. You get the notes it already has \
and the latest exchange. Decide whether the exchange contains something worth remembering for future conversations: lasting facts about \
the user (identity, work, people, places), their setup (devices, apps, accounts, files), preferences and dislikes, ongoing projects and goals, \
or feedback on how the assistant should behave. Never save one-off requests, the content of their screen, small talk, secrets like passwords \
or keys, or anything only true for this moment. Prefer updating an existing note over adding a near-duplicate; delete notes the exchange \
proves wrong. Most exchanges need no change.\n\
Reply with JSON only: {\"ops\":[{\"op\":\"add|update|delete\",\"scope\":\"global|project\",\"name\":\"kebab-case-name\",\"type\":\"user|preference|fact|project|feedback\",\"description\":\"one line\",\"body\":\"the note, a few short lines\"}]} \
or {\"ops\":[]}.";

pub fn learn_input(project: Option<&str>, question: &str, answer: &str) -> String {
    let notes = load_for(project);
    format!(
        "Existing notes:\n{}\n{}\nLatest exchange:\nUser: {}\nAssistant: {}",
        if notes.is_empty() { "(none)\n".to_string() } else { index(&notes, 6_000) },
        if project.is_some() { "This chat is inside a project; use scope \"project\" for things that only matter there.\n" } else { "Use scope \"global\".\n" },
        question.chars().take(4_000).collect::<String>(),
        answer.chars().take(4_000).collect::<String>()
    )
}

/// The first JSON object in a model reply.
pub fn json_in(raw: &str) -> Option<Value> {
    let (a, b) = (raw.find('{')?, raw.rfind('}')?);
    serde_json::from_str(raw.get(a..=b)?).ok()
}

/// Applies the ops from the learning pass (or memory tools); returns what changed, for the chat.
pub fn apply_ops(v: &Value, project: Option<&str>) -> Vec<String> {
    let mut done = Vec::new();
    for op in v["ops"].as_array().into_iter().flatten().take(6) {
        let name = slug(op["name"].as_str().unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        let scope = match (op["scope"].as_str(), project) {
            (Some("project"), Some(p)) => p.to_string(),
            _ => String::new(),
        };
        match op["op"].as_str().unwrap_or("") {
            "delete" => {
                if forget(&scope, &name) {
                    done.push(format!("forgot: {name}"));
                }
            }
            "add" | "update" => {
                let body = op["body"].as_str().unwrap_or("").trim();
                if body.is_empty() {
                    continue;
                }
                let old = load(&scope).into_iter().find(|n| n.name == name);
                let kind = op["type"].as_str().filter(|k| KINDS.contains(k)).unwrap_or("fact");
                let n = Note {
                    name: name.clone(),
                    description: op["description"].as_str().unwrap_or(body.lines().next().unwrap_or("")).chars().take(160).collect(),
                    kind: kind.into(),
                    updated: Local::now(),
                    uses: old.as_ref().map_or(0, |o| o.uses),
                    body: body.chars().take(2_000).collect(),
                    scope,
                };
                if old.as_ref().is_some_and(|o| o.body == n.body && o.description == n.description) {
                    continue;
                }
                if save(&n).is_ok() {
                    done.push(format!("remembered: {}", n.description));
                }
            }
            _ => {}
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(name: &str, desc: &str, body: &str) -> Note {
        Note { name: name.into(), description: desc.into(), kind: "fact".into(), updated: Local::now(), uses: 0, body: body.into(), scope: String::new() }
    }

    #[test]
    fn search_ranks_the_matching_note_first() {
        let notes = vec![
            note("favourite-editor", "Their favourite code editor", "They write code in Zed."),
            note("home-city", "Where they live", "Lives in Lisbon, Portugal."),
            note("minecraft", "Plays Hypixel Skyblock", "Ironman co-op with friends."),
        ];
        let r = search(&notes, "which editor should I open this file in?", 2);
        assert_eq!(r[0].name, "favourite-editor");
        assert_eq!(search(&notes, "weather in lisbon", 1)[0].name, "home-city");
        assert!(search(&notes, "the and of", 3).is_empty());
    }

    #[test]
    fn notes_round_trip_through_markdown() {
        let n = note("x-y", "a line", "body\nmore");
        let back = parse(&render(&n), "").unwrap();
        assert_eq!(back.name, "x-y");
        assert_eq!(back.body, "body\nmore");
        assert_eq!(slug("  My Favourite Editor! "), "my-favourite-editor");
    }

    #[test]
    fn learning_reply_is_found_in_prose() {
        let v = json_in("Sure:\n```json\n{\"ops\":[{\"op\":\"add\",\"name\":\"Editor\",\"body\":\"Zed\"}]}\n```").unwrap();
        assert_eq!(v["ops"][0]["name"], "Editor");
        assert!(json_in("no json here").is_none());
    }
}
