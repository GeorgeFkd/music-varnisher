use std::path::Path;

use lofty::{config::ParseOptions, file::AudioFile, probe::Probe};

/// The length of the audio itself, as the tag for it is usually missing.
pub fn read_duration_seconds(file: &Path) -> Option<u32> {
    let options = ParseOptions::new().read_tags(false).read_cover_art(false);
    let audio = Probe::open(file).ok()?.options(options).read().ok()?;
    let seconds = audio.properties().duration().as_secs_f64().round() as u32;
    (seconds > 0).then_some(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 128 kbit/s and 44.1 kHz, where a frame has 417 bytes and 1152 samples
    fn frames(count: usize) -> Vec<u8> {
        let mut frame = vec![0xff, 0xfb, 0x90, 0x00];
        frame.resize(417, 0);
        frame.repeat(count)
    }

    #[test]
    fn length_comes_from_the_audio() {
        let name = format!("varnisher-duration-{}.mp3", std::process::id());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, frames(1148)).unwrap();
        assert_eq!(read_duration_seconds(&file), Some(30));

        // With a variable bitrate, the first frame says how many there are
        let mut variable = frames(100);
        variable[36..40].copy_from_slice(b"Xing");
        variable[40..44].copy_from_slice(&3u32.to_be_bytes());
        variable[44..48].copy_from_slice(&2297u32.to_be_bytes());
        variable[48..52].copy_from_slice(&41700u32.to_be_bytes());
        std::fs::write(&file, variable).unwrap();
        assert_eq!(read_duration_seconds(&file), Some(60));

        std::fs::write(&file, b"audio").unwrap();
        assert_eq!(read_duration_seconds(&file), None);
        std::fs::remove_file(&file).unwrap();
    }
}
