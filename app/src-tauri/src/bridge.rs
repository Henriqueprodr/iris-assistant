//! The line between the app and the computer-control server that Claude Code starts
//! (`--mcp-control`, mcp.rs): a private Unix socket where the server asks the core whether
//! each action may go ahead, and the core answers once the person has (if asked).
//! One JSON line per request, one JSON line back.

use crate::control::{ControlReq, Gate};
use crate::core::Ev;
use crate::paths;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub fn socket_path() -> PathBuf {
    paths::data_dir().join("control.sock")
}

/// When this build was made: the running executable's modification time, read at launch, so
/// an app still running from an older install reports the older one.
fn built() -> std::time::SystemTime {
    static BUILT: OnceLock<std::time::SystemTime> = OnceLock::new();
    *BUILT.get_or_init(|| {
        std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH)
    })
}

/// Tells builds apart.
pub fn build_id() -> String {
    format!("{:?}", built().duration_since(std::time::UNIX_EPOCH).unwrap_or_default())
}

/// "built 2 Dec 2026, 08:54", for Settings → About.
pub fn built_label() -> String {
    let t: chrono::DateTime<chrono::Local> = built().into();
    format!("built {}", t.format("%-d %b %Y, %H:%M"))
}

/// One Iris at a time, and the one just launched is the right one: an
/// instance of another build (an older install still running) is asked to quit and this one
/// takes over; the same build is brought forward instead. True when this one should leave.
pub fn take_over() -> bool {
    // read now, before a later install replaces the file on disk
    let mine = build_id();
    if UnixStream::connect(socket_path()).is_err() {
        return false; // nothing running
    }
    let hello = ask(json!({"op": "hello"})).unwrap_or(Value::Null);
    if hello["build"].as_str() == Some(mine.as_str()) {
        let _ = ask(json!({"op": "ui", "action": {"type": "show_chat", "show": true}}));
        return true;
    }
    // another build (old builds don't know "hello" but do know quit)
    let _ = ask(json!({"op": "ui", "action": {"type": "quit"}}));
    let start = Instant::now();
    while UnixStream::connect(socket_path()).is_ok() {
        if start.elapsed() > Duration::from_secs(5) {
            kill_other_instances();
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Ends other copies of the app itself (same executable, no arguments), not the control
/// servers Claude Code starts from it.
fn kill_other_instances() {
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.to_string_lossy().into_owned();
    let Ok(out) = std::process::Command::new("/bin/ps").args(["-axo", "pid=,args="]).output() else { return };
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let line = line.trim();
        let Some((pid, args)) = line.split_once(' ') else { continue };
        let Ok(pid) = pid.parse::<u32>() else { continue };
        if pid != std::process::id() && args.trim() == exe {
            let _ = std::process::Command::new("/bin/kill").arg(pid.to_string()).status();
        }
    }
}

/// Listens for the server in the background for as long as the app runs.
pub fn listen(tx: Sender<Ev>) {
    let path = socket_path();
    let _ = std::fs::create_dir_all(paths::data_dir());
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("control socket: {e}");
            return;
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || serve(conn, tx));
        }
    });
}

fn serve(conn: UnixStream, tx: Sender<Ev>) {
    let Ok(mut out) = conn.try_clone() else { return };
    for line in BufReader::new(conn).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        let reply = handle(&v, &tx);
        if writeln!(out, "{reply}").is_err() {
            break;
        }
    }
}

fn handle(v: &Value, tx: &Sender<Ev>) -> Value {
    match v["op"].as_str() {
        Some("hello") => json!({"build": build_id(), "pid": std::process::id()}),
        Some("begin") => {
            let (rtx, rrx) = channel();
            let at = match (v["x"].as_f64(), v["y"].as_f64()) {
                (Some(x), Some(y)) => Some((x as f32, y as f32)),
                _ => None,
            };
            let desc = v["desc"].as_str().unwrap_or("").to_string();
            let caption = v["caption"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| desc.clone());
            let req = ControlReq::Begin {
                tool: v["tool"].as_str().unwrap_or("").to_string(),
                desc,
                caption,
                risky: v["risky"].as_bool().unwrap_or(true),
                at,
                reply: rtx,
            };
            if tx.send(Ev::Control(req)).is_err() {
                return json!(Gate::Stop("Iris is closing.".into()));
            }
            // waits as long as the person takes to answer an approval
            json!(rrx.recv().unwrap_or(Gate::Stop("The request was stopped.".into())))
        }
        Some("end") => {
            let _ = tx.send(Ev::Control(ControlReq::End));
            json!({"ok": true})
        }
        // anything the windows can ask for, from a script on this Mac (the socket is the user's
        // own, mode 600): `{"op":"ui","action":{"type":"send","text":"…"}}`
        Some("ui") => match serde_json::from_value::<crate::core::UiAction>(v["action"].clone()) {
            Ok(a) => {
                let _ = tx.send(Ev::Ui(a));
                json!({"ok": true})
            }
            Err(e) => json!({"error": e.to_string()}),
        },
        Some("note") => {
            let _ = tx.send(Ev::Control(ControlReq::Note { desc: v["desc"].as_str().unwrap_or("").to_string() }));
            json!({"ok": true})
        }
        Some("hide") => {
            let (rtx, rrx) = channel();
            let _ = tx.send(Ev::Control(ControlReq::Hide { reply: rtx }));
            let _ = rrx.recv_timeout(Duration::from_secs(2));
            json!({"ok": true})
        }
        _ => json!({"error": "unknown request"}),
    }
}

/// One quick request that gives up after two seconds (a stuck instance mustn't stall a launch).
fn ask(v: Value) -> Result<Value, String> {
    let mut s = UnixStream::connect(socket_path()).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    writeln!(s, "{v}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|e| e.to_string())
}

/// The server's side: one request, one answer.
pub fn request(v: Value) -> Result<Value, String> {
    let mut s = UnixStream::connect(socket_path()).map_err(|_| "Iris isn't running, so I can't act right now.".to_string())?;
    writeln!(s, "{v}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|e| e.to_string())
}
