//! Background jobs: a piece of work the AI does on its own, kept as a note the
//! person reads, optionally repeating on a schedule (while this Mac is awake).

use crate::ai;
use crate::settings::Settings;
use chrono::{DateTime, Datelike, Duration, Local, NaiveTime, TimeZone, Weekday};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Schedule {
    Once,
    EveryHours(u32),
    DailyAt(u32, u32),
    WeekdaysAt(u32, u32),
    WeekendsAt(u32, u32),
}

impl Schedule {
    pub fn label(&self) -> String {
        match self {
            Schedule::Once => "Once".into(),
            Schedule::EveryHours(1) => "Every hour, while this Mac is awake".into(),
            Schedule::EveryHours(h) => format!("Every {h} hours, while this Mac is awake"),
            Schedule::DailyAt(h, m) => format!("Every day at {h:02}:{m:02}"),
            Schedule::WeekdaysAt(h, m) => format!("Every weekday at {h:02}:{m:02}"),
            Schedule::WeekendsAt(h, m) => format!("Every weekend at {h:02}:{m:02}"),
        }
    }

    pub fn next_after(&self, from: DateTime<Local>) -> Option<DateTime<Local>> {
        let at = |h: u32, m: u32, ok: &dyn Fn(Weekday) -> bool| -> Option<DateTime<Local>> {
            let t = NaiveTime::from_hms_opt(h.min(23), m.min(59), 0)?;
            for d in 0..8 {
                let day = from.date_naive() + Duration::days(d);
                if !ok(day.weekday()) {
                    continue;
                }
                if let Some(when) = Local.from_local_datetime(&day.and_time(t)).single() {
                    if when > from {
                        return Some(when);
                    }
                }
            }
            None
        };
        match *self {
            Schedule::Once => None,
            Schedule::EveryHours(h) => Some(from + Duration::hours(h.max(1) as i64)),
            Schedule::DailyAt(h, m) => at(h, m, &|_| true),
            Schedule::WeekdaysAt(h, m) => at(h, m, &|w| !matches!(w, Weekday::Sat | Weekday::Sun)),
            Schedule::WeekendsAt(h, m) => at(h, m, &|w| matches!(w, Weekday::Sat | Weekday::Sun)),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum JobStatus {
    Waiting,
    Running,
    Done,
    Failed,
    Paused,
}

impl JobStatus {
    pub fn label(&self) -> &'static str {
        match self {
            JobStatus::Waiting => "waiting",
            JobStatus::Running => "working on it",
            JobStatus::Done => "done",
            JobStatus::Failed => "didn't finish",
            JobStatus::Paused => "paused",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Number {
    pub value: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Job {
    pub id: String,
    pub title: String,
    pub brief: String,
    pub created: DateTime<Local>,
    pub status: JobStatus,
    pub schedule: Schedule,
    pub next_run: Option<DateTime<Local>>,
    pub last_run: Option<DateTime<Local>>,
    pub runs: u32,
    pub answer: String,
    pub numbers: Vec<Number>,
    pub note: String,
    pub next_steps: Vec<String>,
    pub error: Option<String>,
    pub unread: bool,
    /// The project of the chat that started it: its context and APIs come along.
    #[serde(default)]
    pub project: Option<String>,
}

impl Job {
    pub fn new(title: &str, brief: &str, schedule: Schedule) -> Self {
        let now = Local::now();
        Self {
            id: format!("{}-{}", now.format("%Y%m%d-%H%M%S"), slug(title)),
            title: title.trim().chars().take(60).collect(),
            brief: brief.trim().to_string(),
            created: now,
            status: JobStatus::Waiting,
            schedule,
            next_run: Some(now),
            last_run: None,
            runs: 0,
            answer: String::new(),
            numbers: Vec::new(),
            note: String::new(),
            next_steps: Vec::new(),
            error: None,
            unread: false,
            project: None,
        }
    }

    pub fn folder(&self, root: &str) -> PathBuf {
        PathBuf::from(root).join(&self.id)
    }

    pub fn save(&self, root: &str) {
        let dir = self.folder(root);
        let _ = std::fs::create_dir_all(dir.join("output"));
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("job.json"), t);
        }
        if !self.note.is_empty() {
            let _ = std::fs::write(dir.join("note.md"), &self.note);
        }
    }

    pub fn due(&self, now: DateTime<Local>) -> bool {
        matches!(self.status, JobStatus::Waiting | JobStatus::Done | JobStatus::Failed)
            && self.next_run.map(|t| t <= now).unwrap_or(false)
    }
}

fn slug(s: &str) -> String {
    let s: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    s.split('-').filter(|p| !p.is_empty()).take(6).collect::<Vec<_>>().join("-")
}

pub fn load_all(root: &str) -> Vec<Job> {
    let mut jobs: Vec<Job> = std::fs::read_dir(root)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| std::fs::read_to_string(e.path().join("job.json")).ok())
                .filter_map(|t| serde_json::from_str::<Job>(&t).ok())
                .collect()
        })
        .unwrap_or_default();
    for j in jobs.iter_mut() {
        if j.status == JobStatus::Running {
            // the app stopped while it ran; try again
            j.status = JobStatus::Waiting;
            j.next_run = Some(Local::now());
        }
    }
    jobs.sort_by(|a, b| b.created.cmp(&a.created));
    jobs
}

/// The instructions for a background job and the shape of the note it writes back.
fn job_system(s: &Settings) -> String {
    format!(
"You are a helper that Iris started on this person's Mac to do one piece of work in the background. They usually asked by voice and Iris wrote you the brief. \
Work out what they actually want, then do it, taking the most direct route: search the web for outside facts and read the pages themselves. \
Never invent facts, prices, addresses or citations: look them up, or say plainly you couldn't. If the result depends on something only they know, do the part that doesn't, then ask one bundled set of specific questions at the end.

Your whole reply is the job's NOTE, shown to them as one sheet of paper. Write it in {lang}, in this exact shape:
ANSWER: one line under 60 characters that says the answer AND the catch or what needs them (e.g. \"Buy listing A: $1,665 with tax, over budget\").
NUMBERS: 1 to 3 of the result's own figures as value=label pairs separated by |, each value at most 9 characters and each label 1 to 3 words (e.g. \"$779=B&H price | 4.6=rating\"). Never count your own work (pages, sources). Leave the line empty if no figure matters.
NEXT: 2 or 3 specific next things they'd most likely want, separated by | (never generic like \"tell me more\").
---
Then the note itself in markdown, most important first: what they should know or do, the details that back it up as short lines or a small table, sources as links, and anything only they can supply as - [ ] boxes. Plain and warm, like a capable friend; no filler.",
        lang = crate::settings::language_english(&s.language)
    )
}

pub struct JobResult {
    pub answer: String,
    pub numbers: Vec<Number>,
    pub next: Vec<String>,
    pub note: String,
}

pub fn run(s: &Settings, job: &Job) -> Result<JobResult, String> {
    let mut prompt = format!("Job: {}\n\nBrief:\n{}\n\nToday is {}.", job.title, job.brief, Local::now().format("%A %e %B %Y, %H:%M"));
    if job.runs > 0 && !job.note.is_empty() {
        prompt.push_str(&format!(
            "\n\nThis is a repeat run (run {}). The last run's note is below. Report what is NEW or changed since then, and say so in one line if nothing changed.\n\n{}",
            job.runs + 1,
            job.note
        ));
    }
    let mut system = job_system(s);
    let project = job.project.as_deref().and_then(crate::projects::load);
    let ctx = crate::control::RunCtx {
        run: format!("job-{}", job.id),
        project: project.as_ref().map(|p| p.id.clone()),
        apis: project.as_ref().is_some_and(|p| !p.apis.is_empty()),
        ..Default::default()
    };
    if let Some(p) = &project {
        system.push_str(&crate::projects::prompt_section(p, s.brain == crate::settings::Brain::Claude));
    }
    let text = ai::research(s, &system, &prompt, Some(job.folder(&s.jobs_folder).join("output")), &ctx);
    crate::library::take_used(&ctx.run);
    let text = text?;
    Ok(parse_result(&text))
}

pub fn parse_result(text: &str) -> JobResult {
    let mut answer = String::new();
    let mut numbers = Vec::new();
    let mut next = Vec::new();
    let mut note_lines = Vec::new();
    let mut in_note = false;
    for line in text.lines() {
        let t = line.trim();
        if in_note {
            note_lines.push(line);
            continue;
        }
        if let Some(r) = t.strip_prefix("ANSWER:") {
            answer = r.trim().to_string();
        } else if let Some(r) = t.strip_prefix("NUMBERS:") {
            for part in r.split('|') {
                if let Some((v, l)) = part.split_once('=') {
                    let (v, l) = (v.trim(), l.trim());
                    if !v.is_empty() {
                        numbers.push(Number { value: v.chars().take(9).collect(), label: l.to_string() });
                    }
                }
            }
            numbers.truncate(3);
        } else if let Some(r) = t.strip_prefix("NEXT:") {
            next = r.split('|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).take(3).collect();
        } else if t == "---" {
            in_note = true;
        } else if !t.is_empty() && answer.is_empty() && numbers.is_empty() {
            // no header at all: the whole text is the note
            in_note = true;
            note_lines.push(line);
        }
    }
    let note = note_lines.join("\n").trim().to_string();
    if answer.is_empty() {
        answer = note.lines().find(|l| !l.trim().is_empty()).unwrap_or("Done").trim_start_matches('#').trim().chars().take(60).collect();
    }
    JobResult { answer, numbers, next, note }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_note() {
        let r = parse_result("ANSWER: Go with B, it's cheaper\nNUMBERS: $12=price | 4.5=rating\nNEXT: Book it | Compare more\n---\n# Pick\nDetails");
        assert_eq!(r.answer, "Go with B, it's cheaper");
        assert_eq!(r.numbers.len(), 2);
        assert_eq!(r.next.len(), 2);
        assert!(r.note.starts_with("# Pick"));
    }
    #[test]
    fn schedule_next() {
        let from = Local.with_ymd_and_hms(2026, 11, 28, 10, 0, 0).unwrap(); // a Saturday
        let n = Schedule::WeekdaysAt(9, 0).next_after(from).unwrap();
        assert_eq!(n.weekday(), Weekday::Mon);
        let d = Schedule::DailyAt(11, 30).next_after(from).unwrap();
        assert_eq!(d.date_naive(), from.date_naive());
    }
}
