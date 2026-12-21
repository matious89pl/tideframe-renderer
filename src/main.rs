mod demo;

use std::{env, fs, path::Path, process::ExitCode};
use tideframe::{
    Composition, batch,
    movie::{self, Codec, Options, Scratch},
    render::Renderer,
};

const HELP: &str = "Tideframe · local Apple Silicon renderer
  tideframe demo [--output DIR] [--] [TITLE]
  tideframe inspect FILE.json [--json]
  tideframe profile FILE.json [--assets DIR] [--size WxH]
  tideframe still FILE.json FRAME OUT.png [--assets DIR] [--size WxH]
  tideframe batch JSON_DIR OUTPUT_DIR [--no-reuse] [render options]
  tideframe render FILE.json OUT.mp4 [--assets DIR] [--size WxH]
                   [--encoder videotoolbox|x264] [--bitrate BPS] [--audio MUSIC]

FRAME starts at zero. Set the asset root with --assets DIR.
VideoToolbox targets 8,000,000 bits/s by default. Audio is optional.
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
            "--bitrate" if !still => {
                opts.bitrate = value
                    .parse::<u32>()
                    .ok()
                    .filter(|x| *x > 0)
                    .ok_or("expected a positive bitrate")?
            }
            _ => return Err(format!("unknown option {key}")),
        }
    }
    if opts.codec == Codec::X264 && args.chunks(2).any(|p| p[0] == "--bitrate") {
        return Err("x264 uses CRF 16. --bitrate is for VideoToolbox".into());
    }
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
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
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
