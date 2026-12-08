//! The tool loop: send the request with the allowed tools (looking up and reading files, OCR,
//! memory, skills, project APIs, computer control in Full Access, and the API's own web search and
//! web fetch, which run on its servers), carry out what the AI picks (each action cleared with the
//! core first, see control.rs), show it the screen again, and repeat until it answers.
//!
//! The Claude brain talks straight to the endpoint Claude Code is configured with (claude.rs
//! `endpoint`), the Anthropic brain to api.anthropic.com with the person's key. Answers stream in,
//! the stable start of every request is cached between rounds, and look-ups run in parallel.
//! (Without an endpoint the Claude brain falls back to the CLI, which runs this loop itself against
//! mcp.rs.)

use crate::ai::{self, Endpoint, Turn};
use crate::control::{self, Gatekeeper, RunCtx, ToolDef};
use crate::screen::Shot;
use crate::settings::{Brain, Settings};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

struct Call {
    id: String,
    name: String,
    input: Value,
}

/// Images kept in the working history (older ones are dropped to save tokens).
const KEEP_SCREENSHOT_ROUNDS: usize = 3;
/// Model rounds, a backstop on top of the core's step limit.
const MAX_ROUNDS: usize = 200;

/// Set once an endpoint turns down adaptive thinking or the server web tools, so later requests
/// leave them out instead of failing first.
static NO_THINKING: AtomicBool = AtomicBool::new(false);
static NO_WEB_TOOLS: AtomicBool = AtomicBool::new(false);

/// How a request went, for turns.log.
#[derive(Default, Debug)]
pub struct Stats {
    pub rounds: u32,
    /// From the first request going out to the first word (or tool call) coming back.
    pub first_token_ms: Option<u128>,
    pub tool_ms: u128,
    pub cached_tokens: u64,
}

/// Which model, how hard it thinks, and where it lives.
struct Spec {
    endpoint: Endpoint,
    model: String,
    effort: String,
    max_tokens: u32,
}

fn spec(s: &Settings, endpoint: Endpoint, fast: bool, max_tokens: u32) -> Spec {
    let (model, effort) = match (s.brain, fast) {
        (Brain::Anthropic, false) => (s.anthropic_model.clone(), s.claude_effort.clone()),
        (Brain::Anthropic, true) => (s.anthropic_fast_model.clone(), s.claude_fast_effort.clone()),
        (_, false) => (s.claude_model.clone(), s.claude_effort.clone()),
        (_, true) => (s.claude_fast_model.clone(), s.claude_fast_effort.clone()),
    };
    Spec { endpoint, model: crate::claude::api_model(&model), effort: effort.trim().to_lowercase(), max_tokens }
}

/// Run one request with tools. Blocking; call from a worker thread. `on_text` gets the newest
/// reply so far while it streams.
#[allow(clippy::too_many_arguments)]
pub fn run(
    s: &Settings,
    system: &str,
    history: &[Turn],
    shots: &[Shot],
    ctx: &RunCtx,
    gk: &(dyn Gatekeeper + Sync),
    cancel: &AtomicBool,
    on_text: &mut dyn FnMut(&str),
    stats: &mut Stats,
) -> Result<String, String> {
    let tools = control::enabled_tools(s, ctx);
    if s.brain == Brain::OpenAI {
        return openai::run(s, system, history, shots, ctx, gk, cancel, &tools);
    }
    let endpoint = ai::endpoint(s).ok_or("There's no endpoint to talk to.")?;
    let spec = spec(s, endpoint, false, 8000);
    let mut convo = Convo::new(system, history, shots, &tools, s.web_access);
    let screens = shots.len().max(1);
    let started = Instant::now();
    // text from turns the API paused mid-way (long server-side searches), kept for the answer
    let mut carry = String::new();
    for _ in 0..MAX_ROUNDS {
        if cancel.load(Ordering::Relaxed) {
            return Err(String::new());
        }
        convo.prune_images(KEEP_SCREENSHOT_ROUNDS * screens);
        stats.rounds += 1;
        let round = convo.send(&spec, cancel, &mut |t| {
            if stats.first_token_ms.is_none() {
                stats.first_token_ms = Some(started.elapsed().as_millis());
            }
            on_text(&format!("{carry}{t}"));
        })?;
        if stats.first_token_ms.is_none() {
            stats.first_token_ms = Some(started.elapsed().as_millis());
        }
        stats.cached_tokens += round.cached;
        if round.stop == "pause_turn" {
            // send the conversation back as it is and the API carries on
            carry.push_str(&round.text);
            continue;
        }
        let calls = round.calls;
        if calls.is_empty() {
            return Ok(carry + &round.text);
        }
        carry.clear();
        let t0 = Instant::now();
        let (results, fresh) = run_calls(s, ctx, gk, cancel, calls);
        stats.tool_ms += t0.elapsed().as_millis();
        convo.add_results(results, fresh.as_deref());
    }
    Ok("I stopped after a lot of steps. Ask me to keep going if you like.".into())
}

/// Carries out one round of tool calls. Look-ups run at the same time; actions on the screen
/// run one after another, in the order asked. Returns (id, text, error) per call, in order, and
/// the newest screenshots any action took.
fn run_calls(s: &Settings, ctx: &RunCtx, gk: &(dyn Gatekeeper + Sync), cancel: &AtomicBool, calls: Vec<Call>) -> (Vec<(String, String, bool)>, Option<Vec<Shot>>) {
    let mut out: Vec<Option<(String, String, bool)>> = vec![None; calls.len()];
    let mut fresh: Option<Vec<Shot>> = None;
    std::thread::scope(|scope| {
        let parallel: Vec<_> = calls
            .iter()
            .enumerate()
            .filter(|(_, c)| control::runs_in_parallel(&c.name))
            .map(|(i, c)| (i, scope.spawn(move || control::run_tool(gk, s, ctx, &c.name, &c.input))))
            .collect();
        for (i, c) in calls.iter().enumerate() {
            if control::runs_in_parallel(&c.name) {
                continue;
            }
            if cancel.load(Ordering::Relaxed) {
                out[i] = Some((c.id.clone(), "Stopped by the person (Esc).".into(), true));
                continue;
            }
            let run = control::run_tool(gk, s, ctx, &c.name, &c.input);
            if !run.shots.is_empty() {
                fresh = Some(run.shots);
            }
            out[i] = Some((c.id.clone(), run.text, run.error));
        }
        for (i, h) in parallel {
            let run = h.join().unwrap_or(control::ToolRun { text: "That tool crashed.".into(), error: true, shots: Vec::new() });
            out[i] = Some((calls[i].id.clone(), run.text, run.error));
        }
    });
    (out.into_iter().flatten().collect(), fresh)
}

/// One request with no tools (titles, memory notes, dictation clean-up, skill updates), streamed.
pub fn complete(s: &Settings, fast: bool, system: &str, history: &[Turn], images: &[Shot], max_tokens: u32, on_text: &mut dyn FnMut(&str)) -> Result<String, String> {
    let endpoint = ai::endpoint(s).ok_or("There's no endpoint to talk to.")?;
    let spec = spec(s, endpoint, fast, max_tokens.max(1024));
    let mut convo = Convo::new(system, history, images, &[], false);
    let never = AtomicBool::new(false);
    let round = convo.send(&spec, &never, on_text)?;
    Ok(round.text)
}

/// What one round brought back.
struct Round {
    text: String,
    calls: Vec<Call>,
    stop: String,
    cached: u64,
}

/// The conversation in the Messages API's shape.
struct Convo {
    system: String,
    messages: Vec<Value>,
    tools: Vec<Value>,
    web: bool,
}

fn image_blocks(shots: &[Shot]) -> Vec<Value> {
    let mut v = Vec::new();
    for shot in shots {
        v.push(json!({"type": "text", "text": shot.label()}));
        v.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": shot.jpeg_base64}}));
    }
    v
}

/// The API's own web search and web fetch. These versions work through proxies too (the newer
/// ones run code on the server, which proxies tend to refuse).
fn web_tools() -> Vec<Value> {
    vec![
        json!({"type": "web_search_20250305", "name": "web_search", "max_uses": 8}),
        json!({"type": "web_fetch_20250910", "name": "web_fetch", "max_uses": 8}),
    ]
}

impl Convo {
    fn new(system: &str, history: &[Turn], shots: &[Shot], tools: &[ToolDef], web: bool) -> Self {
        let mut messages = Vec::new();
        let (last, earlier) = history.split_last().map(|(l, e)| (Some(l), e)).unwrap_or((None, &[]));
        for t in earlier {
            messages.push(json!({"role": if t.user {"user"} else {"assistant"}, "content": if t.text.is_empty() { "(no words)" } else { &t.text }}));
        }
        let mut content = image_blocks(shots);
        let ask = last.map(|t| t.text.as_str()).filter(|t| !t.is_empty()).unwrap_or("(no words)");
        content.push(json!({"type": "text", "text": ask}));
        messages.push(json!({"role": "user", "content": content}));
        let tools = tools.iter().map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema})).collect();
        Self { system: system.to_string(), messages, tools, web }
    }

    fn body(&self, spec: &Spec) -> Value {
        let mut body = json!({
            "model": spec.model,
            "max_tokens": spec.max_tokens,
            "stream": true,
            "system": [{"type": "text", "text": self.system, "cache_control": {"type": "ephemeral"}}],
            "messages": self.messages,
        });
        let mut tools = self.tools.clone();
        if self.web && !NO_WEB_TOOLS.load(Ordering::Relaxed) {
            tools.extend(web_tools());
        }
        if let Some(last) = tools.last_mut() {
            last["cache_control"] = json!({"type": "ephemeral"});
        }
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools);
        }
        if !spec.effort.is_empty() && !NO_THINKING.load(Ordering::Relaxed) {
            body["thinking"] = json!({"type": "adaptive"});
            body["output_config"] = json!({"effort": spec.effort});
        }
        body
    }

    /// One streamed round trip. Unsupported extras (thinking, web tools) are dropped and the
    /// request is sent once more.
    fn send(&mut self, spec: &Spec, cancel: &AtomicBool, on_text: &mut dyn FnMut(&str)) -> Result<Round, String> {
        self.mark_cache();
        let mut tries = 0;
        let resp = loop {
            tries += 1;
            let mut req = ai::agent(600).post(&format!("{}/v1/messages", spec.endpoint.base)).header("anthropic-version", "2023-06-01");
            for (k, v) in spec.endpoint.headers() {
                req = req.header(k, &v);
            }
            let resp = req.send_json(&self.body(spec)).map_err(|e| format!("Couldn't reach Claude: {e}"))?;
            let status = resp.status().as_u16();
            if status < 400 {
                break resp;
            }
            let msg = raw_error(resp);
            let low = msg.to_lowercase();
            if status == 400 && tries < 3 {
                if (low.contains("thinking") || low.contains("effort") || low.contains("output_config")) && !NO_THINKING.swap(true, Ordering::Relaxed) {
                    continue;
                }
                if (low.contains("web_search") || low.contains("web_fetch") || low.contains("tool")) && self.web && !NO_WEB_TOOLS.swap(true, Ordering::Relaxed) {
                    continue;
                }
            }
            return Err(endpoint_error(status, &msg));
        };
        let mut sse = Sse::default();
        let mut event = String::new();
        for line in BufReader::new(resp.into_body().into_reader()).lines() {
            if cancel.load(Ordering::Relaxed) {
                return Err(String::new());
            }
            let line = line.map_err(|e| format!("The answer stopped arriving: {e}"))?;
            if let Some(e) = line.strip_prefix("event:") {
                event = e.trim().to_string();
            } else if let Some(d) = line.strip_prefix("data:") {
                if sse.feed(&event, d.trim()) {
                    on_text(&sse.text);
                }
                if sse.done {
                    break;
                }
            }
        }
        if let Some(e) = sse.error.take() {
            return Err(endpoint_error(0, &e));
        }
        let calls = sse
            .blocks
            .iter()
            .filter(|b| b["type"] == "tool_use")
            .map(|b| Call { id: b["id"].as_str().unwrap_or("").to_string(), name: b["name"].as_str().unwrap_or("").to_string(), input: b["input"].clone() })
            .collect();
        // server tool calls, their results and thinking stay in the assistant turn unchanged
        if !sse.blocks.is_empty() {
            self.messages.push(json!({"role": "assistant", "content": sse.blocks}));
        }
        Ok(Round { text: sse.text, calls, stop: sse.stop.unwrap_or_default(), cached: sse.cached })
    }

    /// One rolling cache point on the newest message (the system prompt and tools carry the
    /// other two), so each round re-reads everything before it from the cache.
    fn mark_cache(&mut self) {
        for m in self.messages.iter_mut() {
            if let Some(c) = m["content"].as_array_mut() {
                for b in c.iter_mut() {
                    if let Some(o) = b.as_object_mut() {
                        o.remove("cache_control");
                    }
                }
            }
        }
        if let Some(last) = self.messages.last_mut() {
            if last["content"].is_string() {
                let text = last["content"].as_str().unwrap_or("").to_string();
                last["content"] = json!([{"type": "text", "text": text}]);
            }
            if let Some(b) = last["content"].as_array_mut().and_then(|c| c.last_mut()) {
                b["cache_control"] = json!({"type": "ephemeral"});
            }
        }
    }

    /// Hand back what each action did, plus the screen afterwards.
    fn add_results(&mut self, results: Vec<(String, String, bool)>, shots: Option<&[Shot]>) {
        let mut blocks: Vec<Value> = results
            .into_iter()
            .map(|(id, text, error)| {
                json!({"type": "tool_result", "tool_use_id": id, "content": [{"type": "text", "text": if text.is_empty() { "Done.".to_string() } else { text }}], "is_error": error})
            })
            .collect();
        if let (Some(shots), Some(last)) = (shots, blocks.last_mut()) {
            if let Some(c) = last["content"].as_array_mut() {
                c.push(json!({"type": "text", "text": "The screens now:"}));
                c.extend(image_blocks(shots));
            }
        }
        self.messages.push(json!({"role": "user", "content": blocks}));
    }

    /// Keep only the newest `keep` images; older ones become a short placeholder.
    fn prune_images(&mut self, keep: usize) {
        prune(&mut self.messages, keep);
    }
}

fn prune(messages: &mut [Value], keep: usize) {
    let mut seen = 0usize;
    for m in messages.iter_mut().rev() {
        let Some(content) = m.get_mut("content").and_then(|c| c.as_array_mut()) else { continue };
        for block in content.iter_mut().rev() {
            if let Some(inner) = block.get_mut("content").and_then(|c| c.as_array_mut()) {
                for b in inner.iter_mut().rev() {
                    prune_block(b, &mut seen, keep);
                }
            } else {
                prune_block(block, &mut seen, keep);
            }
        }
    }
}

fn prune_block(b: &mut Value, seen: &mut usize, keep: usize) {
    let t = b["type"].as_str().unwrap_or("");
    if t == "image" || t == "image_url" {
        *seen += 1;
        if *seen > keep {
            *b = json!({"type": "text", "text": "[older screenshot removed]"});
        }
    }
}

/// The API's own words for what went wrong.
fn raw_error(mut resp: ureq::http::Response<ureq::Body>) -> String {
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| text.chars().take(300).collect())
}

fn endpoint_error(status: u16, msg: &str) -> String {
    let low = msg.to_lowercase();
    match status {
        401 | 403 => format!("Claude turned the request down ({status}). Check Settings → Brain. {msg}"),
        429 => "Claude is rate-limiting right now. Give it a moment and ask again.".into(),
        529 => "Claude is overloaded right now. Try again in a moment.".into(),
        _ if low.contains("overloaded") => "Claude is overloaded right now. Try again in a moment.".into(),
        _ if low.contains("rate") && low.contains("limit") => "Claude is rate-limiting right now. Give it a moment and ask again.".into(),
        _ if msg.is_empty() => "Claude didn't answer.".into(),
        _ => format!("Claude said: {msg}"),
    }
}

/// Puts a streamed reply back together from its server-sent events.
#[derive(Default)]
struct Sse {
    blocks: Vec<Value>,
    /// Tool input arriving in pieces, by block index.
    json: HashMap<usize, String>,
    /// All the reply's words so far.
    text: String,
    stop: Option<String>,
    cached: u64,
    error: Option<String>,
    done: bool,
}

impl Sse {
    /// Takes one event; true when the text grew.
    fn feed(&mut self, event: &str, data: &str) -> bool {
        let Ok(v) = serde_json::from_str::<Value>(data) else { return false };
        let kind = v["type"].as_str().unwrap_or(event);
        match kind {
            "message_start" => {
                let u = &v["message"]["usage"];
                self.cached = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
            }
            "content_block_start" => {
                let i = v["index"].as_u64().unwrap_or(self.blocks.len() as u64) as usize;
                let mut b = v["content_block"].clone();
                // tool input arrives as JSON text in pieces; the start carries an empty object
                if matches!(b["type"].as_str(), Some("tool_use" | "server_tool_use")) {
                    self.json.insert(i, String::new());
                }
                if b["type"] == "text" && b["text"].is_null() {
                    b["text"] = json!("");
                }
                while self.blocks.len() <= i {
                    self.blocks.push(Value::Null);
                }
                self.blocks[i] = b;
            }
            "content_block_delta" => {
                let i = v["index"].as_u64().unwrap_or(0) as usize;
                let d = &v["delta"];
                let Some(b) = self.blocks.get_mut(i) else { return false };
                match d["type"].as_str() {
                    Some("text_delta") => {
                        let t = d["text"].as_str().unwrap_or("");
                        let joined = format!("{}{t}", b["text"].as_str().unwrap_or(""));
                        b["text"] = json!(joined);
                        self.text.push_str(t);
                        return !t.is_empty();
                    }
                    Some("input_json_delta") => self.json.entry(i).or_default().push_str(d["partial_json"].as_str().unwrap_or("")),
                    Some("thinking_delta") => {
                        let joined = format!("{}{}", b["thinking"].as_str().unwrap_or(""), d["thinking"].as_str().unwrap_or(""));
                        b["thinking"] = json!(joined);
                    }
                    Some("signature_delta") => b["signature"] = json!(format!("{}{}", b["signature"].as_str().unwrap_or(""), d["signature"].as_str().unwrap_or(""))),
                    Some("citations_delta") => {
                        if !b["citations"].is_array() {
                            b["citations"] = json!([]);
                        }
                        if let Some(a) = b["citations"].as_array_mut() {
                            a.push(d["citation"].clone());
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let i = v["index"].as_u64().unwrap_or(0) as usize;
                if let (Some(raw), Some(b)) = (self.json.remove(&i), self.blocks.get_mut(i)) {
                    b["input"] = if raw.trim().is_empty() { json!({}) } else { serde_json::from_str(&raw).unwrap_or(json!({})) };
                }
            }
            "message_delta" => {
                if let Some(s) = v["delta"]["stop_reason"].as_str() {
                    self.stop = Some(s.to_string());
                }
            }
            "message_stop" => self.done = true,
            "error" => {
                self.error = Some(v["error"]["message"].as_str().unwrap_or("The answer broke off.").to_string());
                self.done = true;
            }
            _ => {}
        }
        false
    }
}

/// The OpenAI brain's own loop (Chat Completions, no streaming).
mod openai {
    use super::*;

    pub fn run(s: &Settings, system: &str, history: &[Turn], shots: &[Shot], ctx: &RunCtx, gk: &(dyn Gatekeeper + Sync), cancel: &AtomicBool, tools: &[ToolDef]) -> Result<String, String> {
        let mut messages = vec![json!({"role": "system", "content": system})];
        let (last, earlier) = history.split_last().map(|(l, e)| (Some(l), e)).unwrap_or((None, &[]));
        for t in earlier {
            messages.push(json!({"role": if t.user {"user"} else {"assistant"}, "content": t.text}));
        }
        let mut content = images(shots);
        content.push(json!({"type": "text", "text": last.map(|t| t.text.as_str()).unwrap_or("")}));
        messages.push(json!({"role": "user", "content": content}));
        let tools: Vec<Value> = tools.iter().map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.schema}})).collect();
        let screens = shots.len().max(1);
        for _ in 0..MAX_ROUNDS {
            if cancel.load(Ordering::Relaxed) {
                return Err(String::new());
            }
            super::prune(&mut messages, KEEP_SCREENSHOT_ROUNDS * screens);
            let mut body = json!({"model": s.openai_model, "messages": messages});
            if !tools.is_empty() {
                body["tools"] = Value::Array(tools.clone());
            }
            let resp = ai::agent(180)
                .post(ai::OPENAI_CHAT_URL)
                .header("Authorization", format!("Bearer {}", s.openai_key.trim()))
                .send_json(&body)
                .map_err(|e| e.to_string())?;
            let v = ai::read_json(resp)?;
            let msg = v["choices"][0]["message"].clone();
            let calls = calls(&msg);
            let mut keep = json!({"role": "assistant", "content": msg["content"].clone()});
            if !calls.is_empty() {
                keep["tool_calls"] = msg["tool_calls"].clone();
            }
            messages.push(keep);
            if calls.is_empty() {
                return Ok(msg["content"].as_str().unwrap_or("").to_string());
            }
            let (results, fresh) = run_calls(s, ctx, gk, cancel, calls);
            for (id, text, error) in results {
                let t = if error { format!("Error: {text}") } else { text };
                messages.push(json!({"role": "tool", "tool_call_id": id, "content": t}));
            }
            if let Some(shots) = fresh {
                let mut content = vec![json!({"type": "text", "text": "The screens now, after your actions:"})];
                content.extend(images(&shots));
                messages.push(json!({"role": "user", "content": content}));
            }
        }
        Ok("I stopped after a lot of steps. Ask me to keep going if you like.".into())
    }

    fn images(shots: &[Shot]) -> Vec<Value> {
        let mut v = Vec::new();
        for shot in shots {
            v.push(json!({"type": "text", "text": shot.label()}));
            v.push(json!({"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{}", shot.jpeg_base64)}}));
        }
        v
    }

    pub(super) fn calls(msg: &Value) -> Vec<Call> {
        msg["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["type"] == "function" || c.get("function").is_some())
            .map(|c| Call {
                id: c["id"].as_str().unwrap_or("").to_string(),
                name: c["function"]["name"].as_str().unwrap_or("").to_string(),
                input: serde_json::from_str(c["function"]["arguments"].as_str().unwrap_or("{}")).unwrap_or(json!({})),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all(sse: &mut Sse, events: &[&str]) {
        for e in events {
            sse.feed("", e);
        }
    }

    #[test]
    fn stream_rebuilds_text_tools_and_thinking() {
        let mut sse = Sse::default();
        feed_all(
            &mut sse,
            &[
                r#"{"type":"message_start","message":{"usage":{"cache_read_input_tokens":9036}}}"#,
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Search "}}"#,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"first."}}"#,
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}"#,
                r#"{"type":"content_block_stop","index":0}"#,
                r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
                r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Looking"}}"#,
                r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":" now."}}"#,
                r#"{"type":"content_block_stop","index":1}"#,
                r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"tu_1","name":"find_files","input":{}}}"#,
                r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"queries\": [\"itin"}}"#,
                r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"erary\"]}"}}"#,
                r#"{"type":"content_block_stop","index":2}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"}}"#,
                r#"{"type":"message_stop"}"#,
            ],
        );
        assert!(sse.done);
        assert_eq!(sse.cached, 9036);
        assert_eq!(sse.text, "Looking now.");
        assert_eq!(sse.stop.as_deref(), Some("tool_use"));
        assert_eq!(sse.blocks[0]["thinking"], "Search first.");
        assert_eq!(sse.blocks[0]["signature"], "sig");
        assert_eq!(sse.blocks[1]["text"], "Looking now.");
        assert_eq!(sse.blocks[2]["input"]["queries"][0], "itinerary");
        assert!(sse.json.is_empty());
    }

    #[test]
    fn stream_errors_are_kept() {
        let mut sse = Sse::default();
        sse.feed("error", r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#);
        assert!(sse.done);
        assert_eq!(sse.error.as_deref(), Some("Overloaded"));
        assert!(endpoint_error(0, "Overloaded").contains("overloaded"));
        assert!(endpoint_error(429, "x").contains("rate-limiting"));
    }

    #[test]
    fn cache_points_stay_within_the_limit() {
        let mut c = Convo::new("sys", &[Turn { user: true, text: "hi".into() }], &[], &control::all_tools(), true);
        c.messages.push(json!({"role": "assistant", "content": [{"type": "text", "text": "ok"}]}));
        c.add_results(vec![("t1".into(), "done".into(), false)], None);
        c.mark_cache();
        c.mark_cache();
        let spec = Spec { endpoint: Endpoint { base: "http://x".into(), token: "k".into() }, model: "claude-opus-5-5".into(), effort: "low".into(), max_tokens: 100 };
        let body = c.body(&spec);
        let n = body.to_string().matches("cache_control").count();
        assert_eq!(n, 3, "system, last tool and the newest message");
        assert_eq!(body["messages"][2]["content"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["thinking"]["type"], "adaptive");
        assert_eq!(body["output_config"]["effort"], "low");
        assert_eq!(body["tools"].as_array().unwrap().last().unwrap()["name"], "web_fetch");
    }

    #[test]
    fn openai_tool_calls_are_read() {
        let msg = json!({"content": null, "tool_calls": [
            {"id": "call_1", "type": "function", "function": {"name": "press_keys", "arguments": "{\"keys\":\"cmd+t\"}"}}
        ]});
        let calls = openai::calls(&msg);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].input["keys"], "cmd+t");
    }

    #[test]
    fn old_images_are_pruned() {
        let mut messages: Vec<Value> = (0..4)
            .map(|i| json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": format!("t{i}"), "content": [{"type": "image", "source": {}}]}]}))
            .collect();
        prune(&mut messages, 2);
        let images = messages.iter().filter(|m| m["content"][0]["content"][0]["type"] == "image").count();
        assert_eq!(images, 2);
        assert_eq!(messages[3]["content"][0]["content"][0]["type"], "image");
    }

    /// One real request with tools against the configured endpoint: `cargo test -- --ignored direct_smoke --nocapture`.
    #[test]
    #[ignore]
    fn direct_smoke() {
        let mut s = Settings::default();
        s.claude_model = "opus".into();
        s.claude_effort = "low".into();
        struct NoGate;
        impl Gatekeeper for NoGate {
            fn begin(&self, _: &str, _: &str, _: &str, _: bool, _: Option<(f32, f32)>) -> control::Gate {
                control::Gate::Stop("no actions in tests".into())
            }
            fn end(&self) {}
            fn hide(&self) {}
        }
        let ctx = RunCtx::default();
        let mut stats = Stats::default();
        let t0 = Instant::now();
        let r = run(
            &s,
            "You are a fast assistant on the user's Mac. Use find_files right away for anything about their files; answer in one line.",
            &[Turn { user: true, text: "Find my travel itinerary from Northeastern, the one with travel dates ending December 19.".into() }],
            &[],
            &ctx,
            &NoGate,
            &AtomicBool::new(false),
            &mut |_| {},
            &mut stats,
        );
        eprintln!("{:?}\n{:?} in {} ms", r, stats, t0.elapsed().as_millis());
        assert!(r.is_ok());
    }
}
