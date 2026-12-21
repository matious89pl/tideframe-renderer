//! A self-contained first render, including the editable source and editor schema.
use serde_json::{Value, json};
use std::{
    env, fs, io,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};
use tideframe::{Composition, movie, render::Renderer};

const HELP: &str = "tideframe demo [--output DIR] [--] [TITLE]
Render a four-second title animation in a new clip-* folder under DIR
(default ~/Movies/Tideframe). The default title is Hello Motion.
Use 1 to 24 printable characters without *. Pass a title starting with - after --.
Print JSON with absolute paths to the CLI, editable scene, PNG preview and MP4.";

fn arguments(args: &[String]) -> Result<(Option<&str>, &str), String> {
    let (output, rest) = match args {
        [flag, dir, rest @ ..]
            if flag == "--output" && !dir.is_empty() && !dir.starts_with('-') =>
        {
            (Some(dir.as_str()), rest)
        }
        [flag, ..] if flag == "--output" => {
            return Err("expected a directory after --output".into());
        }
        _ => (None, args),
    };
    let title = match rest {
        [] => "Hello Motion",
        [flag] if flag == "--" => "Hello Motion",
        [title] if !title.starts_with('-') => title.trim(),
        [flag, title] if flag == "--" => title.trim(),
        _ => return Err(HELP.into()),
    };
    // A leading space lets escape_debug treat combining marks as part of a word.
    let printable = |c| matches!(c, '\'' | '"') || format!(" {c}").escape_debug().nth(1) == Some(c);
    if title.is_empty()
        || title.chars().count() > 24
        || title.contains('*')
        || !title.chars().all(printable)
    {
        return Err("use 1 to 24 printable characters on one line without markup (*)".into());
    }
    Ok((output, title))
}

fn directory(output: Option<&str>) -> Result<PathBuf, String> {
    let root = match output {
        Some(dir) => PathBuf::from(dir),
        None => env::home_dir()
            .ok_or("cannot locate your home directory, pass --output DIR")?
            .join("Movies/Tideframe"),
    };
    fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let root = root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", root.display()))?;
    for i in 0..100 {
        let dir = root.join(format!("clip-{}-{i}", std::process::id()));
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
    }
    Err(format!(
        "cannot reserve a new clip directory in {}",
        root.display()
    ))
}

fn composition(title: &str) -> Result<Value, String> {
    let mut scene: Value =
        serde_json::from_str(include_str!("../fixtures/studio.json")).map_err(|e| e.to_string())?;
    scene["$schema"] = "./tideframe.schema.json".into();
    let changed = "Studio title layers changed, update the demo";
    let layers = scene["scenes"][0]["layers"].as_array_mut().ok_or(changed)?;
    let second = layers.pop().ok_or(changed)?;
    let first = layers.last_mut().ok_or(changed)?;
    if first["text"] != "Tide" || second["text"] != "frame" {
        return Err(changed.into());
    }
    // Leave one em for wide letters and keep the title above the moving disc.
    let units: f64 = title
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() && !matches!(c, 'm' | 'w') {
                0.65
            } else {
                1.0
            }
        })
        .sum();
    let size = 180.min((910.0 / units) as i32);
    first["text"] = title.into();
    first["align"] = "centre".into();
    first["x"] = 540.into();
    first["y"] = 210.into();
    first["size"] = size.into();
    first["tracking"] = (f64::from(-3 * size) / 100.0).into();
    for key in first["keys"].as_array_mut().ok_or(changed)? {
        if let Some(dy) = key["dy"].as_f64() {
            key["dy"] = (dy * 0.5).into();
        }
    }
    Ok(scene)
}

fn render(dir: &Path, title: &str) -> Result<Value, String> {
    let cli = env::current_exe().map_err(|e| e.to_string())?;
    let scene = dir.join("scene.json");
    let preview = dir.join("preview.png");
    let video = dir.join("studio.mp4");
    let spec = composition(title)?;
    fs::write(
        dir.join("tideframe.schema.json"),
        include_bytes!("../schema/tideframe.schema.json"),
    )
    .map_err(|e| e.to_string())?;
    fs::write(&scene, format!("{spec:#}\n")).map_err(|e| e.to_string())?;
    let comp = super::load(scene.to_str().ok_or("expected a UTF-8 output path")?)?;
    Renderer::validate(&comp)?;
    let frames = comp.timeline()?.last().ok_or("empty timeline")?.end;
    let opts = movie::Options {
        assets: dir.to_owned(),
        ..Default::default()
    };
    movie::preflight(std::slice::from_ref(&comp), &opts, [preview.as_path()])?;
    Renderer::new(&comp, dir)?.still(60, &preview)?;
    let report = movie::render(&comp, &video, &opts)?;
    if frames != 120
        || report["frames"] != frames
        || video.metadata().map_err(|e| e.to_string())?.len() == 0
    {
        return Err("unexpected demo export".into());
    }
    // Exercise the completed movie as a video layer through the native decoder.
    let mut reel: Composition = serde_json::from_str(include_str!("../fixtures/showreel.json"))
        .map_err(|e| e.to_string())?;
    reel.resize(320, 180);
    movie::preflight(std::slice::from_ref(&reel), &opts, [])?;
    movie::profile(&reel, dir)?;
    Ok(json!({
        "width": comp.width, "height": comp.height, "frames": frames, "fps": comp.fps,
        "duration": f64::from(frames) / f64::from(comp.fps),
        "cli": cli, "scene": scene, "preview": preview, "video": video
    }))
}

pub fn run(args: &[String]) -> Result<(), String> {
    if matches!(args, [flag] if flag == "-h" || flag == "--help") {
        println!("{HELP}");
        return Ok(());
    }
    let (output, title) = arguments(args)?;
    let dir = directory(output)?;
    let result = render(&dir, title).map_err(|e| format!("{}: {e}", dir.display()))?;
    println!("{result:#}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_title_and_directory_without_interpreting_literal_options() {
        assert_eq!(arguments(&[]).unwrap(), (None, "Hello Motion"));
        let args = ["--output", "A folder", "--", " --help "].map(String::from);
        assert_eq!(arguments(&args).unwrap(), (Some("A folder"), "--help"));
        let title = "Żółć e\u{301} 🌊 \"Hi\" '\\'";
        assert_eq!(arguments(&[title.into()]).unwrap(), (None, title));
        assert!(arguments(&["🌊".repeat(24)]).is_ok());
    }

    #[test]
    fn rejects_invalid_titles_and_options() {
        for bad in [
            "--output",
            "--unknown",
            "  ",
            "a*b",
            "a\nb",
            "a\u{200b}b",
            "a\u{2028}b",
        ] {
            assert!(arguments(&[bad.into()]).is_err(), "{bad:?}");
        }
        assert!(arguments(&["🌊".repeat(25)]).is_err());
        assert!(arguments(&["--output".into(), "".into()]).is_err());
        assert!(arguments(&["one".into(), "two".into()]).is_err());
    }

    #[test]
    fn replaces_wordmark_with_one_animated_title() {
        let spec = composition("Hello Motion").unwrap();
        assert_eq!(spec["$schema"], "./tideframe.schema.json");
        let layers = spec["scenes"][0]["layers"].as_array().unwrap();
        let title = layers.last().unwrap();
        assert_eq!(title["text"], "Hello Motion");
        assert_eq!(title["size"], 102);
        assert_eq!(title["tracking"], -3.06);
        assert_eq!(title["keys"][2]["dy"], 57.5);
        assert!(
            !layers
                .iter()
                .any(|l| l["text"] == "Tide" || l["text"] == "frame")
        );
        let comp: Composition = serde_json::from_value(spec).unwrap();
        Renderer::validate(&comp).unwrap();
        assert_eq!(comp.timeline().unwrap().last().unwrap().end, 120);
    }
}
