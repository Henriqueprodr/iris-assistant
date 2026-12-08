//! Reads the visual tags in a reply ([POINT:…], shapes and the like) that tell the cursor where to go and what to draw.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeKind {
    Line,
    Arrow,
    Circle,
    Curve,
    Polygon,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Visual {
    Point { screen: Option<usize>, x: f32, y: f32, label: String },
    Target { screen: Option<usize>, x: f32, y: f32, r: f32, label: String },
    Hover { screen: Option<usize>, x: f32, y: f32, r: f32, label: String },
    Highlight { screen: Option<usize>, x: f32, y: f32, w: f32, h: f32, label: String },
    Shape { screen: Option<usize>, kind: ShapeKind, pts: Vec<(f32, f32)>, label: String },
    Type { screen: Option<usize>, x: f32, y: f32, label: String, text: String },
}

impl Visual {
    pub fn screen(&self) -> Option<usize> {
        match self {
            Visual::Point { screen, .. }
            | Visual::Target { screen, .. }
            | Visual::Hover { screen, .. }
            | Visual::Highlight { screen, .. }
            | Visual::Shape { screen, .. }
            | Visual::Type { screen, .. } => *screen,
        }
    }
    pub fn label(&self) -> &str {
        match self {
            Visual::Point { label, .. }
            | Visual::Target { label, .. }
            | Visual::Hover { label, .. }
            | Visual::Highlight { label, .. }
            | Visual::Shape { label, .. }
            | Visual::Type { label, .. } => label,
        }
    }
    /// The spot the companion cursor flies to for this visual (image pixels).
    pub fn anchor(&self) -> (f32, f32) {
        match self {
            Visual::Point { x, y, .. } | Visual::Type { x, y, .. } => (*x, *y),
            Visual::Target { x, y, r, .. } | Visual::Hover { x, y, r, .. } => (*x + *r * 0.7, *y + *r * 0.7),
            Visual::Highlight { x, y, w, h, .. } => (*x + *w, *y + *h),
            Visual::Shape { kind, pts, .. } => match kind {
                ShapeKind::Circle if pts.len() >= 2 => pts[1],
                _ => *pts.last().unwrap_or(&(0.0, 0.0)),
            },
        }
    }
    pub fn describe(&self) -> String {
        let what = match self {
            Visual::Point { .. } => "pointed at",
            Visual::Target { .. } => "click here",
            Visual::Hover { .. } => "hover here",
            Visual::Highlight { .. } => "highlighted",
            Visual::Shape { kind: ShapeKind::Circle, .. } => "circled",
            Visual::Shape { kind: ShapeKind::Arrow, .. } => "arrow to",
            Visual::Shape { .. } => "drew",
            Visual::Type { .. } => "text for",
        };
        if self.label().is_empty() { what.to_string() } else { format!("{what}: {}", self.label()) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Beat {
    pub text: String,
    pub visual: Option<Visual>,
}

#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub beats: Vec<Beat>,
    pub point: Option<Visual>,
    pub jobs: Vec<(String, String)>,
    pub next: Vec<String>,
}

impl Reply {
    pub fn spoken_text(&self) -> String {
        self.beats.iter().map(|b| b.text.as_str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
    }
    pub fn visuals(&self) -> impl Iterator<Item = &Visual> {
        self.beats.iter().filter_map(|b| b.visual.as_ref()).chain(self.point.iter())
    }
}

fn nums(s: &str) -> Vec<f32> {
    s.split(|c| c == ',' || c == ';')
        .filter_map(|p| p.trim().parse::<f32>().ok())
        .collect()
}

/// Splits "a:b:c" body into (numbers part, label, screen).
fn split_label_screen(rest: &str) -> (String, Option<usize>) {
    let mut label = rest.trim().to_string();
    let mut screen = None;
    if let Some(pos) = label.rfind(':') {
        let tail = label[pos + 1..].trim().to_lowercase();
        if let Some(n) = tail.strip_prefix("screen") {
            if let Ok(n) = n.trim().parse::<usize>() {
                screen = Some(n.max(1) - 1);
                label.truncate(pos);
            }
        }
    } else if let Some(n) = label.to_lowercase().strip_prefix("screen") {
        if let Ok(n) = n.trim().parse::<usize>() {
            screen = Some(n.max(1) - 1);
            label.clear();
        }
    }
    (label.trim().to_string(), screen)
}

/// Parses the inside of one tag, e.g. `POINT:120,40:save button`.
pub fn parse_tag(inner: &str) -> Option<Visual> {
    let (name, body) = inner.split_once(':')?;
    let name = name.trim().to_uppercase();
    match name.as_str() {
        "POINT" => {
            if body.trim().eq_ignore_ascii_case("none") {
                return None;
            }
            let (coords, rest) = body.split_once(':').unwrap_or((body, ""));
            let n = nums(coords);
            let (label, screen) = split_label_screen(rest);
            (n.len() >= 2).then(|| Visual::Point { screen, x: n[0], y: n[1], label })
        }
        "TARGET" | "HOVER" => {
            let (coords, rest) = body.split_once(':').unwrap_or((body, ""));
            let n = nums(coords);
            let (label, screen) = split_label_screen(rest);
            if n.len() < 2 {
                return None;
            }
            let r = n.get(2).copied().unwrap_or(28.0).max(10.0);
            Some(if name == "TARGET" {
                Visual::Target { screen, x: n[0], y: n[1], r, label }
            } else {
                Visual::Hover { screen, x: n[0], y: n[1], r, label }
            })
        }
        "HIGHLIGHT" => {
            let (coords, rest) = body.split_once(':').unwrap_or((body, ""));
            let n = nums(coords);
            let (label, screen) = split_label_screen(rest);
            (n.len() >= 4).then(|| Visual::Highlight { screen, x: n[0], y: n[1], w: n[2], h: n[3], label })
        }
        "SHAPE" => {
            let (kind, rest) = body.split_once(':')?;
            let kind = match kind.trim().to_lowercase().as_str() {
                "line" => ShapeKind::Line,
                "arrow" => ShapeKind::Arrow,
                "circle" => ShapeKind::Circle,
                "curve" => ShapeKind::Curve,
                "polygon" => ShapeKind::Polygon,
                _ => return None,
            };
            let (coords, rest) = rest.split_once(':').unwrap_or((rest, ""));
            let pts: Vec<(f32, f32)> = coords
                .split(';')
                .filter_map(|p| {
                    let n = nums(p);
                    (n.len() >= 2).then(|| (n[0], n[1]))
                })
                .collect();
            let (label, screen) = split_label_screen(rest);
            (pts.len() >= 2).then(|| Visual::Shape { screen, kind, pts, label })
        }
        _ => None,
    }
}

/// Splits a model reply into spoken beats with their visuals.
pub fn parse_reply(raw: &str) -> Reply {
    let mut reply = Reply::default();
    let text = raw.replace("```", "");
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let mut line = lines[i].trim().to_string();
        i += 1;
        if line.is_empty() {
            continue;
        }
        // look requests aren't spoken
        let upper = line.to_uppercase();
        if upper.starts_with("[READ:") || upper.starts_with("[SCROLL:") {
            continue;
        }
        // jobs and next steps
        if let Some(rest) = line.strip_prefix("[JOB:") {
            if let Some(end) = rest.rfind(']') {
                let body = &rest[..end];
                let (title, brief) = body.split_once('|').unwrap_or((body, body));
                reply.jobs.push((title.trim().to_string(), brief.trim().to_string()));
                line = rest[end + 1..].trim().to_string();
                if line.is_empty() {
                    continue;
                }
            }
        }
        if let Some(rest) = line.strip_prefix("NEXT:") {
            reply.next.extend(rest.split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
            continue;
        }
        // TYPE block: [TYPE:x,y:label] <<<\ntext\n>>>
        if line.starts_with("[TYPE:") {
            if let Some(end) = line.find(']') {
                let inner = &line[6..end];
                let (coords, rest) = inner.split_once(':').unwrap_or((inner, ""));
                let n = nums(coords);
                let (label, screen) = split_label_screen(rest);
                let mut after = line[end + 1..].trim().to_string();
                let mut body = String::new();
                let mut opener = after.find("<<<").map(|p| {
                    let inline = after[p + 3..].to_string();
                    after.truncate(p);
                    inline
                });
                if opener.is_none() && i < lines.len() && lines[i].trim().starts_with("<<<") {
                    opener = Some(lines[i].trim()[3..].to_string());
                    i += 1;
                }
                if let Some(inline) = opener {
                    if let Some(q) = inline.find(">>>") {
                        body = inline[..q].trim().to_string();
                    } else {
                        if !inline.trim().is_empty() {
                            body.push_str(inline.trim());
                        }
                        while i < lines.len() {
                            let l = lines[i];
                            i += 1;
                            if l.trim() == ">>>" {
                                break;
                            }
                            if !body.is_empty() {
                                body.push('\n');
                            }
                            body.push_str(l);
                        }
                    }
                }
                if n.len() >= 2 {
                    reply.beats.push(Beat {
                        text: clean_spoken(&after),
                        visual: Some(Visual::Type { screen, x: n[0], y: n[1], label, text: body }),
                    });
                }
                continue;
            }
        }
        // a trailing POINT anywhere in the line
        if let Some(p) = line.find("[POINT:") {
            if let Some(q) = line[p..].find(']') {
                let inner = line[p + 1..p + q].to_string();
                reply.point = parse_tag(&inner);
                line = format!("{}{}", &line[..p], &line[p + q + 1..]).trim().to_string();
                if line.is_empty() {
                    continue;
                }
            }
        }
        // a leading tag
        let mut visual = None;
        if line.starts_with('[') {
            if let Some(q) = line.find(']') {
                if let Some(v) = parse_tag(&line[1..q]) {
                    visual = Some(v);
                    line = line[q + 1..].trim().to_string();
                }
            }
        }
        let spoken = clean_spoken(&line);
        if spoken.is_empty() && visual.is_none() {
            continue;
        }
        reply.beats.push(Beat { text: spoken, visual });
    }
    reply
}

/// A request to see more before answering.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    /// [READ:app name] every window of that app, in full.
    Read(String),
    /// [SCROLL:x,y:pages:screenN] scroll the view under that point and look at each page.
    Scroll { screen: Option<usize>, x: f32, y: f32, pages: u32 },
}

impl Look {
    pub fn describe(&self) -> String {
        match self {
            Look::Read(app) => format!("read {app}"),
            Look::Scroll { pages, .. } => format!("scrolled {pages} page{}", if *pages == 1 { "" } else { "s" }),
        }
    }
}

/// The look requests in a reply. A reply that asks to look is not an answer yet.
pub fn parse_looks(raw: &str) -> Vec<Look> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim().trim_matches('`');
        let Some(inner) = t.strip_prefix('[').and_then(|r| r.split_once(']')).map(|(i, _)| i) else { continue };
        let Some((name, body)) = inner.split_once(':') else { continue };
        match name.trim().to_uppercase().as_str() {
            "READ" => {
                let app = body.trim();
                if !app.is_empty() {
                    out.push(Look::Read(app.to_string()));
                }
            }
            "SCROLL" => {
                let (coords, rest) = body.split_once(':').unwrap_or((body, ""));
                let n = nums(coords);
                let (pages, screen) = split_label_screen(rest);
                if n.len() >= 2 {
                    let pages = pages.trim().parse::<u32>().unwrap_or(3).clamp(1, 6);
                    out.push(Look::Scroll { screen, x: n[0], y: n[1], pages });
                }
            }
            _ => {}
        }
    }
    out
}

fn clean_spoken(s: &str) -> String {
    let s = s.replace("**", "").replace('*', "").replace('`', "");
    let s = s.trim_start_matches(|c: char| c == '-' || c == '#' || c == '•' || c.is_whitespace());
    s.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_tags() {
        let r = parse_reply(
            "[HIGHLIGHT:10,20,300,40:toolbar] This is the toolbar.\n[SHAPE:circle:100,100;130,100:save] Here's save.\n[JOB:Find flights|Find cheap flights to Lisbon]\nThat's it. [POINT:100,100:save button:screen2]\nNEXT: Book it | Compare hotels",
        );
        assert_eq!(r.beats.len(), 3);
        assert!(matches!(r.beats[0].visual, Some(Visual::Highlight { .. })));
        assert!(matches!(r.point, Some(Visual::Point { screen: Some(1), .. })));
        assert_eq!(r.jobs.len(), 1);
        assert_eq!(r.next.len(), 2);
        let t = parse_reply("[TYPE:50,60:email] Paste this in.\n<<<\nHello there\n>>>");
        assert!(matches!(&t.beats[0].visual, Some(Visual::Type { text, .. }) if text == "Hello there"));
    }

    #[test]
    fn parses_looks() {
        let l = parse_looks("[READ:Notes]\n[SCROLL:640,400:4:screen2]\n[SCROLL:10,20]\n[POINT:none]");
        assert_eq!(l.len(), 3);
        assert_eq!(l[0], Look::Read("Notes".into()));
        assert_eq!(l[1], Look::Scroll { screen: Some(1), x: 640.0, y: 400.0, pages: 4 });
        assert_eq!(l[2], Look::Scroll { screen: None, x: 10.0, y: 20.0, pages: 3 });
        assert!(parse_looks("Here's your list.\n[POINT:10,10:it]").is_empty());
        assert!(parse_reply("[READ:Notes]\n[SCROLL:1,2]").beats.is_empty());
    }
}
