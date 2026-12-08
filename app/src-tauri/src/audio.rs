//! Microphone recording (push to talk, dictation, mic test). Sound effects are in sounds.rs.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

pub struct Recorder {
    stream: Option<cpal::Stream>,
    samples: Arc<Mutex<Vec<f32>>>,
    rate: u32,
    level: Arc<AtomicU32>,
}

impl Default for Recorder {
    fn default() -> Self {
        Self { stream: None, samples: Arc::new(Mutex::new(Vec::new())), rate: 16000, level: Arc::new(AtomicU32::new(0)) }
    }
}

impl Recorder {
    pub fn is_recording(&self) -> bool {
        self.stream.is_some()
    }

    /// Loudness of the last few milliseconds, 0..1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn start(&mut self) -> Result<(), String> {
        if self.stream.is_some() {
            return Ok(());
        }
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or("No microphone available to capture from.")?;
        let config = device.default_input_config().map_err(|e| format!("Couldn't start the microphone: {e}"))?;
        let channels = config.channels() as usize;
        self.rate = config.sample_rate().0;
        self.samples.lock().unwrap().clear();
        let samples = self.samples.clone();
        let level = self.level.clone();
        let err_fn = |e| eprintln!("microphone error: {e}");
        fn push(data: &[f32], channels: usize, samples: &Arc<Mutex<Vec<f32>>>, level: &Arc<AtomicU32>) {
            let mut s = samples.lock().unwrap();
            let mut peak = 0.0f32;
            for frame in data.chunks(channels.max(1)) {
                let v = frame.iter().sum::<f32>() / frame.len() as f32;
                peak = peak.max(v.abs());
                s.push(v);
            }
            let old = f32::from_bits(level.load(Ordering::Relaxed));
            let new = (peak * 2.5).min(1.0).max(old * 0.85);
            level.store(new.to_bits(), Ordering::Relaxed);
        }
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(
                &config.into(),
                move |d: &[f32], _| push(d, channels, &samples, &level),
                err_fn,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                &config.into(),
                move |d: &[i16], _| {
                    let v: Vec<f32> = d.iter().map(|x| *x as f32 / 32768.0).collect();
                    push(&v, channels, &samples, &level)
                },
                err_fn,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_input_stream(
                &config.into(),
                move |d: &[u16], _| {
                    let v: Vec<f32> = d.iter().map(|x| (*x as f32 - 32768.0) / 32768.0).collect();
                    push(&v, channels, &samples, &level)
                },
                err_fn,
                None,
            ),
            other => return Err(format!("Unsupported microphone format {other:?}")),
        }
        .map_err(|e| format!("Couldn't open the microphone: {e}"))?;
        stream.play().map_err(|e| format!("Couldn't start the microphone: {e}"))?;
        self.stream = Some(stream);
        Ok(())
    }

    /// Stops and returns the recording as a 16-bit mono WAV file, plus its length in seconds.
    pub fn stop(&mut self) -> Option<(Vec<u8>, f32)> {
        let stream = self.stream.take()?;
        drop(stream);
        self.level.store(0f32.to_bits(), Ordering::Relaxed);
        let s = std::mem::take(&mut *self.samples.lock().unwrap());
        if s.is_empty() {
            return None;
        }
        let secs = s.len() as f32 / self.rate as f32;
        Some((wav_bytes(&s, self.rate), secs))
    }

    pub fn cancel(&mut self) {
        self.stream = None;
        self.samples.lock().unwrap().clear();
        self.level.store(0f32.to_bits(), Ordering::Relaxed);
    }
}

pub fn wav_bytes(samples: &[f32], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for v in samples {
        out.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}
