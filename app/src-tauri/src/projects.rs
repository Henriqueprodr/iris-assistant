//! Projects: a place for a subject the person keeps coming back to (their Mac, a game, a job).
//! Each project is a folder (projects/<id>/) with project.json (name, instructions, APIs it may
//! call, skills to attach), context.md (what to know) and its own memory. A chat inside a project
//! gets all of that. API headers (keys) stay on disk: they're added to `api_get` requests and
//! never shown to the model.

use crate::paths;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The project's context.md in a prompt, at most this many characters.
const CONTEXT_BUDGET: usize = 20_000;
/// What a masked header value starts with in the settings window.
pub const MASK: &str = "••••";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Api {
    pub name: String,
    pub base_url: String,
    pub headers: BTreeMap<String, String>,
    pub notes: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub apis: Vec<Api>,
    /// Skills attached to every chat in this project.
    pub skills: Vec<String>,
    pub memory_default: bool,
}

pub fn root() -> PathBuf {
    paths::data_dir().join("projects")
}

pub fn dir(id: &str) -> PathBuf {
    root().join(id.replace(['/', '\\', '.'], ""))
}

pub fn load(id: &str) -> Option<Project> {
    let mut p: Project = std::fs::read_to_string(dir(id).join("project.json")).ok().and_then(|t| serde_json::from_str(&t).ok())?;
    p.id = id.to_string();
    Some(p)
}

pub fn load_all() -> Vec<Project> {
    let mut v: Vec<Project> = std::fs::read_dir(root())
        .map(|rd| rd.flatten().filter_map(|e| load(&e.file_name().to_string_lossy())).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    v
}

pub fn context(id: &str) -> String {
    std::fs::read_to_string(dir(id).join("context.md")).unwrap_or_default()
}

fn write_private(path: &std::path::Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Saves a project (and its context when given). Header values still masked from the settings
/// window keep what was saved before.
pub fn save(mut p: Project, context: Option<&str>) -> Result<Project, String> {
    if p.id.is_empty() {
        p.id = crate::memory::slug(&p.name);
        if p.id.is_empty() {
            p.id = format!("project-{}", Local::now().format("%Y%m%d%H%M%S"));
        }
        if dir(&p.id).join("project.json").exists() {
            p.id = format!("{}-{}", p.id, Local::now().format("%H%M%S"));
        }
    }
    if let Some(old) = load(&p.id) {
        for api in &mut p.apis {
            let before = old.apis.iter().find(|a| a.name == api.name);
            for (k, v) in api.headers.iter_mut() {
                if v.starts_with(MASK) {
                    *v = before.and_then(|b| b.headers.get(k).cloned()).unwrap_or_default();
                }
            }
        }
    }
    std::fs::create_dir_all(dir(&p.id)).map_err(|e| e.to_string())?;
    write_private(&dir(&p.id).join("project.json"), &serde_json::to_string_pretty(&p).unwrap_or_default())?;
    if let Some(c) = context {
        write_private(&dir(&p.id).join("context.md"), c)?;
    }
    Ok(p)
}

pub fn delete(id: &str) {
    if !id.is_empty() {
        let _ = std::fs::remove_dir_all(dir(id));
    }
}

/// The project for the settings window and the chat: header values masked.
pub fn masked(p: &Project) -> Value {
    let mut v = serde_json::to_value(p).unwrap_or(Value::Null);
    if let Some(apis) = v["apis"].as_array_mut() {
        for a in apis {
            if let Some(h) = a["headers"].as_object_mut() {
                for val in h.values_mut() {
                    let s = val.as_str().unwrap_or("");
                    let tail: String = s.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
                    *val = json!(format!("{MASK}{tail}"));
                }
            }
        }
    }
    v
}

/// The PROJECT part of the system prompt.
pub fn prompt_section(p: &Project, tools: bool) -> String {
    let mut s = format!("\n\nPROJECT: {}\nThis chat is inside the user's project \"{}\".", p.name, p.name);
    if !p.description.trim().is_empty() {
        s.push_str(&format!(" {}", p.description.trim()));
    }
    if !p.instructions.trim().is_empty() {
        s.push_str(&format!("\nThe user's instructions for this project (follow them):\n{}", p.instructions.trim()));
    }
    let ctx = context(&p.id);
    if !ctx.trim().is_empty() {
        let c: String = ctx.chars().take(CONTEXT_BUDGET).collect();
        s.push_str(&format!("\n<project_context>\n{}\n</project_context>", c.trim()));
    }
    if tools && !p.apis.is_empty() {
        s.push_str("\nAPIs you can call with api_get (the keys are added for you; never ask for them):");
        for a in &p.apis {
            s.push_str(&format!("\n- {}: {}{}", a.name, a.base_url, if a.notes.is_empty() { String::new() } else { format!(" ({})", a.notes) }));
        }
        s.push_str("\nUse api_get for anything live (stats, inventories, prices) instead of guessing, and pass pick to keep big answers small.");
    }
    s
}

// ---------------------------------------------------------------- api_get

#[derive(Debug, PartialEq)]
enum Seg {
    Key(String),
    Index(usize),
    Selected,
    All,
}

fn segs(path: &str) -> Vec<Seg> {
    let mut out = Vec::new();
    for part in path.split('.').filter(|p| !p.is_empty()) {
        let (key, rest) = match part.find('[') {
            Some(i) => (&part[..i], &part[i..]),
            None => (part, ""),
        };
        if key == "*" {
            out.push(Seg::All);
        } else if !key.is_empty() {
            out.push(match key.parse::<usize>() {
                Ok(n) => Seg::Index(n),
                Err(_) => Seg::Key(key.to_string()),
            });
        }
        for b in rest.split('[').filter(|b| !b.is_empty()) {
            let b = b.trim_end_matches(']');
            out.push(match b {
                "selected" => Seg::Selected,
                "*" => Seg::All,
                n => n.parse().map(Seg::Index).unwrap_or_else(|_| Seg::Key(n.to_string())),
            });
        }
    }
    out
}

fn pick_in(v: &Value, s: &[Seg]) -> Value {
    let Some((first, rest)) = s.split_first() else { return v.clone() };
    match first {
        Seg::Key(k) => v.get(k).map(|x| pick_in(x, rest)).unwrap_or(Value::Null),
        Seg::Index(i) => v.get(*i).or_else(|| v.get(i.to_string())).map(|x| pick_in(x, rest)).unwrap_or(Value::Null),
        Seg::Selected => match v.as_array() {
            Some(a) => a.iter().find(|x| x["selected"] == true).or(a.first()).map(|x| pick_in(x, rest)).unwrap_or(Value::Null),
            None => pick_in(v, rest),
        },
        Seg::All => match v {
            Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), pick_in(x, rest))).collect()),
            Value::Array(a) => Value::Array(a.iter().map(|x| pick_in(x, rest)).collect()),
            _ => Value::Null,
        },
    }
}

/// `profiles[selected].members.*.inventory`: keys, indexes, `[selected]` (the element with
/// selected: true) and `*` (every key or element).
pub fn pick(v: &Value, path: &str) -> Value {
    pick_in(v, &segs(path))
}

/// The keys of a big object with how big each is, to choose a `pick` from.
fn outline(v: &Value, depth: usize) -> String {
    let mut out = String::new();
    if let Value::Object(m) = v {
        for (k, x) in m.iter().take(60) {
            let size = x.to_string().len();
            out.push_str(&format!("{}{k} ({} chars)\n", "  ".repeat(depth), size));
            if depth < 2 && size > 2_000 {
                out.push_str(&outline(x, depth + 1));
            }
        }
    }
    out
}

/// Shortens a JSON answer to `max` characters, saying what was left out.
pub fn fit(v: &Value, max: usize) -> String {
    let pretty = serde_json::to_string_pretty(v).unwrap_or_default();
    if pretty.len() <= max {
        return pretty;
    }
    let compact = v.to_string();
    if compact.len() <= max {
        return compact;
    }
    let shape = outline(v, 0);
    let head: String = compact.chars().take(max.saturating_sub(shape.len() + 200).max(500)).collect();
    format!("{head}…\n\n(The answer is {} characters, too long to show whole. Call again with pick to narrow it. Its parts:\n{shape})", compact.len())
}

/// A GET request to one of the project's APIs. Inventory blobs in the answer are decoded.
pub fn api_get(p: &Project, api: &str, path: &str, query: &Value, pick_path: &str, max: usize) -> Result<String, String> {
    let a = p
        .apis
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(api))
        .or(if p.apis.len() == 1 { p.apis.first() } else { None })
        .ok_or_else(|| format!("This project has no API called {api}. It has: {}", p.apis.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")))?;
    let url = if path.starts_with("https://") {
        if !path.starts_with(a.base_url.trim_end_matches('/')) {
            return Err(format!("api_get only calls {}.", a.base_url));
        }
        path.to_string()
    } else {
        format!("{}/{}", a.base_url.trim_end_matches('/'), path.trim_start_matches('/'))
    };
    let mut req = crate::ai::agent(60).get(&url);
    for (k, v) in &a.headers {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(q) = query.as_object() {
        for (k, v) in q {
            let s = match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            req = req.query(k.as_str(), s.as_str());
        }
    }
    let resp = req.call().map_err(|e| format!("Couldn't reach {}: {e}", a.name))?;
    let mut v = crate::ai::read_json(resp)?;
    if !pick_path.trim().is_empty() {
        v = pick(&v, pick_path.trim());
        if v.is_null() {
            return Ok(format!("Nothing at {pick_path}. Call without pick (or a shorter one) to see what's there."));
        }
    }
    crate::nbt::expand_blobs(&mut v);
    Ok(fit(&v, max))
}

// ---------------------------------------------------------------- the first projects

pub const MY_DEVICE: &str = "my-device";

/// Creates the starter projects once (later edits and deletions are respected).
pub fn seed_defaults() {
    let marker = root().join(".seeded");
    if marker.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(root());
    if load(MY_DEVICE).is_none() {
        let p = Project {
            id: MY_DEVICE.into(),
            name: "My Device".into(),
            description: "This Mac: how it's set up, where things are, and how the user likes to use it.".into(),
            instructions: "Use what's known about this Mac to give answers and do things the way the user is set up (their apps, default browser, folders). \
When you learn something lasting about the setup or their preferences, save it to memory with scope project."
                .into(),
            apis: vec![],
            skills: vec![MY_DEVICE.into()],
            memory_default: true,
        };
        let _ = save(p, Some("_Not scanned yet. Settings → Projects → My Device → Refresh._\n"));
    }
    let _ = std::fs::write(marker, Local::now().to_rfc3339());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_paths() {
        let v = json!({"profiles": [{"cute_name": "Lime", "selected": false}, {"cute_name": "Mango", "selected": true, "members": {"a": {"x": 1}, "b": {"x": 2}}}]});
        assert_eq!(pick(&v, "profiles[selected].cute_name"), json!("Mango"));
        assert_eq!(pick(&v, "profiles[0].cute_name"), json!("Lime"));
        assert_eq!(pick(&v, "profiles.1.members.*.x"), json!({"a": 1, "b": 2}));
        assert_eq!(pick(&v, "profiles[*].cute_name"), json!(["Lime", "Mango"]));
        assert!(pick(&v, "nope.x").is_null());
    }

    #[test]
    fn long_answers_are_cut_with_an_outline() {
        let v = json!({"big": "x".repeat(5000), "small": 1});
        let out = fit(&v, 1000);
        assert!(out.len() < 2000);
        assert!(out.contains("big (5002 chars)"));
    }
}
