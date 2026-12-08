//! Where Iris keeps things, and the one-time move from the names it had before.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const APP_NAME: &str = "Iris";
/// Earlier names of the app, newest first: their data folders move to Iris on first launch.
const OLD_NAMES: [&str; 2] = ["Personal Assistant", "ByeClicky"];
static RESOURCES: OnceLock<PathBuf> = OnceLock::new();

/// ~/Library/Application Support/Iris, or `IRIS_DATA_DIR` when set (demos and tests run
/// against a throwaway folder that way).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("IRIS_DATA_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    support_dir(APP_NAME)
}

fn support_dir(name: &str) -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join(name)
}

fn jobs_folder_for(name: &str) -> PathBuf {
    dirs::document_dir().unwrap_or_else(|| PathBuf::from(".")).join(format!("{name} Jobs"))
}

pub fn default_jobs_folder() -> PathBuf {
    jobs_folder_for(APP_NAME)
}

/// A neutral folder for the Claude CLI, so no project's CLAUDE.md gets loaded.
pub fn claude_cwd() -> PathBuf {
    let d = data_dir().join("claude");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn set_resources(p: PathBuf) {
    let _ = RESOURCES.set(p);
}

/// Bundled resources (sounds/, bin/). Falls back to the source tree in development.
pub fn resource(rel: &str) -> PathBuf {
    if let Some(r) = RESOURCES.get() {
        let p = r.join(rel);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join(rel)
}

/// Moves the data of an earlier install over the first time Iris starts: the newest old
/// folder that exists becomes Iris's (a `MIGRATED_TO` note is left in its place), its jobs
/// folder moves too, and the old login item gives way to Iris's own.
pub fn migrate_legacy() {
    let new = data_dir();
    if std::env::var_os("IRIS_DATA_DIR").is_some() || new.exists() {
        let _ = std::fs::create_dir_all(&new);
        return;
    }
    for old_name in OLD_NAMES {
        let old = support_dir(old_name);
        if !old.is_dir() {
            continue;
        }
        quit_running(&old.join("control.sock"));
        let moved = std::fs::rename(&old, &new).is_ok();
        if !moved {
            // another volume or a busy folder: copy what matters and leave the rest
            let _ = std::fs::create_dir_all(&new);
            for f in ["settings.json", "chat.json"] {
                let _ = std::fs::copy(old.join(f), new.join(f));
            }
        } else if std::fs::create_dir_all(&old).is_ok() {
            let _ = std::fs::write(old.join("MIGRATED_TO"), format!("{}\n", new.display()));
        }
        let _ = std::fs::remove_file(new.join("control.sock"));
        let old_jobs = jobs_folder_for(old_name);
        let new_jobs = default_jobs_folder();
        if old_jobs.exists() && !new_jobs.exists() {
            let _ = std::fs::rename(&old_jobs, &new_jobs);
        }
        let sp = new.join("settings.json");
        if let Ok(t) = std::fs::read_to_string(&sp) {
            let mut t = t.replace(&*old_jobs.to_string_lossy(), &new_jobs.to_string_lossy());
            // the first builds thought with an API key; later ones use the Claude login
            if old_name == "ByeClicky" {
                t = t.replace("\"brain\": \"Anthropic\"", "\"brain\": \"Claude\"");
            }
            // the old login item is removed below, so Iris sets up its own on first run
            if replace_login_item(old_name) {
                t = t.replace("\"did_set_login\": true", "\"did_set_login\": false");
            }
            let _ = std::fs::write(&sp, t);
        }
        eprintln!("Iris: moved data from {} to {}", old.display(), new.display());
        return;
    }
    let _ = std::fs::create_dir_all(&new);
}

/// Asks a copy of the app still running under an old name to quit, so it doesn't keep
/// writing into the folder being moved.
fn quit_running(sock: &Path) {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    let Ok(mut s) = UnixStream::connect(sock) else { return };
    let _ = s.write_all(b"{\"op\":\"ui\",\"action\":{\"type\":\"quit\"}}\n");
    drop(s);
    let start = std::time::Instant::now();
    while UnixStream::connect(sock).is_ok() && start.elapsed() < std::time::Duration::from_secs(5) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Removes the login item an old name left behind. True when there was one.
fn replace_login_item(old_name: &str) -> bool {
    let Some(home) = dirs::home_dir() else { return false };
    let plist = home.join("Library/LaunchAgents").join(format!("{old_name}.plist"));
    plist.exists() && std::fs::remove_file(&plist).is_ok()
}
