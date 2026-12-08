//! The person's own library: memory notes, skills and projects. Runs the tools that work on it
//! (memory_*, load_skill, api_get) for both brains, and hands the whole library to the
//! settings window.

use crate::control::RunCtx;
use crate::{memory, projects, skills};
use chrono::Local;
use serde_json::{json, Value};

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("").trim()
}

/// One app tool call. Errors are messages for the model.
pub fn run_tool(ctx: &RunCtx, name: &str, v: &Value) -> Result<String, String> {
    let project = ctx.project.as_deref();
    match name {
        "memory_search" => {
            let notes = memory::load_for(project);
            let hits = memory::search(&notes, s(v, "query"), 5);
            if hits.is_empty() {
                return Ok("No notes match that.".into());
            }
            Ok(hits.iter().map(|n| format!("<memory name=\"{}\" type=\"{}\">\n{}\n</memory>", n.name, n.kind, n.body)).collect::<Vec<_>>().join("\n"))
        }
        "memory_read" => memory::find(project, s(v, "name")).map(|n| format!("{}\n\n{}", n.description, n.body)).ok_or_else(|| "There's no note with that name.".into()),
        "memory_save" => {
            let scope = if s(v, "scope") == "project" { project.unwrap_or("").to_string() } else { String::new() };
            let kind = Some(s(v, "type")).filter(|k| memory::KINDS.contains(k)).unwrap_or("fact");
            let old = memory::load(&scope).into_iter().find(|n| n.name == memory::slug(s(v, "name")));
            let n = memory::Note {
                name: s(v, "name").to_string(),
                description: s(v, "description").to_string(),
                kind: kind.into(),
                updated: Local::now(),
                uses: old.map_or(0, |o| o.uses),
                body: s(v, "body").to_string(),
                scope,
            };
            if n.body.is_empty() {
                return Err("The note is empty.".into());
            }
            memory::save(&n)?;
            note_used(ctx, &format!("memory:{}", n.description));
            Ok(format!("Saved \"{}\".", memory::slug(&n.name)))
        }
        "memory_forget" => {
            let name = s(v, "name");
            let gone = memory::forget("", name) | project.is_some_and(|p| memory::forget(p, name));
            if gone {
                note_used(ctx, &format!("forgot:{}", memory::slug(name)));
                Ok("Forgotten.".into())
            } else {
                Err("There's no note with that name.".into())
            }
        }
        "load_skill" => {
            let sk = skills::find(s(v, "name")).ok_or("There's no skill with that name.")?;
            note_used(ctx, &format!("skill:{}", sk.slug));
            Ok(format!("<skill name=\"{}\">\n{}\n</skill>", sk.name, sk.body))
        }
        "api_get" => {
            let p = project.and_then(projects::load).ok_or("This chat isn't in a project with APIs.")?;
            let max = v.get("max_chars").and_then(Value::as_u64).unwrap_or(16_000).clamp(1_000, 60_000) as usize;
            projects::api_get(&p, s(v, "api"), s(v, "path"), v.get("query").unwrap_or(&Value::Null), s(v, "pick"), max)
        }
        other => Err(format!("Unknown tool {other}")),
    }
}

/// Notes something a tool did this run (a skill loaded, a memory saved) for the core to read
/// back after the answer.
fn note_used(ctx: &RunCtx, what: &str) {
    use std::io::Write;
    if let Some(f) = ctx.used_file() {
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
            let _ = writeln!(file, "{what}");
        }
    }
}

/// What tools noted during a finished run; removes the run's files.
pub fn take_used(run: &str) -> Vec<String> {
    let ctx = RunCtx { run: run.into(), ..Default::default() };
    let Some(f) = ctx.used_file() else { return vec![] };
    let t = std::fs::read_to_string(&f).unwrap_or_default();
    let _ = std::fs::remove_file(&f);
    let dir = crate::paths::data_dir().join("runs");
    let _ = std::fs::remove_file(dir.join(format!("{run}.json")));
    let _ = std::fs::remove_file(dir.join(format!("{run}-mcp.json")));
    t.lines().map(str::to_string).collect()
}

/// Run files older than a day are left from crashed runs.
pub fn clean_runs() {
    let dir = crate::paths::data_dir().join("runs");
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).map(|t| t.elapsed().map_or(false, |d| d.as_secs() > 86_400)).unwrap_or(false);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Everything for Settings → Projects, Skills and Memory.
pub fn snapshot() -> Value {
    let projects: Vec<Value> = projects::load_all()
        .iter()
        .map(|p| {
            let mut v = projects::masked(p);
            v["context"] = json!(projects::context(&p.id));
            v
        })
        .collect();
    let skills: Vec<Value> = skills::load_all()
        .into_iter()
        .map(|sk| {
            let h = skills::history(&sk.slug);
            let mut v = serde_json::to_value(&sk).unwrap_or(Value::Null);
            v["history"] = json!(h);
            v
        })
        .collect();
    let mut memories: Vec<memory::Note> = memory::load("");
    for p in projects::load_all() {
        memories.extend(memory::load(&p.id));
    }
    json!({"projects": projects, "skills": skills, "memories": memories})
}
