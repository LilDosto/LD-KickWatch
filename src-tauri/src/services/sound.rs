use crate::error::AppError;
use std::f64::consts::PI;
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;

pub struct SoundService;

impl SoundService {
    pub fn play_notification(custom_path: Option<&str>, is_alert: bool) -> Result<(), AppError> {
        let custom_file = custom_path
            .filter(|p| !p.trim().is_empty() && Path::new(p).exists())
            .map(|s| s.to_string());

        std::thread::spawn(move || {
            let (_stream, stream_handle) = match rodio::OutputStream::try_default() {
                Ok(s) => s,
                Err(e) => {
                    log::warn!("Ses çıkış aygıtı açılamadı: {}", e);
                    return;
                }
            };

            let sink = match rodio::Sink::try_new(&stream_handle) {
                Ok(s) => s,
                Err(e) => {
                    log::warn!("Ses kanalı oluşturulamadı: {}", e);
                    return;
                }
            };

            if let Some(path) = custom_file {
                if let Ok(file) = File::open(path) {
                    let reader = BufReader::new(file);
                    if let Ok(source) = rodio::Decoder::new(reader) {
                        sink.append(source);
                        sink.sleep_until_end();
                        return;
                    }
                }
            }

            // Fallback: synthesized pleasant harmonic chime
            let wav_bytes = if is_alert {
                Self::generate_chime_wav(659.25, 1046.50, 300)
            } else {
                Self::generate_chime_wav(587.33, 880.0, 260)
            };

            let cursor = Cursor::new(wav_bytes);
            if let Ok(source) = rodio::Decoder::new(cursor) {
                sink.append(source);
                sink.sleep_until_end();
            }
        });

        Ok(())
    }

    pub fn generate_chime_wav(freq1: f64, freq2: f64, duration_ms: u32) -> Vec<u8> {
        let sample_rate: u32 = 44100;
        let total_samples = (sample_rate * duration_ms) / 1000;
        let half_samples = total_samples / 2;

        let mut pcm_samples: Vec<i16> = Vec::with_capacity(total_samples as usize);

        for i in 0..total_samples {
            let freq = if i < half_samples { freq1 } else { freq2 };
            let local_index = if i < half_samples {
                i
            } else {
                i - half_samples
            };
            let local_len = if i < half_samples {
                half_samples
            } else {
                total_samples - half_samples
            };

            let t = local_index as f64 / sample_rate as f64;
            let mut envelope = (-4.5 * (local_index as f64 / local_len as f64)).exp();
            if local_index < 200 {
                envelope *= local_index as f64 / 200.0;
            }

            let sample_f = (2.0 * PI * freq * t).sin() * 0.35 * envelope;
            let sample_i16 = (sample_f * i16::MAX as f64) as i16;
            pcm_samples.push(sample_i16);
        }

        let mut wav = Vec::with_capacity(44 + pcm_samples.len() * 2);
        let data_size = (pcm_samples.len() * 2) as u32;

        // RIFF header
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_size).to_le_bytes());
        wav.extend_from_slice(b"WAVE");

        // fmt chunk
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes()); // Subchunk1Size
        wav.extend_from_slice(&1u16.to_le_bytes()); // AudioFormat (1 = PCM)
        wav.extend_from_slice(&1u16.to_le_bytes()); // NumChannels (1 = Mono)
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // ByteRate
        wav.extend_from_slice(&2u16.to_le_bytes()); // BlockAlign
        wav.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample

        // data chunk
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_size.to_le_bytes());
        for s in pcm_samples {
            wav.extend_from_slice(&s.to_le_bytes());
        }

        wav
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_chime_wav_valid_riff_header() {
        let wav = SoundService::generate_chime_wav(587.33, 880.0, 260);
        assert!(wav.len() > 44);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
    }

    #[test]
    fn test_generate_alert_chime_wav_duration() {
        let wav = SoundService::generate_chime_wav(659.25, 1046.50, 300);
        assert!(wav.len() > 44);
        let sample_rate = 44100u32;
        let expected_samples = (sample_rate * 300) / 1000;
        let expected_data_bytes = expected_samples * 2;
        assert_eq!((wav.len() - 44) as u32, expected_data_bytes);
    }
}
