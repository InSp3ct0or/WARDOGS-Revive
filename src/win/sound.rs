use crate::config::SoundProfile;
use std::f32::consts::TAU;
use std::sync::Mutex;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{
    PlaySoundW, SND_ASYNC, SND_FLAGS, SND_MEMORY, SND_NODEFAULT,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::UI::WindowsAndMessaging::MB_ICONEXCLAMATION;

const SAMPLE_RATE: u32 = 44_100;

/// Keeps the currently playing WAV buffer pinned in heap memory until the next playback
/// stops the previous sound synchronously via `PlaySoundW(None, None, SND_FLAGS(0))`.
static ACTIVE_WAV: Mutex<Option<Box<[u8]>>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundEvent {
    Revive,
    SoftNotify,
    Bleedout,
}

struct ToneNote {
    freq_hz: f32,
    start_sec: f32,
    dur_sec: f32,
    amp: f32,
    h2: f32,
    h3: f32,
    decay: f32,
}

fn render_notes_to_wav(notes: &[ToneNote], total_sec: f32, volume_pct: u8) -> Vec<u8> {
    let gain = (volume_pct.clamp(10, 100) as f32) / 100.0;
    let num_samples = (SAMPLE_RATE as f32 * total_sec).ceil() as usize;
    let mut mix = vec![0.0_f32; num_samples];

    let attack_samples = (SAMPLE_RATE as f32 * 0.005) as usize;

    for note in notes {
        let start = (note.start_sec * SAMPLE_RATE as f32) as usize;
        let len = (note.dur_sec * SAMPLE_RATE as f32) as usize;
        let end = (start + len).min(num_samples);
        let norm = 1.0 + note.h2 + note.h3;

        for (i, sample_slot) in mix[start..end].iter_mut().enumerate() {
            let t = i as f32 / SAMPLE_RATE as f32;
            let remaining = end - start - i;

            let attack = if i < attack_samples && attack_samples > 0 {
                i as f32 / attack_samples as f32
            } else {
                1.0
            };

            let tail_samples = (SAMPLE_RATE as f32 * 0.016).min(len as f32 * 0.25);
            let tail = if (remaining as f32) < tail_samples && tail_samples > 0.0 {
                remaining as f32 / tail_samples
            } else {
                1.0
            };

            let env = attack * (-t * note.decay).exp() * tail;
            let phase = TAU * note.freq_hz * t;
            let sig = (phase.sin() + note.h2 * (phase * 2.0).sin() + note.h3 * (phase * 3.0).sin())
                / norm;

            *sample_slot += sig * env * note.amp * gain;
        }
    }

    let pcm_bytes = num_samples * 2;
    let mut wav = Vec::with_capacity(44 + pcm_bytes);

    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32 + pcm_bytes as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");

    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());

    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm_bytes as u32).to_le_bytes());

    for s in mix {
        let clamped = s.clamp(-0.96, 0.96);
        let sample = (clamped * i16::MAX as f32) as i16;
        wav.extend_from_slice(&sample.to_le_bytes());
    }

    wav
}

pub fn synthesize_wav(profile: SoundProfile, event: SoundEvent, volume_pct: u8) -> Vec<u8> {
    match (profile, event) {
        // --- 1. ТАКТИЧЕСКИЙ МЕДИК ---
        (SoundProfile::TacticalMedic, SoundEvent::Revive) => {
            let notes = [
                ToneNote { freq_hz: 659.25, start_sec: 0.0, dur_sec: 0.22, amp: 0.56, h2: 0.20, h3: 0.08, decay: 10.5 },
                ToneNote { freq_hz: 880.00, start_sec: 0.095, dur_sec: 0.24, amp: 0.62, h2: 0.18, h3: 0.09, decay: 9.0 },
                ToneNote { freq_hz: 1108.73, start_sec: 0.195, dur_sec: 0.34, amp: 0.68, h2: 0.14, h3: 0.06, decay: 7.2 },
                ToneNote { freq_hz: 1318.51, start_sec: 0.205, dur_sec: 0.32, amp: 0.18, h2: 0.05, h3: 0.0, decay: 8.5 },
            ];
            render_notes_to_wav(&notes, 0.56, volume_pct)
        }
        (SoundProfile::TacticalMedic, SoundEvent::SoftNotify) => {
            let notes = [
                ToneNote { freq_hz: 783.99, start_sec: 0.0, dur_sec: 0.21, amp: 0.42, h2: 0.12, h3: 0.02, decay: 11.5 },
                ToneNote { freq_hz: 987.77, start_sec: 0.11, dur_sec: 0.26, amp: 0.44, h2: 0.10, h3: 0.02, decay: 9.5 },
            ];
            render_notes_to_wav(&notes, 0.39, volume_pct)
        }
        (SoundProfile::TacticalMedic, SoundEvent::Bleedout) => {
            let notes = [
                ToneNote { freq_hz: 329.63, start_sec: 0.0, dur_sec: 0.23, amp: 0.40, h2: 0.16, h3: 0.02, decay: 9.0 },
                ToneNote { freq_hz: 261.63, start_sec: 0.14, dur_sec: 0.28, amp: 0.42, h2: 0.12, h3: 0.01, decay: 7.5 },
            ];
            render_notes_to_wav(&notes, 0.44, volume_pct)
        }

        // --- 2. КОРОТКАЯ РАЦИЯ ---
        (SoundProfile::RadioComms, SoundEvent::Revive) => {
            let notes = [
                ToneNote { freq_hz: 1046.50, start_sec: 0.0, dur_sec: 0.085, amp: 0.54, h2: 0.26, h3: 0.14, decay: 18.0 },
                ToneNote { freq_hz: 1318.51, start_sec: 0.085, dur_sec: 0.095, amp: 0.58, h2: 0.24, h3: 0.12, decay: 16.0 },
                ToneNote { freq_hz: 1567.98, start_sec: 0.18, dur_sec: 0.18, amp: 0.60, h2: 0.18, h3: 0.08, decay: 12.0 },
            ];
            render_notes_to_wav(&notes, 0.38, volume_pct)
        }
        (SoundProfile::RadioComms, SoundEvent::SoftNotify) => {
            let notes = [
                ToneNote { freq_hz: 1174.66, start_sec: 0.0, dur_sec: 0.09, amp: 0.40, h2: 0.20, h3: 0.08, decay: 18.0 },
                ToneNote { freq_hz: 1396.91, start_sec: 0.095, dur_sec: 0.13, amp: 0.42, h2: 0.16, h3: 0.05, decay: 14.0 },
            ];
            render_notes_to_wav(&notes, 0.24, volume_pct)
        }
        (SoundProfile::RadioComms, SoundEvent::Bleedout) => {
            let notes = [
                ToneNote { freq_hz: 523.25, start_sec: 0.0, dur_sec: 0.10, amp: 0.38, h2: 0.22, h3: 0.08, decay: 16.0 },
                ToneNote { freq_hz: 392.00, start_sec: 0.11, dur_sec: 0.16, amp: 0.40, h2: 0.18, h3: 0.06, decay: 12.0 },
            ];
            render_notes_to_wav(&notes, 0.29, volume_pct)
        }

        // --- 3. МЯГКИЙ ПИНГ ---
        (SoundProfile::SoftPing, SoundEvent::Revive) => {
            let notes = [
                ToneNote { freq_hz: 587.33, start_sec: 0.0, dur_sec: 0.28, amp: 0.44, h2: 0.08, h3: 0.01, decay: 8.5 },
                ToneNote { freq_hz: 880.00, start_sec: 0.12, dur_sec: 0.34, amp: 0.48, h2: 0.07, h3: 0.01, decay: 7.0 },
            ];
            render_notes_to_wav(&notes, 0.48, volume_pct)
        }
        (SoundProfile::SoftPing, SoundEvent::SoftNotify) => {
            let notes = [
                ToneNote { freq_hz: 698.46, start_sec: 0.0, dur_sec: 0.25, amp: 0.34, h2: 0.06, h3: 0.0, decay: 9.5 },
                ToneNote { freq_hz: 880.00, start_sec: 0.12, dur_sec: 0.28, amp: 0.36, h2: 0.05, h3: 0.0, decay: 8.5 },
            ];
            render_notes_to_wav(&notes, 0.42, volume_pct)
        }
        (SoundProfile::SoftPing, SoundEvent::Bleedout) => {
            let notes = [
                ToneNote { freq_hz: 349.23, start_sec: 0.0, dur_sec: 0.24, amp: 0.32, h2: 0.08, h3: 0.0, decay: 8.5 },
                ToneNote { freq_hz: 293.66, start_sec: 0.15, dur_sec: 0.28, amp: 0.34, h2: 0.06, h3: 0.0, decay: 7.5 },
            ];
            render_notes_to_wav(&notes, 0.45, volume_pct)
        }
    }
}

pub fn play_event(profile: SoundProfile, event: SoundEvent, volume_pct: u8) {
    let wav = synthesize_wav(profile, event, volume_pct).into_boxed_slice();
    let Ok(mut slot) = ACTIVE_WAV.lock() else {
        return;
    };

    unsafe {
        // Stop any in-flight async sound before releasing the previous heap buffer.
        let _ = PlaySoundW(None, None, SND_FLAGS(0));
    }

    *slot = Some(wav);
    if let Some(buf) = slot.as_ref() {
        let ok = unsafe {
            PlaySoundW(
                PCWSTR(buf.as_ptr() as *const u16),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            )
            .as_bool()
        };
        if !ok {
            unsafe {
                let _ = MessageBeep(MB_ICONEXCLAMATION);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verify_wav(bytes: &[u8], name: &str) {
        assert!(bytes.len() > 44, "{name}: wav too short");
        assert_eq!(&bytes[0..4], b"RIFF", "{name}: missing RIFF header");
        assert_eq!(&bytes[8..12], b"WAVE", "{name}: missing WAVE header");
        assert_eq!(&bytes[12..16], b"fmt ", "{name}: missing fmt chunk");
        assert_eq!(&bytes[36..40], b"data", "{name}: missing data chunk");

        let mut max_abs = 0i32;
        for chunk in bytes[44..].chunks_exact(2) {
            let s = i16::from_le_bytes([chunk[0], chunk[1]]);
            max_abs = max_abs.max((s as i32).abs());
        }
        assert!(max_abs > 400, "{name}: peak amplitude too low ({max_abs})");
        assert!(
            max_abs < i16::MAX as i32,
            "{name}: signal clipped ({max_abs})"
        );
    }

    #[test]
    fn test_all_sound_profiles_and_events_valid() {
        for profile in SoundProfile::ALL {
            for event in [SoundEvent::Revive, SoundEvent::SoftNotify, SoundEvent::Bleedout] {
                for vol in [25u8, 80u8, 100u8] {
                    let bytes = synthesize_wav(profile, event, vol);
                    verify_wav(&bytes, &format!("{profile:?}/{event:?}/{vol}"));
                }
            }
        }
    }
}
