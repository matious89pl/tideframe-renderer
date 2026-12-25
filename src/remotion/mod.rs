//! Evaluate a trusted local Remotion project. The browser is a whole-export
//! fallback, including when a later frame needs a feature absent at frame 0.
mod audio;
mod batch;
mod browser;
mod draw;
mod stream;
mod typography;

use crate::{
    canvas::Canvas,
    movie::{self, Codec, Options, Scratch, Writer},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Decode once on the painting process, using the exact evaluator bytes for
/// both serial and parallel rendering.
pub(crate) fn paint_frame(
    raw: &[u8],
    canvas: &mut Canvas,
    public: &Path,
    size: [u32; 2],
    scale: f64,
    opaque: bool,
) -> Result<(), String> {
    let op: draw::Op =
        serde_json::from_slice(raw).map_err(|e| format!("invalid React frame description: {e}"))?;
    op.paint(canvas, public, size, scale, opaque)
}

struct Project {
    root: PathBuf,
    entry: PathBuf,
    props: Value,
    composition: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Meta {
    id: String,
    width: u32,
    height: u32,
    // Remotion 4's CLI omits the frame rate for one-frame compositions.
    fps: Option<f64>,
    frames: u32,
}

#[derive(Debug, PartialEq)]
enum Engine {
    Auto,
    Native,
    Remotion,
}
#[derive(Debug, PartialEq)]
enum Action {
    Inspect,
    Profile,
    Still(u32),
    Render,
    Batch,
}

impl Action {
    fn video(&self) -> bool {
        matches!(self, Self::Render | Self::Batch)
    }
}

struct Job {
    project: Project,
    action: Action,
    engine: Engine,
    output: Option<PathBuf>,
    size: Option<[u32; 2]>,
    movie: Options,
    audio_lufs: Option<f64>,
    require_native: bool,
    reuse: bool,
}

enum Failure {
    Unsupported(String),
    Fatal(String),
}
impl From<String> for Failure {
    fn from(value: String) -> Self {
        Self::Fatal(value)
    }
}

const EXTENSIONS: &[&str] = &["ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts"];
pub fn accepts(input: &str) -> bool {
    let path = Path::new(input);
    path.is_dir()
        || path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| EXTENSIONS.contains(&ext))
}

fn resolve(input: &str) -> Result<(PathBuf, PathBuf), String> {
    let path = fs::canonicalize(input).map_err(|e| format!("{input}: {e}"))?;
    let entry = if path.is_dir() {
        let mut candidates = ["src/index", "src/remotion/index", "remotion/index", "index"]
            .into_iter()
            .flat_map(|base| EXTENSIONS.iter().map(move |ext| format!("{base}.{ext}")))
            .map(|name| path.join(name))
            .filter(|p| p.is_file());
        let first = candidates
            .next()
            .ok_or("no standard Remotion entry found, pass the file containing registerRoot()")?;
        if candidates.next().is_some() {
            return Err(
                "multiple possible entries, pass the file containing registerRoot()".into(),
            );
        }
        first
    } else {
        path
    };
    if !entry.is_file() {
        return Err("expected a local Remotion entry file".into());
    }
    let root = entry
        .ancestors()
        .skip(1)
        .find(|p| p.join("package.json").is_file())
        .ok_or("no package.json found above the Remotion entry")?;
    Ok((root.to_owned(), entry))
}

fn props(input: &str) -> Result<Value, String> {
    let raw = if input.trim_start().starts_with('{') {
        input.to_string()
    } else {
        fs::read_to_string(input).map_err(|_| "expected --props '{...}' or a readable JSON file")?
    };
    let value: Value =
        serde_json::from_str(&raw).map_err(|e| format!("invalid --props JSON: {e}"))?;
    if !value.is_object() {
        return Err("expected --props to contain a JSON object".into());
    }
    Ok(value)
}

fn destination(project: &Project, out: &str, ext: Option<&str>) -> Result<PathBuf, String> {
    let path = std::path::absolute(out).map_err(|e| e.to_string())?;
    let exists = path.try_exists().map_err(|e| e.to_string())?;
    if let Some(ext) = ext {
        if path.extension().is_none_or(|e| e != ext)
            || path.is_symlink()
            || (exists && !path.is_file())
        {
            return Err(format!("expected a regular .{ext} output file"));
        }
    } else if exists || path.is_symlink() {
        return Err("choose a new output directory for the project batch".into());
    }
    // Resolve existing symlinks before creating any output directories, even
    // when the project has no public/ or node_modules/ directory yet.
    let parent = path.parent().ok_or("expected an output filename")?;
    let base = parent
        .ancestors()
        .find(|p| p.is_dir())
        .ok_or("invalid output folder")?;
    let tail = parent.strip_prefix(base).map_err(|e| e.to_string())?;
    if tail
        .components()
        .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err("unexpected parent traversal in a new output folder".into());
    }
    let dir = base.canonicalize().map_err(|e| e.to_string())?.join(tail);
    let output = dir.join(path.file_name().ok_or("expected an output filename")?);
    for name in ["public", "node_modules"] {
        let folder = project.root.join(name);
        if output.starts_with(folder.canonicalize().unwrap_or(folder)) {
            return Err(format!(
                "choose an output outside the project's {name} directory"
            ));
        }
    }
    Ok(output)
}

// A batch may supply a buffered prefix and append an already compressed
// ending. Everything between them is streamed once from the evaluator.
#[derive(Default)]
struct Segment<'a> {
    buffered: &'a [Box<[u8]>],
    first: u32,
    tail: Option<(&'a Path, u32)>,
}

impl Job {
    fn parse(cmd: &str, input: &str, args: &[String]) -> Result<Self, String> {
        let (action, output, rest) = match (cmd, args) {
            ("inspect" | "compositions", rest) => (Action::Inspect, None, rest),
            ("profile", rest) => (Action::Profile, None, rest),
            ("still", [n, out, rest @ ..]) => {
                let frame = n.parse().map_err(|_| "invalid frame")?;
                (Action::Still(frame), Some(out), rest)
            }
            ("batch", [out, rest @ ..]) => (Action::Batch, Some(out), rest),
            ("render", [out, rest @ ..]) => (Action::Render, Some(out), rest),
            _ => return Err("expected a Remotion project and output arguments, see --help".into()),
        };
        let (root, entry) = resolve(input)?;
        let mut project = Project {
            root,
            entry,
            props: json!({}),
            composition: None,
        };
        let mut movie = Options::default();
        let mut audio_lufs = None;
        let mut size = None;
        let mut explicit = false;
        let mut reuse = true;
        let mut engine = Engine::Auto;
        let mut flags = rest.iter().map(String::as_str);
        while let Some(key) = flags.next() {
            if key == "--no-reuse" && action == Action::Batch {
                reuse = false;
                continue;
            }
            if key == "--json" && action == Action::Inspect {
                continue;
            }
            // Accept both Tideframe's spaced flags and Remotion's --key=value.
            let (key, value) = match key.split_once('=') {
                Some(pair) => pair,
                None => (
                    key,
                    flags
                        .next()
                        .ok_or_else(|| format!("missing value for {key}"))?,
                ),
            };
            match key {
                "--engine" => {
                    engine = match value {
                        "auto" => Engine::Auto,
                        "native" => Engine::Native,
                        "remotion" => Engine::Remotion,
                        _ => return Err("expected --engine auto, native or remotion".into()),
                    }
                }
                "--comp" | "--composition" if action != Action::Batch => {
                    project.composition = Some(value.to_owned())
                }
                "--props" => project.props = props(value)?,
                "--size" if action != Action::Inspect => {
                    let (w, h) = value.split_once('x').ok_or("expected WxH")?;
                    let w = w.parse().map_err(|_| "invalid width")?;
                    let h = h.parse().map_err(|_| "invalid height")?;
                    Canvas::check_size(w, h)?;
                    size = Some([w, h]);
                }
                "--encoder" if action.video() => {
                    explicit = true;
                    movie.codec = match value {
                        "x264" => Codec::X264,
                        "videotoolbox" => Codec::VideoToolbox,
                        _ => return Err(format!("unknown encoder {value}")),
                    };
                }
                "--audio-lufs" => {
                    if action != Action::Render {
                        return Err("--audio-lufs requires a single native project render".into());
                    }
                    if audio_lufs.is_some() {
                        return Err("specify --audio-lufs only once".into());
                    }
                    audio_lufs = Some(
                        value
                            .parse::<f64>()
                            .ok()
                            .filter(|n| (-36.0..=-5.0).contains(n))
                            .ok_or("expected --audio-lufs between -36 and -5")?,
                    );
                }
                "--audio" if action == Action::Render => {
                    if movie.audio.is_some() {
                        return Err("specify --audio only once".into());
                    }
                    let sound = Path::new(value);
                    if !sound.is_file() {
                        return Err(format!("missing audio file {value}"));
                    }
                    movie.audio = Some(sound.canonicalize().map_err(|e| e.to_string())?);
                }
                "--quality" | "--bitrate" if action.video() => {
                    movie.set_rate_control(key, value)?
                }
                _ => return Err(format!("unknown Remotion option {key}")),
            }
        }
        movie.validate_encoding()?;
        if audio_lufs.is_some() && (movie.audio.is_some() || engine == Engine::Remotion) {
            return Err("--audio-lufs requires native embedded Audio without --audio".into());
        }
        let require_native = audio_lufs.is_some()
            || movie.audio.is_some()
            || ((explicit || movie.bitrate.is_some() || movie.quality.is_some())
                && movie.codec == Codec::VideoToolbox);
        if engine == Engine::Remotion && (require_native || action == Action::Profile) {
            return Err(
                "profiling, external audio and VideoToolbox require the native engine".into(),
            );
        }
        if action == Action::Batch && engine != Engine::Native {
            return Err("project batches require --engine native".into());
        }
        let ext = match action {
            Action::Batch => None,
            Action::Render => Some("mp4"),
            _ => Some("png"),
        };
        let output = output
            .map(|out| destination(&project, out, ext))
            .transpose()?;
        if let (Some(sound), Some(out)) = (&movie.audio, &output)
            && (out == sound || out.canonicalize().is_ok_and(|path| &path == sound))
        {
            return Err("refusing to overwrite the soundtrack".into());
        }
        Ok(Self {
            project,
            action,
            engine,
            output,
            size,
            movie,
            audio_lufs,
            require_native,
            reuse,
        })
    }

    fn frame(&self) -> Option<u32> {
        match self.action {
            Action::Still(n) => Some(n),
            _ => None,
        }
    }

    fn dimensions(&self, meta: &Meta) -> Result<([u32; 2], f64), String> {
        if let Some(frame) = self.frame()
            && frame >= meta.frames
        {
            return Err(format!("frame {frame} outside 0..{}", meta.frames));
        }
        let [w, h] = self.size.unwrap_or([meta.width, meta.height]);
        Canvas::check_size(w, h)?;
        if u64::from(w) * u64::from(meta.height) != u64::from(h) * u64::from(meta.width) {
            return Err("--size must preserve the composition aspect ratio".into());
        }
        if self.action.video() && (!w.is_multiple_of(2) || !h.is_multiple_of(2)) {
            return Err("4:2:0 video requires even dimensions".into());
        }
        Ok(([w, h], f64::from(w) / f64::from(meta.width)))
    }

    fn protect_assets(&self, assets: &Path) -> Result<(), Failure> {
        if let Some(output) = &self.output {
            let directory = assets.canonicalize().unwrap_or_else(|_| assets.to_owned());
            if output.starts_with(&directory) {
                return Err("choose an output outside the configured public directory"
                    .to_owned()
                    .into());
            }
        }
        Ok(())
    }

    fn check_browser_output(&self) -> Result<(), Failure> {
        let Some(output) = &self.output else {
            return Ok(());
        };
        if !["ts", "js"].iter().any(|ext| {
            self.project
                .root
                .join(format!("remotion.config.{ext}"))
                .is_file()
        }) {
            return Ok(());
        }
        // A browser retry can occur before any native project metadata
        // arrives. Protect known asset roots on that path and forced exports.
        let mut reader = stream::Reader::new(self, true)?;
        match reader.next::<PathBuf>() {
            Ok(assets) => {
                reader.finish()?;
                self.protect_assets(&assets)
            }
            Err(Failure::Unsupported(_)) if !output.exists() => Ok(()),
            Err(Failure::Unsupported(_)) => Err(
                "cannot verify configured public directory, choose a fresh output path"
                    .to_owned()
                    .into(),
            ),
            Err(e) => Err(e),
        }
    }

    fn run(&self, browser: bool, selected: &mut Option<Meta>) -> Result<Value, Failure> {
        let start = Instant::now();
        let mut reader = if browser {
            if selected.is_none() {
                self.check_browser_output()?;
            }
            None
        } else {
            Some(stream::Reader::new(self, false)?)
        };
        let items: Vec<Meta> = match &mut reader {
            Some(reader) => {
                let info: stream::Info = reader.next()?;
                self.protect_assets(&info.assets)?;
                reader.assets = info.assets;
                info.compositions
            }
            // A late fallback already resolved this composition's props and
            // timing. Relisting needlessly bundles twice and evaluates other
            // compositions that may require quite different input props.
            None if selected.is_some() => selected.take().into_iter().collect(),
            None => browser::list(&self.project)?,
        };
        if items.is_empty()
            || items.iter().any(|m| {
                m.id.is_empty()
                    || m.width == 0
                    || m.height == 0
                    || m.frames == 0
                    || match m.fps {
                        Some(rate) => !rate.is_finite() || rate <= 0.,
                        None => !browser || m.frames != 1,
                    }
            })
        {
            return Err("missing or invalid composition metadata".to_owned().into());
        }
        if self.action == Action::Inspect {
            if let Some(reader) = reader {
                reader.finish()?;
            }
            return Ok(json!({"compositions": items}));
        }
        if self.action == Action::Batch {
            return self.batch(
                reader.ok_or("batch needs the native engine".to_owned())?,
                &items,
            );
        }
        let [meta] = items.as_slice() else {
            let names = items
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!("choose --comp from: {names}").into());
        };
        let ([w, h], scale) = self.dimensions(meta)?;
        let filename = if self.action == Action::Render {
            "video.mp4"
        } else {
            "still.png"
        };
        if let Some(parent) = self.output.as_deref().and_then(Path::parent) {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let scratch = self.output.as_deref().map(Scratch::new).transpose()?;
        let path = scratch.as_ref().map(|s| s.path().join(filename));
        let mut report = match reader {
            Some(mut reader) => {
                *selected = Some(meta.clone());
                let silent = path
                    .as_ref()
                    .filter(|_| self.action == Action::Render)
                    .map(|p| p.with_file_name("silent.mp4"));
                let mut stats = self.native(
                    &mut reader,
                    meta,
                    silent.as_deref().or(path.as_deref()),
                    start,
                    Segment::default(),
                )?;
                let embedded = std::mem::take(&mut reader.audio);
                reader.finish()?;
                if let (Some(video), Some(dest)) = (silent, path.as_ref()) {
                    let mix = Instant::now();
                    let fps = meta
                        .fps
                        .ok_or_else(|| "missing native frame rate".to_owned())?;
                    if let Some(sound) = &self.movie.audio {
                        movie::add_audio(&video, sound, dest, f64::from(meta.frames) / fps)?;
                        stats["audio_ms"] = movie::ms(mix.elapsed()).into();
                    } else if embedded.len() > 0 {
                        if let Some(master) =
                            embedded.mux(&video, dest, fps as u32, meta.frames, self.audio_lufs)?
                        {
                            stats["audio_lufs_target"] = master.target.into();
                            stats["audio_lufs_input"] = master.input.into();
                            stats["audio_gain_db"] = master.gain.into();
                        }
                        stats["audio_clips"] = embedded.len().into();
                        stats["audio_ms"] = movie::ms(mix.elapsed()).into();
                    } else if self.audio_lufs.is_some() {
                        return Err("--audio-lufs requires embedded Audio".to_owned().into());
                    } else {
                        fs::rename(&video, dest).map_err(|e| e.to_string())?;
                    }
                }
                stats
            }
            None => {
                let out = path
                    .as_deref()
                    .ok_or_else(|| "expected an export destination".to_owned())?;
                browser::export(&self.project, meta, self.frame(), out, scale)?;
                if self.action == Action::Render {
                    json!({"encoder":"x264"})
                } else {
                    json!({})
                }
            }
        };
        if let (Some(tmp), Some(out)) = (scratch, &self.output) {
            report["bytes"] = fs::metadata(tmp.path().join(filename))
                .map_err(|e| e.to_string())?
                .len()
                .into();
            tmp.install(filename, out)?;
        }
        report["id"] = json!(meta.id);
        report["width"] = w.into();
        report["height"] = h.into();
        report["frames"] = meta.frames.into();
        report["fps"] = meta.fps.into();
        if let Some(n) = self.frame() {
            report["frame"] = n.into();
            report["format"] = "png".into();
        }
        Ok(report)
    }

    fn native(
        &self,
        reader: &mut stream::Reader,
        meta: &Meta,
        output: Option<&Path>,
        start: Instant,
        segment: Segment<'_>,
    ) -> Result<Value, Failure> {
        let ([w, h], scale) = self.dimensions(meta)?;
        let mut writer = match (&self.action, output) {
            (Action::Render | Action::Batch, Some(out)) => {
                let fps = meta
                    .fps
                    .filter(|fps| fps.fract() == 0. && *fps <= i32::MAX as f64)
                    .ok_or_else(|| Failure::Unsupported("expected an integer frame rate".into()))?;
                Some(Writer::new(out, w, h, fps as u32, &self.movie)?)
            }
            _ => None,
        };
        let count = if self.frame().is_some() {
            1
        } else {
            (meta.frames - segment.first - segment.tail.map_or(0, |(_, n)| n)) as usize
        };
        let assets = reader.assets.clone();
        let mut pool =
            crate::movie_draw::react::Pool::start([w, h], scale, &assets, writer.is_some(), count);
        let workers = pool.as_ref().map_or(1, |p| p.len());
        // The producer only needs a text measurement context if workers
        // own the actual frame buffers.
        let mut canvas = if pool.is_some() {
            Canvas::new(1, 1)?
        } else {
            Canvas::new(w, h)?
        };
        let setup = start.elapsed();
        let mut input = Duration::ZERO;
        let mut paint = Duration::ZERO;
        let number = |n: usize| self.frame().unwrap_or(segment.first + n as u32);
        let unsupported =
            |n: usize, e: String| Failure::Unsupported(format!("Frame {}: {e}", number(n)));
        // Fill the lanes, then submit and consume in presentation order.
        // This keeps one display list and at most one bitmap per worker in
        // flight. A late failure abandons the entire scratch movie.
        let depth = workers - 1;
        for n in 0..count + depth {
            if n < count {
                let before = Instant::now();
                let raw = match segment.buffered.get(n) {
                    Some(saved) => saved.as_ref(),
                    None => reader.frame(&mut canvas, number(n))?,
                };
                input += before.elapsed();
                let before = Instant::now();
                if let Some(pool) = &mut pool {
                    pool.submit(n, raw)?;
                } else {
                    paint_frame(
                        raw,
                        &mut canvas,
                        &assets,
                        [w, h],
                        scale,
                        self.frame().is_none(),
                    )
                    .map_err(|e| unsupported(n, e))?;
                }
                paint += before.elapsed();
            }
            if n >= depth {
                let before = Instant::now();
                let pixels = if let Some(pool) = &mut pool {
                    use crate::movie_draw::FrameError;
                    pool.receive(n - depth).map_err(|e| match e {
                        FrameError::Paint(message) => unsupported(n - depth, message),
                        FrameError::Worker(message) => Failure::Fatal(format!(
                            "drawing worker failed on frame {}: {message}",
                            number(n - depth)
                        )),
                    })?
                } else {
                    canvas.pixels()
                };
                paint += before.elapsed();
                if let Some(writer) = &mut writer {
                    writer.push(pixels)?;
                }
            }
        }
        if let Some(pool) = pool {
            pool.finish()?;
        }
        let mut report = if let Some(writer) = writer {
            writer.finish(segment.tail)?
        } else {
            if let Some(out) = output {
                canvas.png(out)?;
            }
            json!({})
        };
        report["workers"] = workers.into();
        report["setup_ms"] = movie::ms(setup).into();
        report["input_ms"] = movie::ms(input).into();
        report["draw_ms"] = movie::ms(paint).into();
        Ok(report)
    }
}

/// All engines return a single machine-readable report. Diagnostics, including
/// the reason for an automatic retry, go to stderr.
pub fn run(cmd: &str, input: &str, args: &[String]) -> Result<Value, String> {
    let start = Instant::now();
    let job = Job::parse(cmd, input, args)?;
    let mut browser = job.engine == Engine::Remotion;
    let mut reason = None;
    let mut selected = None;
    let mut report = match job.run(browser, &mut selected) {
        Ok(report) => report,
        Err(Failure::Fatal(e)) => return Err(e),
        Err(Failure::Unsupported(e)) => {
            if job.engine != Engine::Auto || job.require_native || job.action == Action::Profile {
                return Err(format!("native Remotion evaluation failed: {e}"));
            }
            eprintln!("tideframe: {e}. Retrying with the project's Remotion CLI.");
            browser = true;
            reason = Some(e);
            job.run(true, &mut selected).map_err(|e| match e {
                Failure::Unsupported(e) | Failure::Fatal(e) => e,
            })?
        }
    };
    report["engine"] = if browser { "remotion" } else { "native" }.into();
    if let Some(reason) = reason {
        report["fallback_reason"] = reason.into();
    }
    report["wall_ms"] = movie::ms(start.elapsed()).into();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loudness_is_an_explicit_native_render_option() {
        let parse = |cmd, args: &str| {
            let args = args
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            Job::parse(cmd, "benchmarks/remotion", &args)
        };
        let job = parse("render", "out.mp4 --audio-lufs=-16.5").unwrap();
        assert_eq!(job.audio_lufs, Some(-16.5));
        assert!(job.require_native);
        assert!(parse("render", "out.mp4").unwrap().audio_lufs.is_none());
        for flags in [
            "--audio-lufs -4",
            "--audio-lufs -37",
            "--audio-lufs NaN",
            "--audio-lufs -16 --audio-lufs -12",
            "--audio-lufs -16 --audio Cargo.toml",
            "--engine remotion --audio-lufs -16",
        ] {
            assert!(
                parse("render", &format!("out.mp4 {flags}")).is_err(),
                "{flags}"
            );
        }
        assert!(parse("profile", "--audio-lufs -16").is_err());
        assert!(parse("still", "0 out.png --audio-lufs -16").is_err());
        assert!(parse("batch", "out --engine native --audio-lufs -16").is_err());
    }
}
