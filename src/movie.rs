//! Stream one bitmap at a time. Timings are wall-clock time on the producer
//! thread, not a sum of overlapping CPU and hardware utilization.
#[doc(hidden)]
pub use crate::movie_draw::{draw_worker, enable_workers};
use crate::{
    Composition,
    encoder::{Encoder, RateControl},
    movie_software::Software,
    render::Renderer,
};
use serde_json::{Value, json};
use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Codec {
    #[default]
    VideoToolbox,
    X264,
}
enum Sink {
    Apple(Encoder),
    Software(Software),
}

pub struct Options {
    pub codec: Codec,
    pub assets: PathBuf,
    /// Explicit VideoToolbox target in bits per second. Excludes quality.
    pub bitrate: Option<u32>,
    /// Explicit VideoToolbox quality from 1 to 100. If neither target is
    /// specified, hardware uses quality 60 and software uses CRF 16.
    pub quality: Option<u8>,
    pub audio: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            codec: Codec::default(),
            assets: crate::render::DEFAULT_ASSETS.into(),
            bitrate: None,
            quality: None,
            audio: None,
        }
    }
}

impl Options {
    /// Both CLI front ends accept the same rate-control flags in either order
    /// relative to --encoder. Validate the codec once all flags are known.
    pub fn set_rate_control(&mut self, key: &str, value: &str) -> Result<(), String> {
        if self.bitrate.is_some() || self.quality.is_some() {
            return Err("specify only one of --bitrate or --quality".into());
        }
        match key {
            "--bitrate" => {
                self.bitrate = Some(value.parse().map_err(|_| "expected a positive bitrate")?)
            }
            "--quality" => {
                self.quality = Some(
                    value
                        .parse()
                        .map_err(|_| "expected an integer quality from 1 to 100")?,
                )
            }
            _ => return Err(format!("unknown rate control {key}")),
        }
        Ok(())
    }

    pub fn validate_encoding(&self) -> Result<(), String> {
        self.rate_control().map(|_| ())
    }

    fn rate_control(&self) -> Result<Option<RateControl>, String> {
        let rate = match (self.codec, self.bitrate, self.quality) {
            (_, Some(_), Some(_)) => {
                return Err("specify only one of --bitrate or --quality".into());
            }
            (Codec::X264, None, None) => return Ok(None),
            (Codec::X264, _, _) => {
                return Err(
                    "x264 uses CRF 16. --bitrate and --quality are for VideoToolbox".into(),
                );
            }
            (Codec::VideoToolbox, Some(bps), None) => RateControl::Bitrate(bps),
            (Codec::VideoToolbox, None, quality) => RateControl::Quality(quality.unwrap_or(60)),
        };
        rate.validate()?;
        Ok(Some(rate))
    }
}

/// A unique sibling directory keeps temporary outputs on the same volume
/// for atomic replacement. Never clean up a path we didn't create.
pub struct Scratch(PathBuf);
impl Scratch {
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn new(out: &Path) -> Result<Self, String> {
        let parent = out.parent().ok_or("expected an output filename")?;
        for i in 0..100 {
            let path = parent.join(format!(".tideframe-{}-{i}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
        Err("cannot reserve temporary output".into())
    }
    pub(crate) fn install_directory(&self, name: &str, out: &Path) -> Result<(), String> {
        use std::ffi::{CString, c_char};
        use std::os::unix::ffi::OsStrExt;
        unsafe extern "C" {
            fn tf_install_directory(from: *const c_char, to: *const c_char) -> i32;
        }
        let path = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string());
        let from = path(&self.0.join(name))?;
        let to = path(out)?;
        // SAFETY: neither path is modified or retained by renamex_np.
        if unsafe { tf_install_directory(from.as_ptr(), to.as_ptr()) } != 0 {
            let e = std::io::Error::last_os_error();
            return Err(format!("cannot install batch in {}: {e}", out.display()));
        }
        Ok(())
    }
    pub fn install(&self, name: &str, out: &Path) -> Result<(), String> {
        fs::rename(self.0.join(name), out).map_err(|e| format!("{}: {e}", out.display()))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.
}

/// Sample every decoded frame without opening an encoder or writing pixels.
/// Overlap costs belong to the outgoing scene, as in the export timings.
pub fn profile(comp: &Composition, assets: &Path) -> Result<Value, String> {
    let start = Instant::now();
    let mut renderer = Renderer::new(comp, assets)?;
    let spans = comp.timeline()?;
    let setup = ms(start.elapsed());
    let mut scene_costs = vec![Duration::ZERO; spans.len()];
    let mut scene_frames = vec![0u32; spans.len()];
    let frames = renderer.frames();
    let workers = crate::movie_draw::draw(
        comp,
        &mut renderer,
        0..frames,
        false,
        |frame, _, elapsed| {
            let scene = spans.partition_point(|s| s.end <= frame);
            scene_costs[scene] += elapsed;
            scene_frames[scene] += 1;
            Ok(())
        },
    )?;
    let draw = ms(scene_costs.iter().sum());
    Ok(json!({
        "frames":frames, "workers":workers, "draw_ms":draw,
        "draw_fps":1000. * f64::from(renderer.frames()) / draw,
        "scene_draw_ms":scene_costs.into_iter().map(ms).collect::<Vec<_>>(),
        "scene_frames":scene_frames, "setup_ms":setup, "wall_ms":ms(start.elapsed()),
    }))
}

/// Shared streaming sink for the layer timeline and evaluated React frames.
pub(crate) struct Writer<'a> {
    sink: Sink,
    out: &'a Path,
    rate: Option<RateControl>,
    submit: Duration,
}

impl<'a> Writer<'a> {
    pub(crate) fn new(
        out: &'a Path,
        width: u32,
        height: u32,
        fps: u32,
        opts: &Options,
    ) -> Result<Self, String> {
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err("4:2:0 video requires even dimensions".into());
        }
        let rate = opts.rate_control()?;
        let sink = match rate {
            Some(rate) => Sink::Apple(Encoder::with_rate(out, width, height, fps, rate)?),
            None => Sink::Software(Software::new(out, width, height, fps)?),
        };
        Ok(Self {
            sink,
            out,
            rate,
            submit: Duration::ZERO,
        })
    }

    pub(crate) fn push(&mut self, pixels: &[u8]) -> Result<(), String> {
        let before = Instant::now();
        match &mut self.sink {
            Sink::Apple(enc) => enc.push(pixels)?,
            Sink::Software(enc) => enc.push(pixels)?,
        }
        self.submit += before.elapsed();
        Ok(())
    }

    pub(crate) fn finish(self, tail: Option<(&Path, u32)>) -> Result<Value, String> {
        let Self {
            sink: encoder,
            out,
            rate,
            submit,
        } = self;
        let (bitrate, quality) = rate.map(RateControl::targets).unwrap_or_default();
        let (name, encode_ms, mux_ms, copy_ms, drain_ms) = match encoder {
            Sink::Apple(enc) => {
                let stats = enc.finish_with_tail(tail)?;
                (
                    "videotoolbox",
                    stats.encode_ms,
                    Some(stats.mux_ms),
                    Some(stats.copy_ms),
                    Some(stats.drain_ms),
                )
            }
            Sink::Software(enc) => {
                let before = Instant::now();
                enc.finish(out)?;
                ("x264", ms(submit + before.elapsed()), None, None, None)
            }
        };
        Ok(json!({
            "encoder":name,"bitrate":bitrate,"quality":quality,"appended_frames":tail.map_or(0, |(_,n)|n),
            "submit_ms":ms(submit),"encode_ms":encode_ms,"mux_ms":mux_ms,"copy_ms":copy_ms,"drain_ms":drain_ms
        }))
    }
}

pub(crate) fn encode(
    comp: &Composition,
    renderer: &mut Renderer,
    range: Range<u32>,
    out: &Path,
    opts: &Options,
    tail: Option<(&Path, u32)>,
) -> Result<Value, String> {
    if tail.is_some() && opts.codec != Codec::VideoToolbox {
        return Err("only hardware H.264 supports batch reuse".into());
    }
    let mut writer = Writer::new(out, comp.width, comp.height, comp.fps, opts)?;
    let mut draw = Duration::ZERO;
    let frames = range.len();
    let mut scene_costs = vec![Duration::ZERO; comp.scenes.len()];
    let spans = comp.timeline()?;
    let workers =
        crate::movie_draw::draw(comp, renderer, range, true, |frame, pixels, elapsed| {
            draw += elapsed;
            scene_costs[spans.partition_point(|s| s.end <= frame)] += elapsed;
            writer.push(pixels)
        })?;
    let mut report = writer.finish(tail)?;
    report["frames"] = frames.into();
    report["workers"] = workers.into();
    report["draw_ms"] = ms(draw).into();
    report["scene_draw_ms"] = scene_costs.into_iter().map(ms).map(Value::from).collect();
    Ok(report)
}

pub(crate) fn add_audio(
    movie: &Path,
    sound: &Path,
    dest: &Path,
    seconds: f64,
) -> Result<(), String> {
    let fade = (seconds / 4.).min(0.35);
    let filter = format!(
        "asetpts=PTS-STARTPTS,atrim=duration={seconds:.9},loudnorm=I=-16:TP=-1.5:LRA=11,aresample=48000,apad,atrim=duration={seconds:.9},afade=t=out:st={:.9}:d={fade:.9}",
        seconds - fade
    );
    let status = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(movie)
        .args(["-protocol_whitelist", "file", "-i"])
        .arg(sound)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-map_metadata",
            "-1",
            "-c:v",
            "copy",
            "-af",
            &filter,
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
        ])
        .arg(dest)
        .status()
        .map_err(|e| format!("cannot start ffmpeg for audio: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("audio mux failed ({status})"))
    }
}

/// Check the complete set of input files before replacing any output. This
/// also prevents an earlier batch job from overwriting a later source clip.
pub fn preflight<'a>(
    specs: &[Composition],
    opts: &Options,
    outputs: impl IntoIterator<Item = &'a Path>,
) -> Result<(), String> {
    opts.validate_encoding()?;
    let mut inputs = std::collections::HashSet::new();
    let canonical = |path: &Path| {
        path.canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))
    };
    if let Some(sound) = &opts.audio {
        if !sound.is_file() {
            return Err(format!("missing audio file {}", sound.display()));
        }
        inputs.insert(canonical(sound)?);
    }
    for comp in specs {
        let files = Renderer::inputs(comp, &opts.assets)?;
        if !files.is_empty() {
            let root = canonical(&opts.assets)?;
            for input in files {
                let file = canonical(&input)?;
                if !file.is_file() || !file.starts_with(&root) {
                    return Err(format!("invalid local asset {}", input.display()));
                }
                inputs.insert(file);
            }
        }
    }
    for file in outputs {
        if file.try_exists().map_err(|e| e.to_string())? {
            if !file.is_file() {
                return Err(format!("expected a regular file at {}", file.display()));
            }
            if inputs.contains(&canonical(file)?) {
                return Err(format!("refusing to overwrite input {}", file.display()));
            }
        }
    }
    Ok(())
}

pub fn render(comp: &Composition, out: &Path, opts: &Options) -> Result<Value, String> {
    preflight(std::slice::from_ref(comp), opts, [out])?;
    render_checked(comp, out, opts)
}

pub(crate) fn render_checked(
    comp: &Composition,
    out: &Path,
    opts: &Options,
) -> Result<Value, String> {
    let start = Instant::now();
    let mut renderer = Renderer::new(comp, &opts.assets)?;
    let frames = renderer.frames();
    let setup = ms(start.elapsed());
    let mut report = if let Some(sound) = &opts.audio {
        let tmp = Scratch::new(out)?;
        let silent = tmp.0.join("silent.mp4");
        let mut report = encode(comp, &mut renderer, 0..frames, &silent, opts, None)?;
        let mix = Instant::now();
        add_audio(
            &silent,
            sound,
            &tmp.0.join("mixed.mp4"),
            frames as f64 / comp.fps as f64,
        )?;
        tmp.install("mixed.mp4", out)?;
        report["audio_ms"] = ms(mix.elapsed()).into();
        report
    } else {
        encode(comp, &mut renderer, 0..frames, out, opts, None)?
    };
    report["bytes"] = std::fs::metadata(out)
        .map_err(|e| e.to_string())?
        .len()
        .into();
    report["setup_ms"] = setup.into();
    report["wall_ms"] = ms(start.elapsed()).into();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_install_preserves_a_concurrently_created_empty_directory() {
        fs::create_dir_all("build").unwrap();
        let root = Scratch::new(Path::new("build/test")).unwrap();
        let out = root.path().join("destination");
        let scratch = Scratch::new(&out).unwrap();
        let staged = scratch.path().join("movies");
        fs::create_dir(&staged).unwrap();
        fs::write(staged.join("marker"), b"ready").unwrap();
        fs::create_dir(&out).unwrap();
        assert!(scratch.install_directory("movies", &out).is_err());
        assert!(out.read_dir().unwrap().next().is_none());
        assert!(staged.join("marker").is_file());
        fs::remove_dir(&out).unwrap();
        scratch.install_directory("movies", &out).unwrap();
        assert_eq!(fs::read(out.join("marker")).unwrap(), b"ready");
    }

    #[test]
    fn rate_targets_match_mode_and_codec() {
        let mut options = Options::default();
        let targets = |opts: &Options| opts.rate_control().unwrap().map(RateControl::targets);
        assert_eq!(targets(&options), Some((None, Some(0.60))));
        options.quality = Some(100);
        assert_eq!(targets(&options), Some((None, Some(1.0))));
        options.bitrate = Some(8_000_000);
        assert!(options.validate_encoding().is_err());
        options.quality = None;
        assert_eq!(targets(&options), Some((Some(8_000_000), None)));
        options.codec = Codec::X264;
        assert!(options.validate_encoding().is_err());
        options.bitrate = None;
        assert_eq!(targets(&options), None);
    }
}
