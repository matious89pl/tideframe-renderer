mod demo;

use std::{env, fs, path::Path, process::ExitCode};
use tideframe::{
    Composition, batch,
    movie::{self, Codec, Options, Scratch},
    remotion,
    render::Renderer,
};

const HELP: &str = "Tideframe · local Apple Silicon renderer
  tideframe demo [--output DIR] [--] [TITLE]
  tideframe inspect FILE.json [--json]
  tideframe profile FILE.json [--assets DIR] [--size WxH]
  tideframe still FILE.json FRAME OUT.png [--assets DIR] [--size WxH]
  tideframe batch JSON_DIR OUTPUT_DIR [--no-reuse] [render options]
  tideframe render FILE.json OUT.mp4 [--assets DIR] [--size WxH]
                   [--encoder videotoolbox|x264] [--quality N | --bitrate BPS] [--audio MUSIC]

  tideframe inspect PROJECT [--json] [Remotion options]
  tideframe compositions PROJECT [--json] [Remotion options]
  tideframe profile PROJECT [Remotion options]
  tideframe still PROJECT FRAME OUT.png [Remotion options]
  tideframe batch PROJECT NEW_DIR --engine native [--no-reuse] [--props JSON_OR_FILE]
                   [--size WxH] [--encoder videotoolbox|x264] [--quality N | --bitrate BPS]
  tideframe render PROJECT OUT.mp4 [Remotion options] [--encoder videotoolbox|x264]
                   [--quality N | --bitrate BPS] [--audio MUSIC | --audio-lufs TARGET]

PROJECT is a trusted local Remotion folder or .ts, .tsx, .js or .jsx entry.
These commands execute project code using Node and the project's dependencies.
Remotion options: --comp ID --props JSON_OR_FILE --engine auto|native|remotion
Auto retries unsupported projects with the installed project CLI and browser.
Remotion profiles are native only. Use --size WxH to scale without cropping.
FRAME starts at zero. For JSON inputs use --assets DIR.
--audio adds a local soundtrack to a silent native render and needs FFmpeg.
--audio-lufs TARGET masters embedded React audio with FFmpeg (native render only,
target from -36 to -5 LUFS). Omit it to preserve the composition's mix.
VideoToolbox defaults to quality 60 (1–100). Use --bitrate BPS for a target average
instead. Both flags require native hardware encoding. x264 uses CRF 16.
Set TIDEFRAME_WORKERS=1 to draw with a single process.
Use profile to time drawing without an encoder. Use --version to print the build version.";

fn load(path: &str) -> Result<Composition, String> {
    serde_json::from_slice(&fs::read(path).map_err(|e| format!("{path}: {e}"))?)
        .map_err(|e| format!("{path}: {e}"))
}
fn inspect(c: Composition, json: bool) -> Result<(), String> {
    Renderer::validate(&c)?;
    let spans = c.timeline()?;
    let frames = spans.last().ok_or("empty timeline")?.end;
    if json {
        let scenes: Vec<_> = c
            .scenes
            .iter()
            .zip(&spans)
            .map(|(s, span)| serde_json::json!({"kind":s.kind,"start":span.start,"end":span.end}))
            .collect();
        println!(
            "{}",
            serde_json::json!({"id":c.id,"width":c.width,"height":c.height,"fps":c.fps,
            "frames":frames,"duration":f64::from(frames)/f64::from(c.fps),"scenes":scenes})
        );
        return Ok(());
    }
    println!(
        "{} | {}x{} at {} fps | {} frames | {:.3} s",
        c.id,
        c.width,
        c.height,
        c.fps,
        frames,
        f64::from(frames) / f64::from(c.fps)
    );
    for (scene, span) in c.scenes.iter().zip(spans) {
        println!("{:>5}..{:<5} {}", span.start, span.end, scene.kind);
    }
    Ok(())
}
fn options(args: &[String], still: bool, specs: &mut [Composition]) -> Result<Options, String> {
    let mut opts = Options::default();
    for pair in args.chunks(2) {
        let key = &pair[0];
        let value = pair
            .get(1)
            .ok_or_else(|| format!("missing value for {key}"))?;
        match key.as_str() {
            "--assets" => opts.assets = value.into(),
            "--size" => {
                let (w, h) = value.split_once('x').ok_or("expected WxH")?;
                let width = w.parse().map_err(|_| "invalid width")?;
                let height = h.parse().map_err(|_| "invalid height")?;
                for comp in specs.iter_mut() {
                    comp.resize(width, height);
                }
            }
            "--encoder" if !still => {
                opts.codec = match value.as_str() {
                    "videotoolbox" => Codec::VideoToolbox,
                    "x264" => Codec::X264,
                    _ => return Err(format!("unknown encoder {value}")),
                }
            }
            "--audio" if !still => opts.audio = Some(value.into()),
            "--quality" | "--bitrate" if !still => opts.set_rate_control(key, value)?,
            _ => return Err(format!("unknown option {key}")),
        }
    }
    opts.validate_encoding()?;
    Ok(opts)
}
fn prepare(out: &Path, ext: &str) -> Result<(), String> {
    if out.extension().is_none_or(|e| e != ext) || out.is_dir() {
        return Err(format!("expected .{ext} output file"));
    }
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn run() -> Result<(), String> {
    movie::enable_workers();
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, lane] if cmd == "__draw-worker" => {
            movie::draw_worker(lane.parse().map_err(|_| "invalid worker")?)
        }
        [cmd] if cmd == "--help" || cmd == "-h" || cmd == "help" => {
            println!(
                "{HELP}\nDefault asset directory is {}.",
                tideframe::render::DEFAULT_ASSETS
            );
            Ok(())
        }
        [cmd] if cmd == "--version" || cmd == "-V" => {
            println!("tideframe {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [cmd, rest @ ..] if cmd == "demo" => demo::run(rest),
        [cmd, input, rest @ ..]
            if matches!(
                cmd.as_str(),
                "inspect" | "compositions" | "profile" | "still" | "render"
            ) && remotion::accepts(input) =>
        {
            println!("{}", remotion::run(cmd, input, rest)?);
            Ok(())
        }
        // Opt in explicitly to executing a project. A directory passed to
        // the standalone JSON batch command never evaluates JavaScript.
        [cmd, input, _, options @ ..]
            if cmd == "batch"
                && options
                    .iter()
                    .any(|s| s == "--engine" || s.starts_with("--engine=")) =>
        {
            println!("{}", remotion::run(cmd, input, &args[2..])?);
            Ok(())
        }
        [cmd, input] if cmd == "inspect" => inspect(load(input)?, false),
        [cmd, input, flag] if cmd == "inspect" && flag == "--json" => inspect(load(input)?, true),
        [cmd, input, rest @ ..] if cmd == "profile" => {
            let mut comp = load(input)?;
            let opts = options(rest, true, std::slice::from_mut(&mut comp))?;
            movie::preflight(std::slice::from_ref(&comp), &opts, [])?;
            println!("{}", movie::profile(&comp, &opts.assets)?);
            Ok(())
        }
        [cmd, input, n, out, rest @ ..] if cmd == "still" => {
            let mut comp = load(input)?;
            let opts = options(rest, true, std::slice::from_mut(&mut comp))?;
            let frame = n.parse().map_err(|_| "invalid frame")?;
            let out = Path::new(out);
            prepare(out, "png")?;
            movie::preflight(std::slice::from_ref(&comp), &opts, [out])?;
            let tmp = Scratch::new(out)?;
            Renderer::new(&comp, &opts.assets)?.still(frame, &tmp.path().join("frame.png"))?;
            tmp.install("frame.png", out)?;
            println!(
                "{}",
                serde_json::json!({"frame":frame,"width":comp.width,"height":comp.height,"format":"png"})
            );
            Ok(())
        }
        [cmd, input, out, rest @ ..] if cmd == "render" => {
            let mut comp = load(input)?;
            let opts = options(rest, false, std::slice::from_mut(&mut comp))?;
            let out = Path::new(out);
            prepare(out, "mp4")?;
            println!("{}", movie::render(&comp, out, &opts)?);
            Ok(())
        }
        [cmd, input, out, rest @ ..] if cmd == "batch" => {
            let mut specs = batch::read(Path::new(input))?;
            let reuse = rest.first().is_none_or(|s| s != "--no-reuse");
            let opts = options(if reuse { rest } else { &rest[1..] }, false, &mut specs)?;
            println!("{}", batch::render(&specs, Path::new(out), &opts, reuse)?);
            Ok(())
        }
        _ => Err(HELP.into()),
    }
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(s) => {
            eprintln!("tideframe: {s}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_video_rate_control_flags() {
        let parse = |flags: &str, still| {
            let args: Vec<_> = flags.split_whitespace().map(str::to_owned).collect();
            options(&args, still, &mut [])
        };
        for invalid in [
            "--quality",
            "--quality 0",
            "--quality 101",
            "--quality -1",
            "--quality 0.65",
            "--bitrate 0",
            "--bitrate -1",
            "--bitrate 4294967296",
            "--quality 65 --quality 65",
            "--quality 65 --bitrate 600000",
            "--bitrate 600000 --quality 65",
            "--encoder x264 --quality 65",
            "--bitrate 8000000 --encoder x264",
        ] {
            assert!(parse(invalid, false).is_err(), "{invalid}");
        }
        assert!(parse("--quality 65", true).is_err());
        assert!(parse("--bitrate 8000000", true).is_err());
        assert_eq!(parse("--quality 1", false).unwrap().quality, Some(1));
        assert_eq!(parse("--quality 100", false).unwrap().quality, Some(100));
        assert_eq!(
            parse("--bitrate 8000000", false).unwrap().bitrate,
            Some(8_000_000)
        );
        assert_eq!(parse("--encoder x264", false).unwrap().codec, Codec::X264);
    }
}
