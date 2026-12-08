//! Seeing the whole of what's on screen, not just the part in view: the text of
//! the windows through Accessibility (bin/look-helper), and scrolling a view a page
//! at a time for what Accessibility can't read (pictures, canvases, long feeds).

use crate::macos::Rect;
use crate::paths;
use crate::screen::{self, Shot};
use serde_json::{json, Value};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Screen text sent with every question (characters). Kept small so the first answer is quick;
/// [READ:app] and read_ui reach the rest.
pub const CONTEXT_BUDGET: usize = 16_000;
/// A [READ:app] request may bring back more.
pub const READ_BUDGET: usize = 120_000;
/// Pages a [SCROLL] request may capture.
pub const MAX_PAGES: u32 = 6;

pub enum LookError {
    /// Accessibility isn't allowed for Iris.
    NotTrusted,
    Failed(String),
}

impl LookError {
    pub fn note(&self) -> String {
        match self {
            LookError::NotTrusted => "(Screen text unavailable: Accessibility is off for Iris, so only the screenshot shows what's on screen.)".into(),
            LookError::Failed(e) => format!("(Screen text unavailable: {e})"),
        }
    }
}

pub struct ScreenText {
    pub text: String,
    pub apps: Vec<String>,
}

pub fn ready() -> bool {
    paths::resource("bin/look-helper").exists()
}

/// Two pictures look the same (a blinking caret or a ticking clock doesn't count as a change).
fn same_picture(a: &str, b: &str) -> bool {
    use base64::Engine;
    if a == b {
        return true;
    }
    let load = |s: &str| {
        let bytes = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
        let img = image::load_from_memory(&bytes).ok()?;
        Some(img.resize_exact(160, 100, image::imageops::FilterType::Triangle).to_luma8())
    };
    let (Some(x), Some(y)) = (load(a), load(b)) else { return false };
    if x.dimensions() != y.dimensions() {
        return false;
    }
    let changed = x.pixels().zip(y.pixels()).filter(|(p, q)| (p.0[0] as i16 - q.0[0] as i16).abs() > 24).count();
    changed * 100 < (160 * 100) // under 1% of the picture changed
}

/// Text in an image or PDF, read with Apple Vision (PDF pages that carry real text use it as is).
/// Needs no Accessibility.
pub fn ocr(path: &std::path::Path, pages: u32) -> Result<Value, String> {
    let v = run(&["ocr".into(), path.to_string_lossy().into_owned(), "--pages".into(), pages.to_string()], Duration::from_secs(180)).map_err(|e| match e {
        LookError::Failed(m) => format!("OCR failed: {m}"),
        LookError::NotTrusted => "OCR failed.".into(),
    })?;
    match v["error"].as_str() {
        Some(e) => Err(e.to_string()),
        None => Ok(v),
    }
}

/// Spotlight search of file names and contents, ranked, with a snippet per file (the helper's
/// `find`). `req` is `{queries, kind?, folder?, days?, limit?, snippets?}`. Needs no Accessibility.
pub fn find(req: &Value) -> Result<Value, String> {
    let v = run(&["find".into(), req.to_string()], Duration::from_secs(20)).map_err(|e| match e {
        LookError::Failed(m) => format!("Search failed: {m}"),
        LookError::NotTrusted => "Search failed.".into(),
    })?;
    match v["error"].as_str() {
        Some(e) => Err(e.to_string()),
        None => Ok(v),
    }
}

/// The plain text of a document (PDF, Word, RTF, HTML, email, text). A scanned PDF comes back
/// with `scanned: true` and no text, for OCR to take over.
pub fn document_text(path: &std::path::Path, pages: u32, max_chars: usize) -> Result<Value, String> {
    let args = vec!["text".into(), path.to_string_lossy().into_owned(), "--pages".into(), pages.to_string(), "--max".into(), max_chars.to_string()];
    let v = run(&args, Duration::from_secs(60)).map_err(|e| match e {
        LookError::Failed(m) => format!("Couldn't read it: {m}"),
        LookError::NotTrusted => "Couldn't read it.".into(),
    })?;
    match v["error"].as_str() {
        Some(e) => Err(e.to_string()),
        None => Ok(v),
    }
}

/// Asks macOS for Accessibility (its own prompt), when it isn't allowed yet.
pub fn ask_permission() {
    let _ = run(&["trust".into()], Duration::from_secs(10));
}

fn shots_arg(shots: &[Shot]) -> String {
    let v: Vec<Value> = shots
        .iter()
        .filter(|s| s.caption.is_none())
        .map(|s| json!({"index": s.index, "x": s.display.x, "y": s.display.y, "w": s.display.w, "h": s.display.h, "iw": s.width, "ih": s.height}))
        .collect();
    Value::Array(v).to_string()
}

fn run(args: &[String], limit: Duration) -> Result<Value, LookError> {
    let helper = paths::resource("bin/look-helper");
    if !helper.exists() {
        return Err(LookError::Failed("the screen reader helper is missing; rebuild with bundle.sh".into()));
    }
    let mut child = Command::new(&helper)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| LookError::Failed(e.to_string()))?;
    let mut so = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = so.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        if let Ok(Some(st)) = child.try_wait() {
            break st;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(LookError::Failed("reading the windows took too long".into()));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let out = reader.join().unwrap_or_default();
    match status.code() {
        Some(0) => serde_json::from_str(out.trim()).map_err(|e| LookError::Failed(format!("bad answer from the helper: {e}"))),
        Some(2) => Err(LookError::NotTrusted),
        c => Err(LookError::Failed(format!("the helper stopped ({c:?})"))),
    }
}

fn screen_text(v: Value) -> ScreenText {
    ScreenText {
        text: v["text"].as_str().unwrap_or("").to_string(),
        apps: v["apps"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
    }
}

/// The full text of the top windows on screen (not ours), front first.
pub fn context(shots: &[Shot]) -> Result<ScreenText, LookError> {
    let args = vec![
        "context".into(),
        "--exclude-pid".into(),
        std::process::id().to_string(),
        "--shots".into(),
        shots_arg(shots),
        "--budget".into(),
        CONTEXT_BUDGET.to_string(),
    ];
    run(&args, Duration::from_secs(8)).map(screen_text)
}

/// Every window of one app, also ones behind others or minimized.
pub fn read_app(name: &str, shots: &[Shot]) -> Result<ScreenText, LookError> {
    let args = vec!["read".into(), "--app".into(), name.to_string(), "--shots".into(), shots_arg(shots), "--budget".into(), READ_BUDGET.to_string()];
    run(&args, Duration::from_secs(20)).map(screen_text)
}

/// Scrolls the view under (x, y) (image pixels on screen `screen`) a page at a time,
/// taking a picture of each page, then puts it back where it was.
pub fn scroll_capture(shots: &[Shot], screen_ix: Option<usize>, x: f32, y: f32, pages: u32) -> Result<Vec<Shot>, String> {
    let shot = match screen_ix {
        Some(i) => shots.iter().find(|s| s.index == i && s.caption.is_none()),
        None => shots.iter().find(|s| s.caption.is_none()),
    }
    .ok_or("no screenshot to scroll on")?;
    let (gx, gy) = shot.to_screen(x, y);
    let pages = pages.clamp(1, MAX_PAGES);
    let at = |dry: bool| {
        let mut a = vec!["scroll".to_string(), "--x".into(), gx.to_string(), "--y".into(), gy.to_string(), "--exclude-pid".into(), std::process::id().to_string()];
        if dry {
            a.extend(["--dry".into(), "1".into()]);
        }
        run(&a, Duration::from_secs(5))
    };
    let area_of = |v: &Value| Rect {
        x: v["area"]["x"].as_f64().unwrap_or(0.0) as f32,
        y: v["area"]["y"].as_f64().unwrap_or(0.0) as f32,
        w: v["area"]["w"].as_f64().unwrap_or(0.0) as f32,
        h: v["area"]["h"].as_f64().unwrap_or(0.0) as f32,
    };
    let not_trusted = |e: LookError| match e {
        LookError::NotTrusted => "Accessibility is off, so I can't scroll for you.".to_string(),
        LookError::Failed(e) => e,
    };
    // a picture before scrolling, so a step that moves nothing is noticed (and not undone)
    let area = area_of(&at(true).map_err(not_trusted)?);
    let mut last = screen::capture_area(shot.index, area, String::new())?.jpeg_base64;
    let mut tokens: Vec<String> = Vec::new();
    let mut out: Vec<Shot> = Vec::new();
    let mut err = None;
    for k in 0..pages {
        let v = match at(false) {
            Ok(v) if v["ok"].as_bool() == Some(true) => v,
            Ok(_) => break,
            Err(e) => {
                err = Some(not_trusted(e));
                break;
            }
        };
        std::thread::sleep(Duration::from_millis(350));
        let caption = format!("Scrolled down {} page{} (picture of the scrolled area only; don't point at things in it)", k + 1, if k == 0 { "" } else { "s" });
        match screen::capture_area(shot.index, area, caption) {
            Ok(s) if same_picture(&s.jpeg_base64, &last) => break, // nothing moved: the end
            Ok(s) => {
                if let Some(t) = v["token"].as_str() {
                    tokens.push(t.to_string());
                }
                last = s.jpeg_base64.clone();
                out.push(s);
            }
            Err(e) => {
                if let Some(t) = v["token"].as_str() {
                    tokens.push(t.to_string());
                }
                err = Some(e);
                break;
            }
        }
        if v["at_end"].as_bool() == Some(true) {
            break;
        }
    }
    for t in tokens.iter().rev() {
        let _ = run(&["restore".into(), t.clone(), "--exclude-pid".into(), std::process::id().to_string()], Duration::from_secs(5));
    }
    match (out.is_empty(), err) {
        (true, Some(e)) => Err(e),
        (true, None) => Err("there was nothing more to scroll to".into()),
        _ => Ok(out),
    }
}
