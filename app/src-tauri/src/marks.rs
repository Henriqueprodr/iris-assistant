//! Turns a reply's visual tags (screenshot pixels) into marks in global screen
//! points. The overlay window (ui/overlay) draws them.

use crate::screen::Shot;
use crate::tags::{ShapeKind, Visual};
use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MarkKind {
    Ring { cx: f32, cy: f32, r: f32, dashed: bool, target: bool },
    Box { x: f32, y: f32, w: f32, h: f32 },
    Path { pts: Vec<[f32; 2]>, arrow: bool, closed: bool, smooth: bool },
    Paste { x: f32, y: f32 },
}

#[derive(Serialize, Clone, Debug)]
pub struct Mark {
    #[serde(flatten)]
    pub kind: MarkKind,
    pub label: String,
    pub color: [u8; 3],
}

impl Mark {
    /// Where the companion cursor goes to present this mark.
    pub fn anchor(&self) -> (f32, f32) {
        match &self.kind {
            MarkKind::Ring { cx, cy, r, .. } => (cx + r * 0.72, cy + r * 0.72),
            MarkKind::Box { x, y, w, h } => (x + w, y + h),
            MarkKind::Path { pts, .. } => pts.last().map(|p| (p[0], p[1])).unwrap_or((0.0, 0.0)),
            MarkKind::Paste { x, y } => (*x, *y),
        }
    }
}

fn shot_for<'a>(v: &Visual, shots: &'a [Shot]) -> Option<&'a Shot> {
    match v.screen() {
        Some(i) => shots.iter().find(|s| s.index == i).or(shots.first()),
        None => shots.first(),
    }
}

pub fn mark_for(v: &Visual, shots: &[Shot], color: [u8; 3]) -> Option<Mark> {
    let shot = shot_for(v, shots)?;
    let p = |x: f32, y: f32| shot.to_screen(x, y);
    let k = shot.scale();
    let kind = match v {
        Visual::Point { .. } => return None,
        Visual::Target { x, y, r, .. } => {
            let (cx, cy) = p(*x, *y);
            MarkKind::Ring { cx, cy, r: r * k, dashed: false, target: true }
        }
        Visual::Hover { x, y, r, .. } => {
            let (cx, cy) = p(*x, *y);
            MarkKind::Ring { cx, cy, r: r * k, dashed: true, target: false }
        }
        Visual::Highlight { x, y, w, h, .. } => {
            let (x0, y0) = p(*x, *y);
            let (x1, y1) = p(x + w, y + h);
            MarkKind::Box { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
        }
        Visual::Shape { kind, pts, .. } => {
            let gp: Vec<[f32; 2]> = pts.iter().map(|(x, y)| {
                let (a, b) = p(*x, *y);
                [a, b]
            }).collect();
            if gp.is_empty() {
                return None;
            }
            match kind {
                ShapeKind::Circle => {
                    let r = gp.get(1).map(|q| ((q[0] - gp[0][0]).powi(2) + (q[1] - gp[0][1]).powi(2)).sqrt()).unwrap_or(30.0).max(14.0);
                    MarkKind::Ring { cx: gp[0][0], cy: gp[0][1], r, dashed: false, target: false }
                }
                ShapeKind::Arrow => MarkKind::Path { pts: gp, arrow: true, closed: false, smooth: false },
                ShapeKind::Line => MarkKind::Path { pts: gp, arrow: false, closed: false, smooth: false },
                ShapeKind::Curve => MarkKind::Path { pts: gp, arrow: true, closed: false, smooth: true },
                ShapeKind::Polygon => MarkKind::Path { pts: gp, arrow: false, closed: true, smooth: false },
            }
        }
        Visual::Type { x, y, .. } => {
            let (a, b) = p(*x, *y);
            MarkKind::Paste { x: a, y: b }
        }
    };
    Some(Mark { kind, label: v.label().to_string(), color })
}

pub fn point_for(v: &Visual, shots: &[Shot]) -> Option<((f32, f32), String)> {
    let shot = shot_for(v, shots)?;
    let (x, y) = v.anchor();
    Some((shot.to_screen(x, y), v.label().to_string()))
}
