//! Hearing: Apple's on-device speech recognition through a small bundled Swift
//! helper (bin/stt-helper), or OpenAI's transcription when a key is set.

use crate::ai;
use crate::paths;
use crate::settings::Settings;
use std::process::Command;

/// A speech-recognition locale for a language code ("auto" = the Mac's own).
fn locale(code: &str) -> &'static str {
    match code {
        "en" => "en-US",
        "es" => "es-ES",
        "ar" => "ar-SA",
        "pt-BR" => "pt-BR",
        "hi" => "hi-IN",
        "fr" => "fr-FR",
        "de" => "de-DE",
        "ru" => "ru-RU",
        "ur" => "ur-PK",
        "it" => "it-IT",
        "zh-Hans" => "zh-CN",
        "nl" => "nl-NL",
        "tr" => "tr-TR",
        "id" => "id-ID",
        "ko" => "ko-KR",
        "ja" => "ja-JP",
        "pl" => "pl-PL",
        "he" => "he-IL",
        _ => "",
    }
}

pub fn ready(s: &Settings) -> bool {
    s.use_openai_ears() || paths::resource("bin/stt-helper").exists()
}

/// `language` is a settings language code or "auto".
pub fn transcribe(s: &Settings, wav: &[u8], language: &str) -> Result<String, String> {
    if s.use_openai_ears() {
        return ai::transcribe(s, wav, language);
    }
    let helper = paths::resource("bin/stt-helper");
    if !helper.exists() {
        return Err("The on-device speech helper is missing. Rebuild with bundle.sh, or add an OpenAI key in Settings.".into());
    }
    let path = std::env::temp_dir().join(format!("iris-heard-{}.wav", std::process::id()));
    std::fs::write(&path, wav).map_err(|e| e.to_string())?;
    let lang = if language == "auto" || language.is_empty() { s.language.as_str() } else { language };
    let mut cmd = Command::new(&helper);
    cmd.arg(&path).arg(locale(lang));
    if !s.custom_words.trim().is_empty() {
        cmd.arg(s.custom_words.trim());
    }
    let out = cmd.output().map_err(|e| format!("Couldn't run speech recognition: {e}"))?;
    let _ = std::fs::remove_file(&path);
    match out.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Some(2) => Err("Allow Speech Recognition for Iris in System Settings → Privacy & Security.".into()),
        Some(3) => Err("Speech recognition isn't available for that language on this Mac.".into()),
        Some(4) => Err("Turn on Dictation in System Settings → Keyboard (this Mac's older speech recognition needs it), or add an OpenAI key in Settings.".into()),
        _ => {
            let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if e.contains("No speech detected") { Ok(String::new()) } else { Err(format!("I couldn't make out the words. {e}")) }
        }
    }
}
