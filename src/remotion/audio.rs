//! Keep frame gains, not decoded audio. FFmpeg streams the local sources and
//! the small gain envelopes through one mix, copying the encoded video.
use super::draw::asset;
use serde::Deserialize;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Event {
    src: String,
    source: f64,
    rate: f64,
    preserve_pitch: bool,
    volume: f32,
}

struct Clip {
    first: u32,
    event: Event,
    path: PathBuf,
    gains: Vec<f32>,
}

impl Clip {
    fn continues(&self, frame: u32, event: &Event) -> bool {
        let n = self.gains.len();
        frame.checked_sub(self.first) == Some(n as u32)
            && event.src == self.event.src
            && event.rate == self.event.rate
            && event.preserve_pitch == self.event.preserve_pitch
            && (self.event.source + n as f64 * event.rate - event.source).abs() < 1e-6
    }
}

pub(super) struct Master {
    pub input: f64,
    pub target: f64,
    pub gain: f64,
}

impl Master {
    // Measure the entire mixed timeline, never the individual clips. FFmpeg
    // emits a running EBU R128 value every 100 ms. Keep only the last one.
    fn measure(cmd: &Command, graph: &str, target: f64) -> Result<Self, String> {
        let analysis = format!(
            "{graph},ebur128=metadata=1,ametadata=mode=print:key=lavfi.r128.I:file=-:direct=1[meter]"
        );
        let mut child = Command::new(cmd.get_program())
            .args(cmd.get_args())
            .args([
                "-filter_complex",
                &analysis,
                "-map",
                "[meter]",
                "-f",
                "null",
                "-",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start ffmpeg for loudness measurement: {e}"))?;
        let reading = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .try_fold(None, |previous, line| {
                let line = line?;
                Ok::<_, std::io::Error>(match line.strip_prefix("lavfi.r128.I=") {
                    Some(value) => value.parse::<f64>().ok(),
                    None => previous,
                })
            });
        if !child.wait().map_err(|e| e.to_string())?.success() {
            return Err("ffmpeg could not measure embedded Audio".into());
        }
        let input = reading
            .map_err(|e| format!("cannot read audio loudness: {e}"))?
            .filter(|v| v.is_finite() && *v > -70.)
            .ok_or("--audio-lufs needs measurable audio above the EBU gate for at least 400 ms")?;
        let gain = (target - input).clamp(-20., 20.);
        Ok(Self {
            input,
            target,
            gain: (gain * 1000.).round() / 1000.,
        })
    }
}

#[derive(Default)]
pub(super) struct Timeline {
    clips: Vec<Clip>,
    events: usize,
}

impl Timeline {
    pub(super) fn push(
        &mut self,
        public: &Path,
        frame: u32,
        events: Vec<Event>,
    ) -> Result<(), String> {
        self.events += events.len();
        if self.events > 1_000_000 {
            return Err("too many Audio frame samples".into());
        }
        for event in events {
            if !(0.0..=u32::MAX as f64).contains(&event.source)
                || !(0.5..=2.0).contains(&event.rate)
                || !(0.0..=1.0).contains(&event.volume)
            {
                return Err("invalid Audio sample".into());
            }
            // Matching by source clock also handles several overlapping
            // instances of one sound, disappearing elements and loop resets.
            if let Some(clip) = self.clips.iter_mut().find(|c| c.continues(frame, &event)) {
                clip.gains.push(event.volume);
            } else {
                if self.clips.len() >= 64 {
                    return Err("more than 64 Audio clips in one composition".into());
                }
                self.clips.push(Clip {
                    first: frame,
                    gains: vec![event.volume],
                    path: asset(public, &event.src)?,
                    event,
                });
            }
        }
        Ok(())
    }

    pub(super) fn len(&self) -> usize {
        self.clips.len()
    }

    pub(super) fn mux(
        &self,
        video: &Path,
        dest: &Path,
        fps: u32,
        frames: u32,
        target: Option<f64>,
    ) -> Result<Option<Master>, String> {
        let samples = |frame: f64| (frame * 48000. / fps as f64).round() as u64;
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-nostdin", "-v", "error", "-xerror", "-i"])
            .arg(video);
        let mut graph = String::new();
        let mut mix = String::new();
        let mut input = 0;
        for (i, clip) in self.clips.iter().enumerate() {
            input += 1;
            cmd.args([
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                "mp3,ogg,wav,mov,aac,flac",
                "-i",
            ])
            .arg(&clip.path);
            let start = samples(clip.event.source);
            let delay = samples(clip.first as f64);
            let duration = samples(clip.first as f64 + clip.gains.len() as f64) - delay;
            graph += &format!(
                "[{input}:a:0]aformat=sample_rates=48000:channel_layouts=stereo:sample_fmts=fltp,atrim=start_sample={start},asetpts=N/SR/TB,"
            );
            let rate = clip.event.rate;
            if rate != 1. {
                if clip.event.preserve_pitch {
                    graph += &format!("atempo={rate},");
                } else {
                    graph += &format!("asetrate={},aresample=48000,", (48000. * rate).round());
                }
            }
            graph += &format!("atrim=end_sample={duration}");
            if clip.gains.iter().all(|&g| g == clip.event.volume) {
                graph += &format!(",volume={}", clip.event.volume);
            } else {
                // One float per frame. Zero-order hold repeats the exact
                // authored gain for each sample until the next video frame.
                let gain = video.with_file_name(format!("gain-{i}.f32"));
                let bytes: Vec<_> = clip.gains.iter().flat_map(|g| g.to_le_bytes()).collect();
                fs::write(&gain, bytes).map_err(|e| format!("cannot write Audio gains: {e}"))?;
                input += 1;
                cmd.args(["-f", "f32le", "-ar", &fps.to_string(), "-ac", "1", "-i"])
                    .arg(gain);
                graph += &format!(
                    "[src{i}];[{input}:a:0]aresample=48000:filter_size=0:phase_shift=0:linear_interp=0,pan=stereo|c0=c0|c1=c0[g{i}];[src{i}][g{i}]amultiply"
                );
            }
            graph += &format!(",adelay={delay}S:all=1[out{i}];");
            mix += &format!("[out{i}]");
        }
        let count = self.len();
        let total = samples(frames as f64);
        graph += &format!(
            "{mix}amix=inputs={count}:normalize=0,apad=whole_len={total},atrim=end_sample={total},asetpts=N/SR/TB"
        );
        let master = target
            .map(|t| Master::measure(&cmd, &graph, t))
            .transpose()?;
        if let Some(level) = &master {
            // Preserve dynamics with one gain, then limit oversampled peaks
            // with headroom for the AAC encode and 1 ms of lookahead.
            graph += &format!(
                ",volume={:.3}dB,aresample=192000,alimiter=limit=0.74:attack=1:release=60:level=false,aresample=48000",
                level.gain,
            );
        }
        graph += "[sound]";
        let status = cmd
            .args([
                "-filter_complex",
                &graph,
                "-map",
                "0:v:0",
                "-map",
                "[sound]",
                "-map_metadata",
                "-1",
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
            ])
            .arg(dest)
            .status()
            .map_err(|e| format!("cannot start ffmpeg for embedded Audio: {e}"))?;
        if !status.success() {
            return Err(format!("embedded Audio mix failed ({status})"));
        }
        Ok(master)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(source: f64, volume: f32) -> Event {
        // A known regular file is enough to test grouping without decoding.
        Event {
            src: "Cargo.toml".into(),
            source,
            rate: 1.5,
            preserve_pitch: true,
            volume,
        }
    }

    #[test]
    fn follows_source_clocks_across_overlaps_gaps_and_resets() {
        let mut mix = Timeline::default();
        let public = Path::new(env!("CARGO_MANIFEST_DIR"));
        mix.push(public, 3, vec![event(17., 0.)]).unwrap();
        mix.push(public, 4, vec![event(0., 0.2), event(18.5, 0.8)])
            .unwrap();
        mix.push(public, 5, vec![event(20., 1.), event(1.5, 0.4)])
            .unwrap();
        mix.push(public, 6, vec![event(17., 0.5)]).unwrap();
        mix.push(public, 9, vec![event(18.5, 0.5)]).unwrap();
        assert_eq!(mix.len(), 4);
        assert_eq!(mix.clips[0].gains, [0., 0.8, 1.]);
        assert_eq!(mix.clips[1].gains, [0.2, 0.4]);
        assert_eq!(mix.clips[2].first, 6);
        assert_eq!(mix.clips[3].first, 9);
    }

    #[test]
    fn rejects_invalid_samples_and_excessive_clips() {
        let mut mix = Timeline::default();
        let public = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(mix.push(public, 0, vec![event(-1., 1.)]).is_err());
        assert!(mix.push(public, 0, vec![event(0., f32::NAN)]).is_err());
        let mut escape = event(0., 1.);
        escape.src = "../outside.wav".into();
        assert!(mix.push(public, 0, vec![escape]).is_err());
        for _ in 0..64 {
            mix.push(public, 0, vec![event(0., 0.1)]).unwrap();
        }
        assert!(mix.push(public, 0, vec![event(0., 0.1)]).is_err());
    }
}
