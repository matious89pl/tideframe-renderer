//! Stream one bitmap at a time. Timings are wall-clock time on the producer
//! thread, not a sum of overlapping CPU and hardware utilization.
use crate::{Composition, encoder::Encoder, movie_software::Software, render::Renderer};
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
    pub bitrate: u32,
    pub audio: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            codec: Codec::default(),
            assets: crate::render::DEFAULT_ASSETS.into(),
            bitrate: 8_000_000,
            audio: None,
        }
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
    pub fn install(&self, name: &str, out: &Path) -> Result<(), String> {
        fs::rename(self.0.join(name), out).map_err(|e| format!("{}: {e}", out.display()))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ms(d: Duration) -> f64 {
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
    for frame in 0..renderer.frames() {
        let scene = spans.partition_point(|s| s.end <= frame);
        let before = Instant::now();
        std::hint::black_box(renderer.draw(frame)?);
        scene_costs[scene] += before.elapsed();
        scene_frames[scene] += 1;
    }
    let draw = ms(scene_costs.iter().sum());
    Ok(json!({
        "frames":renderer.frames(), "draw_ms":draw,
        "draw_fps":1000. * f64::from(renderer.frames()) / draw,
        "scene_draw_ms":scene_costs.into_iter().map(ms).collect::<Vec<_>>(),
        "scene_frames":scene_frames, "setup_ms":setup, "wall_ms":ms(start.elapsed()),
    }))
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
    if !comp.width.is_multiple_of(2) || !comp.height.is_multiple_of(2) {
        return Err("4:2:0 video requires even dimensions".into());
    }
    let mut encoder = match opts.codec {
        Codec::VideoToolbox => Sink::Apple(Encoder::new(
            out,
            comp.width,
            comp.height,
            comp.fps,
            opts.bitrate,
        )?),
        Codec::X264 => Sink::Software(Software::new(out, comp)?),
    };
    let mut draw = Duration::ZERO;
    let mut submit = Duration::ZERO;
    let frames = range.len();
    let mut scene_costs = vec![Duration::ZERO; comp.scenes.len()];
    let spans = comp.timeline()?;
    for frame in range {
        let before = Instant::now();
        let pixels = renderer.draw(frame)?;
        let elapsed = before.elapsed();
        draw += elapsed;
        scene_costs[spans.partition_point(|s| s.end <= frame)] += elapsed;
        let before = Instant::now();
        match &mut encoder {
            Sink::Apple(enc) => enc.push(pixels)?,
            Sink::Software(enc) => enc.push(pixels)?,
        }
        submit += before.elapsed();
    }
    let (name, encode_ms, mux_ms, bitrate, copy_ms, drain_ms) = match encoder {
        Sink::Apple(enc) => {
            let stats = enc.finish_with_tail(tail)?;
            (
                "videotoolbox",
                stats.encode_ms,
                Some(stats.mux_ms),
                Some(opts.bitrate),
                Some(stats.copy_ms),
                Some(stats.drain_ms),
            )
        }
        Sink::Software(enc) => {
            let before = Instant::now();
            enc.finish(out)?;
            (
                "x264",
                ms(submit + before.elapsed()),
                None,
                None,
                None,
                None,
            )
        }
    };
    Ok(json!({
        "frames":frames,"encoder":name,"bitrate":bitrate,"appended_frames":tail.map_or(0, |(_,n)|n),
        "draw_ms":ms(draw),"scene_draw_ms":scene_costs.into_iter().map(ms).collect::<Vec<_>>(),
        "submit_ms":ms(submit),"encode_ms":encode_ms,"mux_ms":mux_ms,"copy_ms":copy_ms,"drain_ms":drain_ms
    }))
}

fn add_audio(movie: &Path, sound: &Path, dest: &Path, seconds: f64) -> Result<(), String> {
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
    report["setup_ms"] = setup.into();
    report["wall_ms"] = ms(start.elapsed()).into();
    Ok(report)
}
