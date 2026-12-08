//! The "My Device" project: facts about this Mac gathered without the model (system, apps,
//! default browser, folders, developer tools, preferences, most-visited sites), then written up
//! by the model as the project's context.md and the `my-device` skill.

use crate::settings::Settings;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}

fn default_handlers() -> (String, String) {
    let plist = home().join("Library/Preferences/com.apple.LaunchServices/com.apple.launchservices.secure.plist");
    let json = run("plutil", &["-convert", "json", "-o", "-", &plist.to_string_lossy()]);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let mut browser = String::new();
    let mut mail = String::new();
    for h in v["LSHandlers"].as_array().into_iter().flatten() {
        let role = h["LSHandlerRoleAll"].as_str().unwrap_or("");
        match h["LSHandlerURLScheme"].as_str() {
            Some("https") if browser.is_empty() => browser = role.to_string(),
            Some("mailto") if mail.is_empty() => mail = role.to_string(),
            _ => {}
        }
    }
    (if browser.is_empty() { "com.apple.Safari (macOS default)".into() } else { browser }, if mail.is_empty() { "com.apple.mail (macOS default)".into() } else { mail })
}

/// Apps with how often and how recently they were opened (Spotlight's own counts).
fn apps() -> Vec<(String, u32, String)> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for d in [PathBuf::from("/Applications"), home().join("Applications"), PathBuf::from("/System/Applications")] {
        if let Ok(rd) = std::fs::read_dir(&d) {
            paths.extend(rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "app")));
        }
    }
    let mut out = Vec::new();
    for chunk in paths.chunks(60) {
        let mut args: Vec<String> = ["-name", "kMDItemDisplayName", "-name", "kMDItemUseCount", "-name", "kMDItemLastUsedDate"].map(String::from).to_vec();
        args.extend(chunk.iter().map(|p| p.to_string_lossy().into_owned()));
        let text = Command::new("mdls").args(&args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let (mut name, mut uses, mut last) = (String::new(), 0u32, String::new());
        for l in text.lines() {
            let val = l.split_once('=').map(|(_, v)| v.trim().trim_matches('"').to_string()).unwrap_or_default();
            if l.starts_with("kMDItemDisplayName") {
                if !name.is_empty() {
                    out.push((std::mem::take(&mut name), uses, std::mem::take(&mut last)));
                }
                name = val.trim_end_matches(".app").to_string();
                uses = 0;
            } else if l.starts_with("kMDItemUseCount") {
                uses = val.parse().unwrap_or(0);
            } else if l.starts_with("kMDItemLastUsedDate") && val != "(null)" {
                last = val.chars().take(10).collect();
            }
        }
        if !name.is_empty() {
            out.push((name, uses, last));
        }
    }
    out.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
    out
}

fn dock_apps() -> Vec<String> {
    run("defaults", &["read", "com.apple.dock", "persistent-apps"])
        .lines()
        .filter_map(|l| l.trim().strip_prefix("\"file-label\" = "))
        .map(|s| s.trim_end_matches(';').trim_matches('"').to_string())
        .collect()
}

/// The home folder two levels down (no Library, no hidden folders), with item counts.
fn folders() -> String {
    let mut out = String::new();
    let list = |p: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p)
            .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect())
            .unwrap_or_default();
        v.sort();
        v
    };
    for top in list(&home()).into_iter().filter(|p| p.is_dir() && !p.ends_with("Library")) {
        let kids = list(&top);
        out.push_str(&format!("~/{}/ ({} items)\n", top.file_name().unwrap_or_default().to_string_lossy(), kids.len()));
        for k in kids.iter().filter(|k| k.is_dir()).take(25) {
            let n = std::fs::read_dir(k).map(|r| r.count()).unwrap_or(0);
            out.push_str(&format!("  {}/ ({n})\n", k.file_name().unwrap_or_default().to_string_lossy()));
        }
    }
    out
}

fn domain(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#', ':']).next()?.trim_start_matches("www.");
    (!host.is_empty() && host.contains('.')).then(|| host.to_string())
}

/// Most-visited sites across the browsers on this Mac (domains and visit counts only).
fn top_sites() -> Vec<(String, u64, String)> {
    let base = home().join("Library/Application Support");
    let mut sources: Vec<(String, PathBuf, &str)> = vec![
        ("Chrome".into(), base.join("Google/Chrome/Default/History"), "select url, visit_count from urls order by visit_count desc limit 3000"),
        ("Arc".into(), base.join("Arc/User Data/Default/History"), "select url, visit_count from urls order by visit_count desc limit 3000"),
        ("Brave".into(), base.join("BraveSoftware/Brave-Browser/Default/History"), "select url, visit_count from urls order by visit_count desc limit 3000"),
        ("Edge".into(), base.join("Microsoft Edge/Default/History"), "select url, visit_count from urls order by visit_count desc limit 3000"),
        ("Safari".into(), home().join("Library/Safari/History.db"), "select url, visit_count from history_items order by visit_count desc limit 3000"),
    ];
    if let Ok(rd) = std::fs::read_dir(base.join("Firefox/Profiles")) {
        for e in rd.flatten() {
            sources.push(("Firefox".into(), e.path().join("places.sqlite"), "select url, visit_count from moz_places order by visit_count desc limit 3000"));
        }
    }
    let mut counts: HashMap<String, (u64, String)> = HashMap::new();
    for (browser, db, sql) in sources {
        if !db.exists() {
            continue;
        }
        // the browser keeps its database locked; read a copy
        let tmp = std::env::temp_dir().join(format!("iris-history-{}.db", std::process::id()));
        if std::fs::copy(&db, &tmp).is_err() {
            continue; // Safari without Full Disk Access
        }
        let out = run("sqlite3", &["-readonly", "-separator", "\t", &tmp.to_string_lossy(), sql]);
        let _ = std::fs::remove_file(&tmp);
        for l in out.lines() {
            let Some((url, n)) = l.rsplit_once('\t') else { continue };
            if let Some(d) = domain(url) {
                let e = counts.entry(d).or_insert((0, browser.clone()));
                e.0 += n.parse::<u64>().unwrap_or(0);
            }
        }
    }
    let mut v: Vec<(String, u64, String)> = counts.into_iter().map(|(d, (n, b))| (d, n, b)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(30);
    v
}

/// Everything known about this Mac, as Markdown for the model.
pub fn facts() -> String {
    let mut f = String::from("# Facts gathered from this Mac\n\n## System\n");
    f.push_str(&format!("- macOS {} ({})\n", run("sw_vers", &["-productVersion"]), run("sw_vers", &["-buildVersion"])));
    let hw = run("system_profiler", &["SPHardwareDataType", "SPDisplaysDataType"]);
    for l in hw.lines().map(str::trim) {
        if ["Model Name", "Model Identifier", "Chip", "Memory", "Resolution", "Display Type"].iter().any(|k| l.starts_with(k)) {
            f.push_str(&format!("- {l}\n"));
        }
    }
    f.push_str(&format!("- Computer name: {}\n- User: {} (home {})\n- Shell: {}\n", run("scutil", &["--get", "ComputerName"]), whoami(), home().display(), std::env::var("SHELL").unwrap_or_default()));

    f.push_str("\n## Preferences\n");
    let dark = run("defaults", &["read", "-g", "AppleInterfaceStyle"]);
    f.push_str(&format!("- Appearance: {}\n", if dark.is_empty() { "Light" } else { &dark }));
    f.push_str(&format!("- Languages: {}\n", run("defaults", &["read", "-g", "AppleLanguages"]).split_whitespace().collect::<Vec<_>>().join(" ")));
    f.push_str(&format!("- Region: {}\n", run("defaults", &["read", "-g", "AppleLocale"])));
    let tz = std::fs::read_link("/etc/localtime").map(|p| p.to_string_lossy().replace("/var/db/timezone/zoneinfo/", "")).unwrap_or_default();
    f.push_str(&format!("- Time zone: {tz}\n"));
    f.push_str(&format!("- Keyboard layout: {}\n", run("defaults", &["read", "com.apple.HIToolbox", "AppleCurrentKeyboardLayoutInputSourceID"])));
    let (browser, mail) = default_handlers();
    f.push_str(&format!("- Default web browser: {browser}\n- Default mail app: {mail}\n"));

    f.push_str("\n## Apps (most used first: name, times opened, last opened)\n");
    let apps = apps();
    for (name, uses, last) in apps.iter().filter(|a| a.1 > 0).take(40) {
        f.push_str(&format!("- {name}: {uses}× (last {last})\n"));
    }
    let rest: Vec<&str> = apps.iter().filter(|a| a.1 == 0).map(|a| a.0.as_str()).collect();
    if !rest.is_empty() {
        f.push_str(&format!("- Also installed: {}\n", rest.join(", ")));
    }
    let dock = dock_apps();
    if !dock.is_empty() {
        f.push_str(&format!("- In the Dock: {}\n", dock.join(", ")));
    }
    let agents: Vec<String> = std::fs::read_dir(home().join("Library/LaunchAgents"))
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().trim_end_matches(".plist").to_string()).collect())
        .unwrap_or_default();
    if !agents.is_empty() {
        f.push_str(&format!("- Starts at login (LaunchAgents): {}\n", agents.join(", ")));
    }

    f.push_str("\n## Most-visited websites (domain, visits, browser)\n");
    let sites = if crate::settings::Settings::load().read_browser_history { top_sites() } else { Vec::new() };
    if sites.is_empty() {
        f.push_str("- (browser history not read: off in Settings, or none readable)\n");
    }
    for (d, n, b) in sites {
        f.push_str(&format!("- {d}: {n} ({b})\n"));
    }

    f.push_str("\n## Developer tools\n");
    for (label, cmd, args) in [
        ("Homebrew packages", "/opt/homebrew/bin/brew", &["leaves"][..]),
        ("git", "git", &["--version"][..]),
        ("node", "node", &["--version"][..]),
        ("python3", "python3", &["--version"][..]),
        ("rustc", "rustc", &["--version"][..]),
        ("swift", "swift", &["--version"][..]),
        ("Claude Code", "claude", &["--version"][..]),
    ] {
        let mut out = run(cmd, args);
        if out.is_empty() {
            out = run(&home().join(".cargo/bin").join(cmd).to_string_lossy(), args);
        }
        if !out.is_empty() {
            let one: String = out.lines().take(if label.starts_with("Homebrew") { 200 } else { 1 }).collect::<Vec<_>>().join(", ");
            f.push_str(&format!("- {label}: {one}\n"));
        }
    }

    f.push_str("\n## Home folder\n");
    f.push_str(&folders());
    f
}

fn whoami() -> String {
    std::env::var("USER").unwrap_or_else(|_| run("whoami", &[]))
}

const WRITE_PROMPT: &str = "You write the knowledge a personal assistant keeps about the Mac it lives on, from facts gathered on that Mac. \
Write two things, in this exact format:\n\
=== CONTEXT ===\n\
A clear Markdown document for the project \"My Device\": sections for the Mac itself, defaults (browser, mail), the apps they use most and what for, \
their most-visited websites grouped by what they're for, how their files and folders are organised (where projects, downloads, documents live), \
developer setup, and preferences. Be concrete (exact paths and app names). End with a section \"## Personal preferences\" with a line inviting \
the user to add their own.\n\
=== SKILL ===\n\
description: one line saying when to use this skill\n\
then a compact Markdown skill (under 60 lines) the assistant follows whenever it acts on or advises about this Mac: which apps to open for what \
(using their actual choices), the default browser to use for links, where to find and save files, folder conventions, dev tool locations, and \
any habits the facts reveal. Write it as instructions to the assistant.";

/// Gathers the facts, has the model write them up, and saves the context and the skill.
pub fn refresh(s: &Settings) -> Result<(), String> {
    let facts = facts();
    let dir = crate::projects::dir(crate::projects::MY_DEVICE);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("facts.md"), &facts);
    let raw = crate::ai::think(s, false, WRITE_PROMPT, &[crate::ai::Turn { user: true, text: facts }], &[], 8000)?;
    let (ctx, skill) = match raw.split_once("=== SKILL ===") {
        Some((c, k)) => (c.replace("=== CONTEXT ===", "").trim().to_string(), k.trim().to_string()),
        None => (raw.replace("=== CONTEXT ===", "").trim().to_string(), String::new()),
    };
    if ctx.len() < 100 {
        return Err("The write-up came back empty.".into());
    }
    let mut p = crate::projects::load(crate::projects::MY_DEVICE).unwrap_or_else(|| crate::projects::Project {
        id: crate::projects::MY_DEVICE.into(),
        name: "My Device".into(),
        ..Default::default()
    });
    // keep anything the user wrote under Personal preferences
    let old = crate::projects::context(crate::projects::MY_DEVICE);
    let mut ctx = ctx;
    if let (Some(i), Some(j)) = (old.find("## Personal preferences"), ctx.find("## Personal preferences")) {
        ctx.truncate(j);
        ctx.push_str(&old[i..]);
    }
    if !p.skills.iter().any(|k| k == crate::projects::MY_DEVICE) {
        p.skills.push(crate::projects::MY_DEVICE.into());
    }
    crate::projects::save(p, Some(&ctx))?;
    if !skill.is_empty() {
        let (desc, body) = match skill.split_once('\n') {
            Some((d, b)) if d.trim_start().starts_with("description:") => (d.trim_start().trim_start_matches("description:").trim().to_string(), b.trim().to_string()),
            _ => ("Use whenever acting on or advising about this Mac".to_string(), skill.clone()),
        };
        let existing = crate::skills::load(crate::projects::MY_DEVICE);
        crate::skills::save(crate::skills::Skill {
            slug: crate::projects::MY_DEVICE.into(),
            name: "My device".into(),
            description: desc,
            auto_update: existing.map_or(true, |e| e.auto_update),
            updated: chrono::Local::now(),
            body,
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn domains() {
        assert_eq!(super::domain("https://www.youtube.com/watch?v=1"), Some("youtube.com".into()));
        assert_eq!(super::domain("http://localhost:3000/x"), None);
        assert_eq!(super::domain("chrome://settings"), None);
    }
}
