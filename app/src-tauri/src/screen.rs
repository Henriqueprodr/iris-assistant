//! Screenshots of every display, sized down for the AI, with the mapping back to
//! screen points so a reply's pixel coordinates land on the right spot.

use crate::macos::{self, Rect};
use base64::Engine;
use image::GenericImageView;

/// Screenshots are sent at most this wide.
pub const MAX_WIDTH: u32 = 1280;

#[derive(Clone)]
pub struct Shot {
    pub index: usize,
    pub display: Rect,
    pub width: u32,
    pub height: u32,
    pub jpeg_base64: String,
    pub has_cursor: bool,
    /// Cursor position in this image's pixels.
    pub cursor_px: Option<(u32, u32)>,
    /// Replaces the usual "Screen N" label (for extra pictures, like scrolled pages).
    pub caption: Option<String>,
}

impl Shot {
    /// Image pixels -> global screen points.
    pub fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.display.x + x * self.display.w / self.width as f32,
            self.display.y + y * self.display.h / self.height as f32,
        )
    }
    pub fn scale(&self) -> f32 {
        self.display.w / self.width as f32
    }
    pub fn label(&self) -> String {
        if let Some(c) = &self.caption {
            return format!("{c} (image dimensions: {} x {} pixels)", self.width, self.height);
        }
        let mut s = format!("Screen {}", self.index + 1);
        if self.has_cursor {
            s.push_str(": user's screen (cursor is here)");
            if let Some((x, y)) = self.cursor_px {
                s.push_str(&format!(", mouse at {x},{y}"));
            }
        }
        s.push_str(&format!(" (image dimensions: {} x {} pixels)", self.width, self.height));
        s
    }
}

/// A full-resolution picture of display `i` (0-based, main display first).
fn grab(i: usize) -> Result<image::DynamicImage, String> {
    let path = std::env::temp_dir().join(format!("iris-screen-{}.png", i + 1));
    let _ = std::fs::remove_file(&path);
    let status = std::process::Command::new("screencapture")
        .arg("-x")
        .arg(format!("-D{}", i + 1))
        .arg("-t")
        .arg("png")
        .arg(&path)
        .status()
        .map_err(|e| format!("screencapture failed: {e}"))?;
    if !status.success() || !path.exists() {
        return Err("screencapture made no picture".into());
    }
    let img = image::open(&path).map_err(|e| format!("Couldn't read the screenshot: {e}"))?;
    let _ = std::fs::remove_file(&path);
    Ok(img)
}

/// Sized down for the AI and encoded: (width, height, jpeg base64).
fn encode(img: image::DynamicImage) -> Result<(u32, u32, String), String> {
    let (w, h) = img.dimensions();
    let img = if w > MAX_WIDTH {
        img.resize(MAX_WIDTH, (h as f32 * MAX_WIDTH as f32 / w as f32) as u32, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let (w, h) = img.dimensions();
    let mut jpeg = Vec::new();
    let rgb = img.to_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
        .encode_image(&rgb)
        .map_err(|e| format!("Couldn't encode the screenshot: {e}"))?;
    Ok((w, h, base64::engine::general_purpose::STANDARD.encode(&jpeg)))
}

pub fn capture_all() -> Result<Vec<Shot>, String> {
    let displays = macos::displays();
    let (cx, cy) = macos::cursor();
    let mut shots = Vec::new();
    for (i, d) in displays.iter().enumerate() {
        let Ok(img) = grab(i) else { continue };
        let (w, h, jpeg_base64) = encode(img)?;
        let has_cursor = d.contains(cx, cy);
        let cursor_px = has_cursor.then(|| {
            (((cx - d.x) * w as f32 / d.w) as u32, ((cy - d.y) * h as f32 / d.h) as u32)
        });
        shots.push(Shot { index: i, display: *d, width: w, height: h, jpeg_base64, has_cursor, cursor_px, caption: None });
    }
    if shots.is_empty() {
        return Err("I couldn't see your screen just now. Turn on Screen Recording for Iris in System Settings.".into());
    }
    // the cursor's screen goes first
    shots.sort_by_key(|s| if s.has_cursor { 0 } else { 1 });
    Ok(shots)
}

/// Display `i` at full resolution, optionally cut down to `area` (global points), saved as a PNG
/// for OCR. The caller removes the file.
pub fn snapshot_png(i: usize, area: Option<Rect>) -> Result<std::path::PathBuf, String> {
    let d = *macos::displays().get(i).ok_or("That screen is gone.")?;
    let mut img = grab(i)?;
    if let Some(a) = area {
        let (iw, ih) = img.dimensions();
        let k = iw as f32 / d.w;
        let x0 = (((a.x - d.x).max(0.0) * k) as u32).min(iw.saturating_sub(1));
        let y0 = (((a.y - d.y).max(0.0) * k) as u32).min(ih.saturating_sub(1));
        let x1 = (((a.x + a.w - d.x) * k) as u32).clamp(x0 + 1, iw);
        let y1 = (((a.y + a.h - d.y) * k) as u32).clamp(y0 + 1, ih);
        img = img.crop_imm(x0, y0, x1 - x0, y1 - y0);
    }
    let path = std::env::temp_dir().join(format!("iris-ocr-{}-{}.png", std::process::id(), i + 1));
    img.save(&path).map_err(|e| format!("Couldn't save the screenshot: {e}"))?;
    Ok(path)
}

/// One display again, cut down to `area` (global points), with a caption.
pub fn capture_area(i: usize, area: Rect, caption: String) -> Result<Shot, String> {
    let d = *macos::displays().get(i).ok_or("That screen is gone.")?;
    let img = grab(i)?;
    let (iw, ih) = img.dimensions();
    let k = iw as f32 / d.w;
    let x0 = ((area.x - d.x).max(0.0) * k) as u32;
    let y0 = ((area.y - d.y).max(0.0) * k) as u32;
    let x1 = (((area.x + area.w - d.x) * k) as u32).min(iw);
    let y1 = (((area.y + area.h - d.y) * k) as u32).min(ih);
    let (img, rect) = if x1 > x0 + 20 && y1 > y0 + 20 {
        let r = Rect { x: d.x + x0 as f32 / k, y: d.y + y0 as f32 / k, w: (x1 - x0) as f32 / k, h: (y1 - y0) as f32 / k };
        (img.crop_imm(x0, y0, x1 - x0, y1 - y0), r)
    } else {
        (img, d)
    };
    let (w, h, jpeg_base64) = encode(img)?;
    Ok(Shot { index: i, display: rect, width: w, height: h, jpeg_base64, has_cursor: false, cursor_px: None, caption: Some(caption) })
}
