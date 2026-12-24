//! Measures how loud the songs of a folder are, together and each on its own, for ReplayGain
//! 2.0 album and track tags.
//!
//! The loudness follows EBU R128, and the gain is what brings the album to −18 LUFS, as in
//! rsgain and foobar2000. Only the tags are changed later, never the audio.

use std::{
    fs::{self, File},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::UNIX_EPOCH,
};

use crate::{
    message::{Message, raw},
    msg,
};
use ebur128::{Channel, EbuR128, Mode};
use serde::{Deserialize, Serialize};
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error as DecodeError,
    formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
};

/// The loudness of ReplayGain 2.0
const REFERENCE_LUFS: f64 = -18.0;

/// Kept as whole numbers, so two values can be compared exactly and are written the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayGain {
    /// In hundredths of a dB
    pub gain_hundredths: i32,
    /// The highest sample, in millionths of the highest possible one
    pub peak_millionths: u32,
}

impl ReplayGain {
    /// As in `-6.52 dB`
    pub fn gain_text(&self) -> String {
        format_gain(self.gain_hundredths)
    }

    /// As in `0.988312`
    pub fn peak_text(&self) -> String {
        let p = self.peak_millionths;
        format!("{}.{:06}", p / 1_000_000, p % 1_000_000)
    }
}

pub fn format_gain(hundredths: i32) -> String {
    let sign = if hundredths < 0 { "-" } else { "" };
    let abs = hundredths.unsigned_abs();
    format!("{sign}{}.{:02} dB", abs / 100, abs % 100)
}

/// `-6.52 dB`, `+3.1 dB` or `-6.52`, as programs write them a bit differently.
pub fn parse_gain(text: &str) -> Option<i32> {
    let number = text.trim().trim_end_matches(|c: char| c.is_alphabetic());
    let value: f64 = number.trim().parse().ok()?;
    value.is_finite().then(|| (value * 100.0).round() as i32)
}

/// A file as it was when it was measured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasuredFile {
    pub name: String,
    pub size: u64,
    pub modified_secs: u64,
    pub modified_nanos: u32,
}

impl MeasuredFile {
    pub fn read(dir: &Path, name: &str) -> Option<Self> {
        let metadata = fs::metadata(dir.join(name)).ok()?;
        let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            name: name.to_owned(),
            size: metadata.len(),
            modified_secs: modified.as_secs(),
            modified_nanos: modified.subsec_nanos(),
        })
    }
}

/// The gain of all songs of a folder together, and of each song.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasuredGain {
    pub gain: ReplayGain,
    /// Sorted by name
    pub files: Vec<MeasuredFile>,
    /// The gain of each song on its own, in the order of `files`. `None` for a silent song.
    #[serde(default)]
    pub tracks: Vec<Option<ReplayGain>>,
}

impl MeasuredGain {
    pub fn track_gain(&self, name: &str) -> Option<ReplayGain> {
        let index = self.files.iter().position(|f| f.name == name)?;
        self.tracks.get(index).copied().flatten()
    }

    /// True if `names` are exactly the files that were measured, and none of them has changed
    /// since. Writing tags changes a file, so this is only true before that.
    pub fn is_current(&self, dir: &Path, names: &[&str]) -> bool {
        let mut names = names.to_vec();
        names.sort_unstable();
        names.len() == self.files.len()
            && names.iter().zip(&self.files).all(|(name, measured)| {
                measured.name == *name && MeasuredFile::read(dir, name).as_ref() == Some(measured)
            })
    }
}

fn new_meter(channels: u32, rate: u32) -> Result<EbuR128, Message> {
    let mode = Mode::I | Mode::SAMPLE_PEAK | Mode::HISTOGRAM;
    let mut meter = EbuR128::new(channels, rate, mode)
        .map_err(|e| msg!("backend.text", text = raw(format!("{e:?}"))))?;
    // A mono file is played on both speakers
    if channels == 1 {
        meter
            .set_channel(0, Channel::DualMono)
            .map_err(|e| msg!("backend.text", text = raw(format!("{e:?}"))))?;
    }
    Ok(meter)
}

/// Decodes the whole song. `None` if it was stopped.
fn measure_song(path: &Path, should_stop: &dyn Fn() -> bool) -> Result<Option<EbuR128>, Message> {
    let file = File::open(path).map_err(|e| msg!("backend.text", text = raw(e)))?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(extension);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            source,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| msg!("backend.reason.notAudio", reason = raw(e)))?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| msg!("backend.reason.noAudio"))?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| msg!("backend.reason.notAudio", reason = raw(e)))?;

    let mut meter: Option<EbuR128> = None;
    let mut samples: Option<SampleBuffer<f32>> = None;
    loop {
        if should_stop() {
            return Ok(None);
        }
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(DecodeError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(msg!("backend.reason.readingFailed", reason = raw(e))),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // A broken frame is skipped, as players do
            Err(DecodeError::DecodeError(_)) => continue,
            Err(e) => return Err(msg!("backend.reason.decodingFailed", reason = raw(e))),
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count() as u32;
        let meter = match &mut meter {
            Some(meter) if meter.channels() == channels && meter.rate() == spec.rate => meter,
            Some(_) => return Err(msg!("backend.reason.formatChanges")),
            None => meter.insert(new_meter(channels, spec.rate)?),
        };
        let buffer = match &mut samples {
            Some(buffer) if buffer.capacity() >= decoded.capacity() * channels as usize => buffer,
            _ => samples.insert(SampleBuffer::new(decoded.capacity() as u64, spec)),
        };
        buffer.copy_interleaved_ref(decoded);
        meter
            .add_frames_f32(buffer.samples())
            .map_err(|e| msg!("backend.text", text = raw(format!("{e:?}"))))?;
    }
    meter
        .map(Some)
        .ok_or_else(|| msg!("backend.reason.noAudio"))
}

/// Measures the songs `names` of `dir` together, on several threads. `None` if it was stopped.
/// The error names the song that couldn't be measured.
pub fn measure_album(
    dir: &Path,
    names: &[&str],
    should_stop: &AtomicBool,
) -> Result<Option<MeasuredGain>, Message> {
    if names.is_empty() {
        return Err(msg!("backend.reason.noSongs"));
    }
    let mut names = names.to_vec();
    names.sort_unstable();
    // Taken before decoding, so a change while measuring makes the result outdated
    let mut files = Vec::new();
    for name in &names {
        files.push(
            MeasuredFile::read(dir, name)
                .ok_or_else(|| msg!("backend.reason.songMissing", file = *name))?,
        );
    }

    let next = Mutex::new(names.iter().enumerate());
    let results = Mutex::new(Vec::new());
    // The others are of no use then
    let has_failed = AtomicBool::new(false);
    let should_stop = || should_stop.load(Ordering::Relaxed) || has_failed.load(Ordering::Relaxed);
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..threads.min(names.len()) {
            scope.spawn(|| {
                loop {
                    let Some((index, name)) = next.lock().unwrap().next() else {
                        break;
                    };
                    let result = measure_song(&dir.join(name), &should_stop)
                        .map_err(|e| msg!("backend.reason.song", file = *name, reason = e));
                    if result.is_err() {
                        has_failed.store(true, Ordering::Relaxed);
                    }
                    results.lock().unwrap().push((index, result));
                }
            });
        }
    });

    let mut results = results.into_inner().unwrap();
    if let Some((_, Err(e))) = results.iter().find(|(_, r)| r.is_err()) {
        return Err(e.clone());
    }
    // In the order of the names
    results.sort_unstable_by_key(|(index, _)| *index);
    let meters: Option<Vec<EbuR128>> = results.into_iter().map(|(_, r)| r.unwrap()).collect();
    let Some(meters) = meters.filter(|m| m.len() == names.len()) else {
        return Ok(None);
    };
    let gain = gain_of(&meters)?.ok_or_else(|| msg!("backend.reason.silent"))?;
    let tracks = meters
        .iter()
        .map(|meter| gain_of(std::slice::from_ref(meter)))
        .collect::<Result<_, _>>()?;
    Ok(Some(MeasuredGain {
        gain,
        files,
        tracks,
    }))
}

/// The gain of the songs together. `None` if they are silent.
fn gain_of(meters: &[EbuR128]) -> Result<Option<ReplayGain>, Message> {
    let loudness = EbuR128::loudness_global_multiple(meters.iter())
        .map_err(|e| msg!("backend.text", text = raw(format!("{e:?}"))))?;
    if !loudness.is_finite() {
        return Ok(None);
    }
    let mut peak: f64 = 0.0;
    for meter in meters {
        for channel in 0..meter.channels() {
            peak = peak.max(
                meter
                    .sample_peak(channel)
                    .map_err(|e| msg!("backend.text", text = raw(format!("{e:?}"))))?,
            );
        }
    }
    Ok(Some(ReplayGain {
        gain_hundredths: ((REFERENCE_LUFS - loudness) * 100.0).round() as i32,
        peak_millionths: (peak * 1_000_000.0).round() as u32,
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{path::PathBuf, process::Command};

    /// A sine tone, encoded as mp3 with `sox` and `lame`. `None` if they are not installed.
    pub(crate) fn make_tone(
        dir: &Path,
        name: &str,
        seconds: u32,
        level_db: f64,
        channels: u32,
    ) -> Option<PathBuf> {
        let wav = dir.join(format!("{name}.wav"));
        let mp3 = dir.join(name);
        let made = Command::new("sox")
            .args(["-n", "-r", "44100", "-b", "16", "-c"])
            .arg(channels.to_string())
            .arg(&wav)
            .args(["synth", &seconds.to_string(), "sine", "1000", "vol"])
            .arg(format!("{level_db}dB"))
            .status()
            .ok()?
            .success()
            && Command::new("lame")
                .args(["--quiet", "--cbr", "-b", "192"])
                .arg(&wav)
                .arg(&mp3)
                .status()
                .ok()?
                .success();
        let _ = fs::remove_file(&wav);
        made.then_some(mp3)
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("varnisher-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn gains_are_written_like_other_programs_do() {
        let gain = ReplayGain {
            gain_hundredths: -652,
            peak_millionths: 988_312,
        };
        assert_eq!(
            (gain.gain_text(), gain.peak_text()),
            ("-6.52 dB".to_owned(), "0.988312".to_owned())
        );
        assert_eq!(format_gain(-5), "-0.05 dB");
        assert_eq!(format_gain(310), "3.10 dB");
        for (text, expected) in [
            ("-6.52 dB", Some(-652)),
            ("+3.1 dB", Some(310)),
            ("-0.05", Some(-5)),
            ("loud", None),
        ] {
            assert_eq!(parse_gain(text), expected, "{text}");
        }
    }

    #[test]
    fn songs_are_measured_together() {
        let dir = TempDir::new("loudness");
        let stop = AtomicBool::new(false);
        // As in the tests of EBU R128, a 1 kHz sine on both channels is as loud in LUFS as its
        // peak in dBFS. sox makes it a bit quieter than asked, so the peak is measured as well.
        let Some(_) = make_tone(&dir.0, "quiet.mp3", 20, -20.0, 2) else {
            eprintln!("sox or lame is missing, skipped");
            return;
        };
        let expected_gain = |gain: &ReplayGain| {
            let peak_db = 20.0 * (gain.peak_millionths as f64 / 1e6).log10();
            ((REFERENCE_LUFS - peak_db) * 100.0).round() as i32
        };
        let one = measure_album(&dir.0, &["quiet.mp3"], &stop)
            .unwrap()
            .unwrap();
        assert!(
            (one.gain.peak_millionths as i64 - 100_000).abs() < 5_000,
            "{one:?}"
        );
        assert!(
            (one.gain.gain_hundredths - expected_gain(&one.gain)).abs() <= 10,
            "{one:?}"
        );

        // Mono counts as being on both speakers
        make_tone(&dir.0, "mono.mp3", 20, -20.0, 1).unwrap();
        let mono = measure_album(&dir.0, &["mono.mp3"], &stop)
            .unwrap()
            .unwrap();
        assert!(
            (mono.gain.gain_hundredths - one.gain.gain_hundredths).abs() <= 10,
            "{mono:?}"
        );

        // Equally long, 10 dB louder: the album is between them, nearer to the louder one
        make_tone(&dir.0, "loud.mp3", 20, -10.0, 2).unwrap();
        let album = measure_album(&dir.0, &["quiet.mp3", "loud.mp3"], &stop)
            .unwrap()
            .unwrap();
        let gain = album.gain.gain_hundredths;
        let (quiet, loud) = (one.gain.gain_hundredths, one.gain.gain_hundredths - 1000);
        assert!(
            (loud..loud + 300).contains(&gain) && gain < quiet,
            "{album:?}"
        );
        assert!((album.gain.peak_millionths as i64 - 316_228).abs() < 10_000);
        let names: Vec<&str> = album.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["loud.mp3", "quiet.mp3"]);
        // Each song on its own is as loud as when it was measured alone
        assert_eq!(album.track_gain("quiet.mp3"), Some(one.gain));
        let loud_alone = album.track_gain("loud.mp3").unwrap();
        assert!((loud_alone.gain_hundredths - loud).abs() <= 10, "{album:?}");
        assert_eq!(album.track_gain("mono.mp3"), None);

        assert!(album.is_current(&dir.0, &["quiet.mp3", "loud.mp3"]));
        assert!(!album.is_current(&dir.0, &["quiet.mp3"]));
        assert!(!album.is_current(&dir.0, &["quiet.mp3", "loud.mp3", "mono.mp3"]));
        let file = File::options()
            .write(true)
            .open(dir.0.join("loud.mp3"))
            .unwrap();
        file.set_modified(UNIX_EPOCH).unwrap();
        assert!(!album.is_current(&dir.0, &["quiet.mp3", "loud.mp3"]));

        let stopped = AtomicBool::new(true);
        assert_eq!(measure_album(&dir.0, &["quiet.mp3"], &stopped), Ok(None));
    }

    #[test]
    fn a_broken_song_is_named() {
        let dir = TempDir::new("loudness-broken");
        fs::write(dir.0.join("noise.mp3"), b"ID3 not really").unwrap();
        let stop = AtomicBool::new(false);
        let error = measure_album(&dir.0, &["noise.mp3"], &stop).unwrap_err();
        assert_eq!(error.params["file"], "noise.mp3".into());
        fs::write(dir.0.join("silent.mp3"), b"").unwrap();
        assert!(measure_album(&dir.0, &["gone.mp3"], &stop).is_err());
    }
}

#[cfg(test)]
mod album_tests {
    use super::*;

    /// Prints the gains of the test album, to compare them with other programs.
    #[test]
    #[ignore = "slow, prints values to compare by hand"]
    fn measures_the_test_album() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("test_data/Polygondwanaland-MP3");
        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".mp3"))
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let stop = AtomicBool::new(false);
        let start = std::time::Instant::now();
        let album = measure_album(&dir, &names, &stop).unwrap().unwrap();
        println!(
            "album {} {} in {:?}",
            album.gain.gain_text(),
            album.gain.peak_text(),
            start.elapsed()
        );
        for (file, track) in album.files.iter().zip(&album.tracks) {
            let gain = track.map_or("silent".to_owned(), |t| t.gain_text());
            println!("track {gain} {}", file.name);
        }
    }
}
