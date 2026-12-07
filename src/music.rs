//! Slideshow music: an audio file decoded and played in a loop on the default output device.

use std::{fs::File, io::BufReader, path::Path};

/// A playing music file; dropping it stops the sound.
pub struct Music {
    // Field order matters: the player must be dropped before the device it plays on.
    player: rodio::Player,
    _device: rodio::MixerDeviceSink,
}

impl Music {
    /// Starts playing `path` in a loop. Fails with a message to show when the file cannot be
    /// read or decoded, or when there is no output device.
    pub fn play(path: &Path) -> Result<Music, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let source = rodio::Decoder::new_looped(BufReader::new(file)).map_err(|e| e.to_string())?;
        let mut device = rodio::DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string())?;
        device.log_on_drop(false);
        let player = rodio::Player::connect_new(device.mixer());
        player.append(source);
        Ok(Music { player, _device: device })
    }

    /// Pauses or resumes the music.
    pub fn set_paused(&self, paused: bool) {
        if paused != self.player.is_paused() {
            if paused {
                self.player.pause();
            } else {
                self.player.play();
            }
        }
    }

    /// Whether the music is paused.
    #[cfg(test)]
    pub fn is_paused(&self) -> bool {
        self.player.is_paused()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One second of 8-bit mono silence at `rate` samples per second, as a WAV file.
    fn silent_wav(rate: u32) -> Vec<u8> {
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + rate).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.resize(wav.len() + rate as usize, 128);
        wav
    }

    #[test]
    fn unreadable_music_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let not_audio = dir.path().join("notes.mp3");
        std::fs::write(&not_audio, b"not audio at all").unwrap();
        assert!(Music::play(&dir.path().join("missing.mp3")).is_err());
        assert!(Music::play(&not_audio).is_err());
    }

    /// Needs a sound output device, so it is not run by default.
    #[test]
    #[ignore]
    fn music_pauses_and_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("silence.wav");
        std::fs::write(&wav, silent_wav(8000)).unwrap();
        let music = Music::play(&wav).unwrap();
        assert!(!music.is_paused());
        music.set_paused(true);
        assert!(music.is_paused());
        music.set_paused(false);
        assert!(!music.is_paused());
    }
}
