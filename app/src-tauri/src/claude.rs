//! Thinking through the person's own Claude subscription: drives the locally
//! installed, logged-in Claude Code CLI (`claude -p`), the way t3code does.
//! No Anthropic credentials are stored here; a custom endpoint's token in Claude Code's own
//! settings is only read to list the models that endpoint offers.

use crate::ai::Reach;
use crate::control::RunCtx;
use crate::paths;
use crate::settings::Settings;
use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Env vars that would attach the child to a Claude Code session we were started from.
const STRIP_ENV: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_HOST_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
    "CLAUDE_AGENT_SDK_VERSION",
    "ELECTRON_RUN_AS_NODE",
];

/// The running companion turn, so a new question or Esc can stop it.
static CURRENT: Mutex<Option<u32>> = Mutex::new(None);

#[derive(Serialize, Clone, Debug, Default)]
pub struct Status {
    pub installed: bool,
    pub signed_in: bool,
    pub method: String,
    pub path: String,
    pub detail: String,
    /// What the model pickers offer.
    pub models: Vec<ModelChoice>,
}

/// A model the pickers offer: the id passed to `--model`, a name, and its group.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ModelChoice {
    pub id: String,
    pub label: String,
    pub group: String,
}

/// Reasoning levels `claude --effort` takes.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// (id, name, group). The aliases follow Claude Code to the newest of each model.
const KNOWN_MODELS: &[(&str, &str, &str)] = &[
    ("fable", "Fable (newest)", "Newest"),
    ("opus", "Opus (newest)", "Newest"),
    ("sonnet", "Sonnet (newest)", "Newest"),
    ("haiku", "Haiku (newest)", "Newest"),
    ("claude-fable-5-2", "Fable 5.2", "Claude 5"),
    ("claude-opus-5-5", "Opus 5.5", "Claude 5"),
    ("claude-opus-5-5[1m]", "Opus 5.5 · 1M context", "Claude 5"),
    ("claude-sonnet-5-5", "Sonnet 5.5", "Claude 5"),
    ("claude-sonnet-5-5[1m]", "Sonnet 5.5 · 1M context", "Claude 5"),
    ("claude-haiku-5-5", "Haiku 5.5", "Claude 5"),
    ("claude-opus-4-7", "Opus 4.7", "Claude 4"),
    ("claude-opus-4-6", "Opus 4.6", "Claude 4"),
    ("claude-sonnet-4-6", "Sonnet 4.6", "Claude 4"),
    ("claude-haiku-4-5", "Haiku 4.5", "Claude 4"),
];

/// The known models, then any other Claude models the endpoint lists (id, display name).
/// Endpoints can list models of other makers that Claude Code can't reach through them (a
/// proxy listing Grok without an xAI key), so only Claude ones are added; any id can still be
/// typed in as a custom model.
pub fn model_catalogue(endpoint: &[(String, String)]) -> Vec<ModelChoice> {
    let mut v: Vec<ModelChoice> =
        KNOWN_MODELS.iter().map(|(id, label, group)| ModelChoice { id: (*id).into(), label: (*label).into(), group: (*group).into() }).collect();
    for (id, name) in endpoint {
        if id.starts_with("claude-") && !v.iter().any(|m| m.id == *id) {
            let label = if name.trim().is_empty() { id.clone() } else { name.trim().to_string() };
            v.push(ModelChoice { id: id.clone(), label, group: "From your endpoint".into() });
        }
    }
    v
}

/// The custom endpoint Claude Code is set up with (ANTHROPIC_BASE_URL and its token), from
/// the environment, or from Claude Code's own settings.json `env` when the user has turned
/// that on in Settings. Used exactly as Claude Code uses it. None for a plain subscription
/// login, which only the CLI can drive.
pub fn endpoint() -> Option<crate::ai::Endpoint> {
    let file_env = crate::settings::Settings::load()
        .use_claude_code_endpoint
        .then(|| dirs::home_dir())
        .flatten()
        .and_then(|h| std::fs::read_to_string(h.join(".claude/settings.json")).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .map(|v| v["env"].clone())
        .unwrap_or(Value::Null);
    let get = |k: &str| std::env::var(k).ok().or_else(|| file_env[k].as_str().map(str::to_string)).filter(|v| !v.trim().is_empty());
    let base = get("ANTHROPIC_BASE_URL")?;
    let token = get("ANTHROPIC_AUTH_TOKEN").or_else(|| get("ANTHROPIC_API_KEY"))?;
    Some(crate::ai::Endpoint { base: base.trim().trim_end_matches('/').to_string(), token: token.trim().to_string() })
}

/// The id the Messages API takes for a picker choice: Claude Code's aliases resolved to the
/// newest model of each kind, and its `[1m]` context marker left off.
pub fn api_model(id: &str) -> String {
    let id = id.trim();
    let base = id.strip_suffix("[1m]").unwrap_or(id);
    match base {
        "fable" => "claude-fable-5-2".into(),
        "opus" | "" => "claude-opus-5-5".into(),
        "sonnet" => "claude-sonnet-5-5".into(),
        "haiku" => "claude-haiku-5-5".into(),
        other => other.to_string(),
    }
}

/// Models a custom endpoint lists. Empty for a plain subscription login, which has no such list.
fn endpoint_models() -> Vec<(String, String)> {
    let Some(ep) = endpoint() else { return Vec::new() };
    let url = format!("{}/v1/models?limit=1000", ep.base);
    let mut req = crate::ai::agent(8).get(&url).header("anthropic-version", "2023-06-01");
    for (k, v) in ep.headers() {
        req = req.header(k, &v);
    }
    let resp = req.call();
    let Some(v) = resp.ok().and_then(|r| crate::ai::read_json(r).ok()) else { return Vec::new() };
    v["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| Some((m["id"].as_str()?.to_string(), m["display_name"].as_str().unwrap_or("").to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// Apps started at login don't get the shell's PATH, so look in the usual places.
pub fn find_binary(s: &Settings) -> Option<PathBuf> {
    let custom = s.claude_path.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(shellexpand(custom));
        return p.exists().then_some(p);
    }
    let home = dirs::home_dir().unwrap_or_default();
    let candidates = [
        home.join(".local/bin/claude"),
        home.join(".claude/local/claude"),
        PathBuf::from("/opt/homebrew/bin/claude"),
        PathBuf::from("/usr/local/bin/claude"),
        home.join(".npm-global/bin/claude"),
        home.join(".bun/bin/claude"),
    ];
    if let Some(p) = candidates.into_iter().find(|p| p.exists()) {
        return Some(p);
    }
    let out = Command::new("/bin/zsh").arg("-lc").arg("command -v claude").output().ok()?;
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!p.is_empty() && PathBuf::from(&p).exists()).then(|| PathBuf::from(p))
}

fn shellexpand(p: &str) -> String {
    match p.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest).to_string_lossy().into_owned(),
        None => p.to_string(),
    }
}

fn command(bin: &PathBuf) -> Command {
    let mut c = Command::new(bin);
    for k in STRIP_ENV {
        c.env_remove(k);
    }
    c.env("CLAUDE_CODE_ENTRYPOINT", "iris");
    let home = dirs::home_dir().unwrap_or_default();
    let path = std::env::var("PATH").unwrap_or_default();
    c.env(
        "PATH",
        format!("{}:{}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:{path}", home.join(".local/bin").display(), bin.parent().map(|p| p.display().to_string()).unwrap_or_default()),
    );
    c.current_dir(paths::claude_cwd());
    c
}

/// Cheap sign-in check: `claude auth status --json` makes no model request.
pub fn status(s: &Settings) -> Status {
    let listed = std::thread::spawn(endpoint_models);
    if let Some(ep) = endpoint() {
        // answers go straight to the endpoint (agent.rs); the CLI isn't needed for chats
        let host = ep.base.split("://").nth(1).unwrap_or(&ep.base).to_string();
        return Status {
            installed: find_binary(s).is_some(),
            signed_in: true,
            method: "custom endpoint".into(),
            path: find_binary(s).map(|b| b.display().to_string()).unwrap_or_default(),
            detail: format!("Talking to your Claude endpoint directly ({host}), the one Claude Code uses: fast, streamed and cached."),
            models: model_catalogue(&listed.join().unwrap_or_default()),
        };
    }
    let endpoint = listed;
    let Some(bin) = find_binary(s) else {
        return Status { detail: "Claude Code isn't installed (or isn't where I looked).".into(), models: model_catalogue(&[]), ..Default::default() };
    };
    let mut st = Status { installed: true, path: bin.display().to_string(), ..Default::default() };
    match run_with_timeout(command(&bin).args(["auth", "status", "--json"]), None, Duration::from_secs(25)) {
        Ok((out, _)) => match serde_json::from_str::<Value>(&out) {
            Ok(v) => {
                st.signed_in = v["loggedIn"].as_bool().unwrap_or(false);
                st.method = v["authMethod"].as_str().unwrap_or("").to_string();
                if std::env::var("ANTHROPIC_BASE_URL").is_ok() {
                    st.method = "custom endpoint".into();
                    st.signed_in = true;
                }
                st.detail = if st.signed_in {
                    match st.method.as_str() {
                        "oauth_token" | "claude.ai" => "Signed in with your Claude subscription.".into(),
                        "" => "Signed in.".into(),
                        m => format!("Signed in ({m})."),
                    }
                } else {
                    "Not signed in. Click Sign in to Claude.".into()
                };
            }
            Err(_) => st.detail = format!("Couldn't read the sign-in status: {}", out.chars().take(160).collect::<String>()),
        },
        Err(e) => st.detail = e,
    }
    st.models = model_catalogue(&endpoint.join().unwrap_or_default());
    st
}

/// Opens Terminal running `claude auth login`.
pub fn open_login(s: &Settings) -> Result<(), String> {
    let bin = find_binary(s).ok_or("Install Claude Code first (claude.com/claude-code), then try again.")?;
    let cmd = format!("unset CLAUDECODE CLAUDE_CODE_ENTRYPOINT; '{}' auth login", bin.display());
    let script = format!("tell application \"Terminal\"\n activate\n do script \"{}\"\nend tell", cmd.replace('\\', "\\\\").replace('"', "\\\""));
    let ok = Command::new("osascript").arg("-e").arg(script).status().map(|s| s.success()).unwrap_or(false);
    if ok { Ok(()) } else { Err("Couldn't open Terminal. Run `claude auth login` yourself, then come back.".into()) }
}

/// Runs a command, feeding `stdin`, returning (stdout, stderr). stdout and stderr stay separate.
fn run_with_timeout(cmd: &mut Command, stdin: Option<String>, limit: Duration) -> Result<(String, String), String> {
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start Claude Code: {e}"))?;
    if let (Some(text), Some(mut sin)) = (stdin, child.stdin.take()) {
        std::thread::spawn(move || {
            let _ = sin.write_all(text.as_bytes());
        });
    }
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let ho = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = so.read_to_string(&mut s);
        s
    });
    let he = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            return Err("Claude took too long to answer.".into());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok((ho.join().unwrap_or_default(), he.join().unwrap_or_default()))
}

fn base_args(model: &str, effort: &str, system: &str) -> Vec<String> {
    let mut a: Vec<String> = vec!["-p".into()];
    if !model.trim().is_empty() {
        a.push("--model".into());
        a.push(model.trim().into());
    }
    let effort = effort.trim().to_lowercase();
    if EFFORTS.contains(&effort.as_str()) {
        a.push("--effort".into());
        a.push(effort);
    }
    a.extend(
        [
            "--system-prompt",
            system,
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--permission-mode",
            "dontAsk",
            "--no-session-persistence",
            "--settings",
            r#"{"disableAllHooks":true}"#,
        ]
        .map(String::from),
    );
    a
}

fn error_from(v: &Value, stderr: &str) -> String {
    let msg = v["result"].as_str().filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| stderr.lines().last().unwrap_or("").to_string());
    let low = msg.to_lowercase();
    if low.contains("log in") || low.contains("login") || low.contains("authentication") || low.contains("/login") {
        "Claude isn't signed in. Open Settings and click Sign in to Claude.".into()
    } else if low.contains("limit") {
        format!("You've hit your Claude usage limit for now. {msg}")
    } else if msg.is_empty() {
        "Claude didn't answer. Check Settings → Brain.".into()
    } else {
        format!("Claude said: {msg}")
    }
}

/// The tools a run may use: Claude Code's own web search and fetch (when allowed in Settings)
/// and Iris's MCP server (mcp.rs): OCR, memory, skills and project APIs as the
/// chat has them, plus computer control in Full Access (`ctx.control`). Nothing else of Claude
/// Code's (Bash, Edit, Read…) is ever switched on. Returns the arguments and whether any tool is on.
fn tool_args(s: &Settings, reach: Reach, ctx: &RunCtx) -> Result<(Vec<String>, bool), String> {
    let mut args = Vec::new();
    let mut allowed: Vec<String> = Vec::new();
    let web = reach != Reach::Plain && s.web_access;
    args.extend(["--tools".into(), if web { "WebSearch,WebFetch" } else { "" }.to_string()]);
    if web {
        allowed.extend(["WebSearch".into(), "WebFetch".into()]);
    }
    let mut ctx = ctx.clone();
    ctx.control &= reach == Reach::Control;
    if reach != Reach::Plain && !crate::control::enabled_tools(s, &ctx).is_empty() {
        let cfg = crate::mcp::config_file(&ctx)?;
        args.extend(["--mcp-config".into(), cfg.to_string_lossy().into_owned()]);
        allowed.push("mcp__iris".into());
    }
    let any = !allowed.is_empty();
    if any {
        args.push("--allowedTools".into());
        args.push(allowed.join(","));
    }
    Ok((args, any))
}

/// The big models fall back to Sonnet when they're overloaded, so a turn isn't lost.
fn fallback_args(model: &str) -> Vec<String> {
    let m = model.trim().to_lowercase();
    if m.contains("opus") || m.contains("fable") {
        vec!["--fallback-model".into(), "sonnet".into()]
    } else {
        Vec::new()
    }
}

/// A companion turn: one user message (text + screenshots), streamed back.
/// `on_text` gets the whole answer so far each time more arrives.
/// Unless `reach` is `Plain`, Claude may search the web, read pages and OCR (see `tool_args`);
/// with `Reach::Control` it may also operate the computer through Iris's own MCP
/// server (mcp.rs).
#[allow(clippy::too_many_arguments)]
pub fn think_stream(s: &Settings, model: &str, effort: &str, system: &str, content: Vec<Value>, reach: Reach, ctx: &RunCtx, mut on_text: impl FnMut(&str)) -> Result<String, String> {
    let bin = find_binary(s).ok_or("Claude Code isn't installed. Install it, or pick another brain in Settings.")?;
    let mut args = base_args(model, effort, system);
    args.extend(fallback_args(model));
    args.extend(["--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"].map(String::from));
    let (tools, any_tools) = tool_args(s, reach, ctx)?;
    args.extend(tools);
    // working on the computer takes longer than answering; looking things up sits in between
    let limit = if reach == Reach::Control {
        Duration::from_secs(60 * 30)
    } else if any_tools {
        Duration::from_secs(600)
    } else {
        Duration::from_secs(240)
    };
    let mut cmd = command(&bin);
    if any_tools {
        // Claude Code 2.1 marks too many cache points once a tool has been used, and the API
        // refuses the second round ("A maximum of 4 blocks with cache_control"); without
        // prompt caching the tool loop works.
        cmd.env("DISABLE_PROMPT_CACHING", "1");
    }
    cmd.args(&args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start Claude Code: {e}"))?;
    *CURRENT.lock().unwrap() = Some(child.id());
    let line = json!({"type": "user", "message": {"role": "user", "content": content}}).to_string() + "\n";
    if let Some(mut sin) = child.stdin.take() {
        std::thread::spawn(move || {
            let _ = sin.write_all(line.as_bytes());
            // dropping stdin tells Claude this is the only message
        });
    }
    let mut se = child.stderr.take().unwrap();
    let he = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        s
    });
    let id = child.id();
    let watchdog = std::thread::spawn(move || {
        let start = Instant::now();
        while start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(250));
            if *CURRENT.lock().unwrap() != Some(id) {
                return;
            }
        }
        stop_current();
    });
    let mut text = String::new();
    let mut result: Option<Value> = None;
    for l in BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
        match v["type"].as_str() {
            Some("stream_event") => {
                let ev = &v["event"];
                if ev["type"] == "content_block_delta" && ev["delta"]["type"] == "text_delta" {
                    if let Some(t) = ev["delta"]["text"].as_str() {
                        text.push_str(t);
                        on_text(&text);
                    }
                } else if ev["type"] == "message_start" && !text.is_empty() {
                    // a new reply after using a tool: show only the latest words
                    text.clear();
                }
            }
            Some("result") => result = Some(v),
            _ => {}
        }
    }
    let _ = child.wait();
    let stderr = he.join().unwrap_or_default();
    let was_current = {
        let mut c = CURRENT.lock().unwrap();
        let mine = *c == Some(id);
        if mine {
            *c = None;
        }
        mine
    };
    drop(watchdog);
    match result {
        Some(v) if v["is_error"].as_bool() == Some(false) => Ok(v["result"].as_str().map(str::to_string).unwrap_or(text)),
        Some(v) => Err(error_from(&v, &stderr)),
        None if !was_current => Err(String::new()), // stopped on purpose
        None => Err(error_from(&Value::Null, &stderr)),
    }
}

/// Stops the companion turn that's running, if any.
pub fn stop_current() {
    if let Some(pid) = CURRENT.lock().unwrap().take() {
        let _ = Command::new("kill").arg(pid.to_string()).status();
    }
}

/// A one-shot call (background jobs). `reach` is never `Control`: jobs run unattended, so they
/// may look things up and OCR but never operate the Mac.
#[allow(clippy::too_many_arguments)]
pub fn one_shot(s: &Settings, model: &str, effort: &str, system: &str, prompt: &str, reach: Reach, ctx: &RunCtx, cwd: Option<PathBuf>, limit: Duration) -> Result<String, String> {
    let bin = find_binary(s).ok_or("Claude Code isn't installed. Install it, or pick another brain in Settings.")?;
    let mut args = base_args(model, effort, system);
    args.extend(fallback_args(model));
    args.extend(["--output-format".into(), "json".into()]);
    let reach = if reach == Reach::Control { Reach::LookUp } else { reach };
    let (tools, any_tools) = tool_args(s, reach, ctx)?;
    args.extend(tools);
    let mut cmd = command(&bin);
    if any_tools {
        // see think_stream: tool loops fail with prompt caching on in Claude Code 2.1
        cmd.env("DISABLE_PROMPT_CACHING", "1");
    }
    cmd.args(&args);
    if let Some(d) = cwd {
        let _ = std::fs::create_dir_all(&d);
        cmd.current_dir(d);
    }
    let (out, err) = run_with_timeout(&mut cmd, Some(prompt.to_string()), limit)?;
    let v: Value = serde_json::from_str(out.trim()).map_err(|_| error_from(&Value::Null, &err))?;
    if v["is_error"].as_bool() == Some(false) {
        Ok(v["result"].as_str().unwrap_or("").to_string())
    } else {
        Err(error_from(&v, &err))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_is_passed_only_when_known() {
        let a = base_args("claude-opus-5-5", "High", "sys");
        let i = a.iter().position(|x| x == "--effort").unwrap();
        assert_eq!(a[i + 1], "high");
        assert!(a.windows(2).any(|w| w[0] == "--model" && w[1] == "claude-opus-5-5"));
        assert!(!base_args("opus", "", "sys").contains(&"--effort".to_string()));
        assert!(!base_args("opus", "turbo", "sys").contains(&"--effort".to_string()));
    }

    #[test]
    fn aliases_become_api_ids() {
        assert_eq!(api_model("opus"), "claude-opus-5-5");
        assert_eq!(api_model("haiku"), "claude-haiku-5-5");
        assert_eq!(api_model("fable"), "claude-fable-5-2");
        assert_eq!(api_model("claude-opus-5-5[1m]"), "claude-opus-5-5");
        assert_eq!(api_model(" claude-sonnet-4-6 "), "claude-sonnet-4-6");
        assert_eq!(api_model(""), "claude-opus-5-5");
    }

    #[test]
    fn catalogue_adds_endpoint_models_once() {
        let v = model_catalogue(&[
            ("claude-opus-4-7".into(), "Claude Opus 4.7".into()),
            ("claude-haiku-4-5-20251001".into(), String::new()),
            ("grok-4.7".into(), String::new()),
        ]);
        assert_eq!(v.iter().filter(|m| m.id == "claude-opus-4-7").count(), 1);
        let g = v.iter().find(|m| m.id == "claude-haiku-4-5-20251001").unwrap();
        assert_eq!((g.label.as_str(), g.group.as_str()), ("claude-haiku-4-5-20251001", "From your endpoint"));
        assert!(!v.iter().any(|m| m.id == "grok-4.7"));
        assert!(v.iter().any(|m| m.id == "claude-opus-5-5" && m.label == "Opus 5.5"));
    }
}
