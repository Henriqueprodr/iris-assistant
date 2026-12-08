//! Skills: reusable know-how written as Markdown (skills/<slug>/SKILL.md), like Claude Code's.
//! Skills attached to a chat or its project go into the prompt in full; the rest are listed by
//! name so the model can load one with `load_skill` when it needs it. A skill with auto-update on
//! is reviewed after each turn that used it, and rewritten when the turn taught something lasting.
//! Every earlier version is kept in skills/<slug>/history so a change can be undone.

use crate::memory::slug;
use crate::paths;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// The attached skills in a prompt, at most this many characters each.
const SKILL_BUDGET: usize = 12_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Skill {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub auto_update: bool,
    pub updated: DateTime<Local>,
    pub body: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Version {
    pub id: String,
    pub at: String,
    pub body: String,
}

pub fn root() -> PathBuf {
    paths::data_dir().join("skills")
}

fn file(s: &str) -> PathBuf {
    root().join(slug(s)).join("SKILL.md")
}

fn parse(text: &str, slug_: &str) -> Option<Skill> {
    let rest = text.strip_prefix("---\n")?;
    let end = rest.find("\n---")?;
    let (head, body) = (&rest[..end], rest[end + 4..].trim_start_matches('\n'));
    let mut f: HashMap<&str, &str> = HashMap::new();
    for l in head.lines() {
        if let Some((k, v)) = l.split_once(':') {
            f.insert(k.trim(), v.trim());
        }
    }
    Some(Skill {
        slug: slug_.to_string(),
        name: f.get("name").map(|s| s.to_string()).unwrap_or_else(|| slug_.to_string()),
        description: f.get("description").unwrap_or(&"").to_string(),
        auto_update: f.get("auto_update").is_some_and(|v| *v == "true"),
        updated: f.get("updated").and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.with_timezone(&Local)).unwrap_or_else(Local::now),
        body: body.trim_end().to_string(),
    })
}

fn render(s: &Skill) -> String {
    let one = |t: &str| t.replace('\n', " ");
    format!(
        "---\nname: {}\ndescription: {}\nauto_update: {}\nupdated: {}\n---\n{}\n",
        one(&s.name),
        one(&s.description),
        s.auto_update,
        s.updated.to_rfc3339(),
        s.body.trim_end()
    )
}

pub fn load(slug_: &str) -> Option<Skill> {
    let s = slug(slug_);
    std::fs::read_to_string(file(&s)).ok().and_then(|t| parse(&t, &s))
}

pub fn load_all() -> Vec<Skill> {
    let mut v: Vec<Skill> = std::fs::read_dir(root())
        .map(|rd| rd.flatten().filter_map(|e| load(&e.file_name().to_string_lossy())).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    v
}

/// Finds a skill by its slug or its name.
pub fn find(name: &str) -> Option<Skill> {
    load(name).or_else(|| load_all().into_iter().find(|s| s.name.eq_ignore_ascii_case(name.trim())))
}

/// Writes a skill, keeping the previous version in its history when the text changed.
pub fn save(mut s: Skill) -> Result<Skill, String> {
    if s.slug.is_empty() {
        s.slug = slug(&s.name);
    }
    if s.slug.is_empty() {
        return Err("A skill needs a name.".into());
    }
    let dir = root().join(&s.slug);
    std::fs::create_dir_all(dir.join("history")).map_err(|e| e.to_string())?;
    if let Some(old) = load(&s.slug) {
        if old.body != s.body {
            let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
            let _ = std::fs::write(dir.join("history").join(format!("{stamp}.md")), render(&old));
        }
    }
    s.updated = Local::now();
    std::fs::write(file(&s.slug), render(&s)).map_err(|e| e.to_string())?;
    Ok(s)
}

pub fn delete(slug_: &str) {
    let s = slug(slug_);
    if !s.is_empty() {
        let _ = std::fs::remove_dir_all(root().join(s));
    }
}

/// Earlier versions, newest first.
pub fn history(slug_: &str) -> Vec<Version> {
    let mut v: Vec<Version> = std::fs::read_dir(root().join(slug(slug_)).join("history"))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let id = e.path().file_stem()?.to_string_lossy().into_owned();
                    let sk = parse(&std::fs::read_to_string(e.path()).ok()?, slug_)?;
                    Some(Version { at: sk.updated.to_rfc3339(), id, body: sk.body })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

pub fn revert(slug_: &str, version: &str) -> Result<(), String> {
    let mut s = load(slug_).ok_or("That skill is gone.")?;
    let old = history(slug_).into_iter().find(|v| v.id == version).ok_or("That version is gone.")?;
    s.body = old.body;
    save(s).map(|_| ())
}

/// The SKILLS part of the system prompt: attached skills in full, the others by name.
pub fn prompt_section(attached: &[String], tools: bool) -> String {
    let all = load_all();
    if all.is_empty() {
        return String::new();
    }
    let mut p = String::from("\n\nSKILLS\nSkills are the user's own instructions for particular tasks. Follow a skill when the task matches it.");
    for s in all.iter().filter(|s| attached.contains(&s.slug)) {
        let body: String = s.body.chars().take(SKILL_BUDGET).collect();
        p.push_str(&format!("\n<skill name=\"{}\" description=\"{}\">\n{}\n</skill>", s.name, s.description, body));
    }
    let others: Vec<&Skill> = all.iter().filter(|s| !attached.contains(&s.slug)).collect();
    if tools && !others.is_empty() {
        p.push_str("\nMore skills you can load with load_skill when the task matches (name: when to use it):");
        for s in others {
            p.push_str(&format!("\n- {}: {}", s.slug, s.description));
        }
    }
    p
}

/// System prompt for the review that keeps an auto-updating skill current.
pub const UPDATE_PROMPT: &str = "You maintain one of a personal assistant's skills: Markdown instructions it follows for a kind of task. \
You get the skill and an exchange where it was used. Decide whether the exchange taught something that should change the skill for next time: \
the user corrected the assistant or stated how they want it done, a step turned out wrong, out of date or missing, or a lasting fact the skill \
depends on changed. Don't change it for one-off details of this request, and don't rewrite for style. Keep its structure and everything still true; \
make the smallest edit that captures the lesson.\n\
Reply with JSON only: {\"update\":false} or {\"update\":true,\"reason\":\"a few words\",\"body\":\"the complete new skill text\"}.";

pub fn update_input(s: &Skill, question: &str, answer: &str) -> String {
    format!(
        "Skill \"{}\" ({}):\n<skill>\n{}\n</skill>\n\nThe exchange:\nUser: {}\nAssistant: {}",
        s.name,
        s.description,
        s.body,
        question.chars().take(4_000).collect::<String>(),
        answer.chars().take(4_000).collect::<String>()
    )
}

/// Applies a review reply; returns the reason when the skill changed.
pub fn apply_update(slug_: &str, raw: &str) -> Option<String> {
    let v = crate::memory::json_in(raw)?;
    if v["update"].as_bool() != Some(true) {
        return None;
    }
    let body = v["body"].as_str()?.trim();
    let mut s = load(slug_)?;
    if body.len() < 20 || body == s.body {
        return None;
    }
    s.body = body.to_string();
    save(s).ok()?;
    Some(v["reason"].as_str().unwrap_or("learned from this chat").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_round_trip() {
        let s = Skill { slug: "my-device".into(), name: "My device".into(), description: "About this Mac".into(), auto_update: true, updated: Local::now(), body: "# Hi\nthere".into() };
        let back = parse(&render(&s), "my-device").unwrap();
        assert!(back.auto_update);
        assert_eq!(back.body, "# Hi\nthere");
        assert_eq!(back.description, "About this Mac");
    }
}
