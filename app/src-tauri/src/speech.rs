//! Speaks a reply line by line, so drawings can appear as each line starts.

use crate::ai;
use crate::settings::Settings;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub enum SpeechEvent {
    LineStart { gen: u64, index: usize, secs: f32 },
    Finished { gen: u64 },
    Error(String),
}

#[derive(Clone, Default)]
pub struct Speaker {
    gen: Arc<AtomicU64>,
    child: Arc<Mutex<Option<Child>>>,
}

pub fn estimate_secs(text: &str, speed: f32) -> f32 {
    let words = text.split_whitespace().count().max(1) as f32;
    words * 0.36 / speed.max(0.5) + 0.25
}

impl Speaker {
    pub fn stop(&self) {
        self.gen.fetch_add(1, Ordering::SeqCst);
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
        }
    }

    pub fn speak(&self, s: Settings, lines: Vec<String>, tx: Sender<SpeechEvent>) -> u64 {
        self.stop();
        let gen = self.gen.load(Ordering::SeqCst);
        let me = self.clone();
        std::thread::spawn(move || {
            let use_openai = s.use_openai_voice();
            // make every line's audio at once, play them in order
            let files: Vec<_> = lines
                .iter()
                .enumerate()
                .map(|(i, line)| {
                    let s = s.clone();
                    let line = line.clone();
                    std::thread::spawn(move || {
                        if !use_openai || line.trim().is_empty() {
                            return None;
                        }
                        let path = std::env::temp_dir().join(format!("iris-line-{gen}-{i}.mp3"));
                        match ai::speak_to_file(&s, &line, &path) {
                            Ok(()) => Some(Ok(path)),
                            Err(e) => Some(Err(e)),
                        }
                    })
                })
                .collect();
            let mut reported = false;
            for (i, (line, handle)) in lines.iter().zip(files).enumerate() {
                if me.gen.load(Ordering::SeqCst) != gen {
                    return;
                }
                let made = handle.join().ok().flatten();
                if me.gen.load(Ordering::SeqCst) != gen {
                    return;
                }
                let secs = estimate_secs(line, s.speech_speed);
                let _ = tx.send(SpeechEvent::LineStart { gen, index: i, secs });
                if line.trim().is_empty() {
                    std::thread::sleep(std::time::Duration::from_millis(700));
                    continue;
                }
                let cmd = match made {
                    Some(Ok(path)) => {
                        let mut c = Command::new("afplay");
                        c.arg("-r").arg(format!("{:.2}", s.speech_speed)).arg("-q").arg("1").arg(path);
                        c
                    }
                    other => {
                        if let Some(Err(e)) = other {
                            if !reported {
                                reported = true;
                                let _ = tx.send(SpeechEvent::Error(e));
                            }
                        }
                        let mut c = Command::new("say");
                        if !s.system_voice.trim().is_empty() {
                            c.arg("-v").arg(s.system_voice.trim());
                        }
                        c.arg("-r").arg(format!("{}", (180.0 * s.speech_speed) as i32)).arg(line);
                        c
                    }
                };
                let mut cmd = cmd;
                match cmd.spawn() {
                    Ok(child) => {
                        *me.child.lock().unwrap() = Some(child);
                        loop {
                            std::thread::sleep(std::time::Duration::from_millis(30));
                            let mut guard = me.child.lock().unwrap();
                            match guard.as_mut() {
                                Some(c) => {
                                    if let Ok(Some(_)) = c.try_wait() {
                                        guard.take();
                                        break;
                                    }
                                }
                                None => break,
                            }
                        }
                    }
                    Err(_) => std::thread::sleep(std::time::Duration::from_secs_f32(secs)),
                }
            }
            if me.gen.load(Ordering::SeqCst) == gen {
                let _ = tx.send(SpeechEvent::Finished { gen });
            }
        });
        gen
    }
}
