//! `iris --mcp-control`: a small MCP server (JSON-RPC over stdio) that Claude Code
//! starts for a question, so thinking on the Claude subscription can use computer control. Every
//! action is cleared with the running app first (bridge.rs), which owns the approvals, the step
//! limit, Esc and the companion's animations. Only the tools switched on in Settings are offered,
//! within what the run reaches (`--context <file>`, a `RunCtx`): computer control only in a
//! Full Access chat; memory, skills and project APIs when the chat has them.

use crate::bridge;
use crate::control::{self, Gate, Gatekeeper, RunCtx};
use crate::settings::Settings;
use serde_json::{json, Value};
use std::io::{BufRead, Write};

struct SocketGate;

impl Gatekeeper for SocketGate {
    fn begin(&self, tool: &str, desc: &str, caption: &str, risky: bool, at: Option<(f32, f32)>) -> Gate {
        let mut req = json!({"op": "begin", "tool": tool, "desc": desc, "caption": caption, "risky": risky});
        if let Some((x, y)) = at {
            req["x"] = json!(x);
            req["y"] = json!(y);
        }
        match bridge::request(req) {
            Ok(v) => serde_json::from_value(v).unwrap_or(Gate::Stop("Iris gave an odd answer.".into())),
            Err(e) => Gate::Stop(e),
        }
    }
    fn end(&self) {
        let _ = bridge::request(json!({"op": "end"}));
    }
    fn hide(&self) {
        let _ = bridge::request(json!({"op": "hide"}));
    }
    fn note(&self, desc: &str) {
        let _ = bridge::request(json!({"op": "note", "desc": desc}));
    }
}

/// True when started as the MCP server; serves until Claude Code closes stdin.
pub fn serve_if_asked() -> bool {
    if !std::env::args().any(|a| a == "--mcp-control") {
        return false;
    }
    if let Some(res) = std::env::current_exe().ok().and_then(|e| e.parent()?.parent().map(|c| c.join("Resources"))) {
        crate::paths::set_resources(res);
    }
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = msg.get("id").cloned() else { continue }; // notifications need no answer
        let reply = match handle(msg["method"].as_str().unwrap_or(""), &msg["params"]) {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        };
        if writeln!(stdout, "{reply}").is_err() || stdout.flush().is_err() {
            break;
        }
    }
    true
}

fn handle(method: &str, params: &Value) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "iris-assistant", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "Iris's tools: OCR, the user's memory, skills and project APIs, and (in Full Access) operating the person's Mac: look, click, type, switch apps and windows, run scripts and commands. Coordinates are pixels on the latest screenshots.",
        })),
        "ping" => Ok(json!({})),
        "tools/list" => {
            let s = Settings::load();
            let tools: Vec<Value> = offered(&s)
                .iter()
                .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.schema}))
                .collect();
            Ok(json!({"tools": tools}))
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let s = Settings::load();
            if !offered(&s).iter().any(|t| t.name == name) {
                return Ok(json!({"content": [{"type": "text", "text": format!("{name} isn't available right now.")}], "isError": true}));
            }
            let run = control::run_tool(&SocketGate, &s, &run_ctx(), name, &args);
            let mut content = vec![json!({"type": "text", "text": if run.text.is_empty() { "Done.".to_string() } else { run.text }})];
            if !run.shots.is_empty() {
                content.push(json!({"type": "text", "text": "The screens now:"}));
                for shot in &run.shots {
                    content.push(json!({"type": "text", "text": shot.label()}));
                    content.push(json!({"type": "image", "data": shot.jpeg_base64, "mimeType": "image/jpeg"}));
                }
            }
            Ok(json!({"content": content, "isError": run.error}))
        }
        "resources/list" => Ok(json!({"resources": []})),
        "prompts/list" => Ok(json!({"prompts": []})),
        other => Err((-32601, format!("Unknown method {other}"))),
    }
}

/// The run this server works for (`--context <file>`); without one, only OCR.
fn run_ctx() -> RunCtx {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == "--context")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn offered(s: &Settings) -> Vec<control::ToolDef> {
    control::enabled_tools(s, &run_ctx())
}

/// The MCP config Claude Code is started with for one run: this same app in server mode,
/// pointed at the run's context file.
pub fn config_file(ctx: &RunCtx) -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = crate::paths::data_dir().join("runs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let run = if ctx.run.is_empty() { format!("{}", chrono::Local::now().format("%Y%m%d%H%M%S%3f")) } else { ctx.run.clone() };
    let ctx_path = dir.join(format!("{run}.json"));
    std::fs::write(&ctx_path, serde_json::to_string(ctx).unwrap_or_default()).map_err(|e| e.to_string())?;
    let cfg = json!({"mcpServers": {"iris": {"type": "stdio", "command": exe, "args": ["--mcp-control", "--context", ctx_path]}}});
    let path = dir.join(format!("{run}-mcp.json"));
    std::fs::write(&path, cfg.to_string()).map_err(|e| e.to_string())?;
    Ok(path)
}
