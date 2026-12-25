//! Keep the project's own Remotion CLI in charge of its config, bundler,
//! browser and media. No global CLI, package installation or shell.
use super::{Meta, Project};
use crate::movie::Scratch;
use std::{
    collections::HashSet,
    env,
    fs::OpenOptions,
    io::{BufWriter, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::Command,
};

fn run(
    project: &Project,
    action: &str,
    options: impl FnOnce(&mut Command),
) -> Result<Vec<u8>, String> {
    // Follow the usual workspace lookup, including symlinked node_modules.
    let cli = project
        .root
        .ancestors()
        .map(|dir| dir.join("node_modules/@remotion/cli/remotion-cli.js"))
        .find(|path| path.is_file())
        .ok_or("Install the project's matching @remotion/cli to use the Remotion engine")?;

    // Keep props out of process listings and any bundled public directory.
    let scratch = Scratch::new(&env::temp_dir().join("props.json"))?;
    let path = scratch.path().join("props.json");
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| format!("Cannot create private props file: {e}"))?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer(&mut writer, &project.props)
        .map_err(|e| format!("Cannot write props: {e}"))?;
    writer
        .flush()
        .map_err(|e| format!("Cannot flush props: {e}"))?;

    let mut cmd = Command::new("node");
    cmd.current_dir(&project.root)
        .env_remove("FORCE_COLOR")
        .env("NO_COLOR", "1")
        .arg(cli)
        .arg(action)
        .arg("--props")
        .arg(path);
    options(&mut cmd);
    let result = cmd
        .output()
        .map_err(|e| format!("Cannot start Node for Remotion {action}: {e}"))?;
    if !result.status.success() {
        // Project logs can contain props, source code and environment values.
        let message = String::from_utf8_lossy(&result.stderr).to_lowercase();
        let hint = if message.contains("tsconfig.json") {
            "Check tsconfig.json in the project root"
        } else if message.contains("cannot find module") || message.contains("module not found") {
            "Check project dependencies and imports"
        } else if message.contains("chrome") || message.contains("browser") {
            "Check the project's installed Remotion browser and browser settings"
        } else if message.contains("timeout") || message.contains("timed out") {
            "Check delayed rendering, asset loading and project timeouts"
        } else {
            "Run the project's Remotion CLI directly for detailed diagnostics"
        };
        return Err(format!(
            "Remotion {action} failed ({}). {hint}",
            result.status
        ));
    }
    Ok(result.stdout)
}

// Remotion 4 prints a padded table. At fractional frame rates the FPS may
// run into the width (29.97002997002997192x96), so read dimensions from
// the right, where their 15-character column ends at the frame count.
fn parse_row(line: &str) -> Option<Meta> {
    let (columns, frames, duration) = if let Some(cols) = line.strip_suffix("Still") {
        (cols, 1, None)
    } else {
        let (row, seconds) = line.strip_suffix(" sec)")?.rsplit_once(" (")?;
        let count = row.split_whitespace().next_back()?;
        (
            row.strip_suffix(count)?,
            count.parse::<u32>().ok()?,
            Some(seconds.parse::<f64>().ok()?),
        )
    };
    let (prefix, dimensions) = columns.split_at_checked(columns.len().checked_sub(15)?)?;
    let (w, h) = dimensions.trim_end().split_once('x')?;
    let (width, height) = (w.parse::<u32>().ok()?, h.parse::<u32>().ok()?);
    let mut fields = prefix.split_whitespace();
    let id = fields.next()?.to_owned();
    let fps = if let Some(seconds) = duration {
        let rate = fields.next()?.parse::<f64>().ok()?;
        if !rate.is_finite()
            || rate <= 0.0
            || !seconds.is_finite()
            || (f64::from(frames) / rate - seconds).abs() > 0.005001
        {
            return None;
        }
        Some(rate)
    } else {
        None
    };
    if fields.next().is_some() || width == 0 || height == 0 || frames == 0 {
        return None;
    }
    Some(Meta {
        id,
        width,
        height,
        frames,
        fps,
    })
}

fn parse_list(text: &str) -> Result<Vec<Meta>, String> {
    const HEADING: &str = "The following compositions are available:";
    let mut lines = text.lines().map(str::trim);
    if !lines.any(|line| line == HEADING) {
        return Err(
            "Missing Remotion 4 composition table. Check @remotion/cli and the entry point".into(),
        );
    }
    let mut ids = HashSet::new();
    let mut items = Vec::new();
    for line in lines.filter(|line| !line.is_empty()) {
        let item = parse_row(line).ok_or("Unexpected Remotion composition table format")?;
        if !ids.insert(item.id.clone()) {
            return Err(format!("Duplicate composition ID: {}", item.id));
        }
        items.push(item);
    }
    if items.is_empty() {
        return Err("No Remotion compositions found".into());
    }
    Ok(items)
}

pub(super) fn list(project: &Project) -> Result<Vec<Meta>, String> {
    let output = run(project, "compositions", |cmd| {
        cmd.args(["--log=info", "--"]).arg(&project.entry);
    })?;
    let mut items = parse_list(&String::from_utf8_lossy(&output))?;
    if let Some(id) = &project.composition {
        items.retain(|item| item.id == *id);
        if items.is_empty() {
            return Err(format!("Unknown composition {id}"));
        }
    }
    Ok(items)
}

pub(super) fn export(
    project: &Project,
    meta: &Meta,
    frame: Option<u32>,
    output: &Path,
    scale: f64,
) -> Result<(), String> {
    let action = if frame.is_some() { "still" } else { "render" };
    run(project, action, |cmd| {
        cmd.arg("--log=error")
            .arg(format!("--width={}", meta.width))
            .arg(format!("--height={}", meta.height))
            .arg(format!("--duration={}", meta.frames))
            .arg(format!("--scale={scale}"));
        if let Some(fps) = meta.fps {
            cmd.arg(format!("--fps={fps}"));
        }
        if let Some(frame) = frame {
            cmd.arg("--image-format=png")
                .arg(format!("--frame={frame}"));
        } else {
            cmd.arg(format!("--frames=0-{}", meta.frames - 1));
            cmd.args([
                "--codec=h264",
                "--every-nth-frame=1",
                "--pixel-format=yuv420p",
                "--crf=16",
                "--x264-preset=medium",
                "--concurrency=4",
            ]);
        }
        // Preserve leading zeroes and prevent IDs starting with '-' from
        // being treated as flags by Remotion's argument parser.
        cmd.arg("--").arg(&project.entry).arg(&meta.id).arg(output);
    })?;
    if !output.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
        return Err(format!(
            "Remotion {action} did not produce the requested file"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_video_still_and_long_fractional_rate_after_progress() {
        let items = parse_list(concat!(
            "Bundling 100%\r\n\nThe following compositions are available:\n\n",
            "Motion    8       192x96         8 (1.00 sec)\n",
            "--test            192x96         Still\n",
            "01234     29.97002997002997192x96         123 (4.10 sec)\n",
        ))
        .unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(
            (items[0].id.as_str(), items[0].frames, items[0].fps),
            ("Motion", 8, Some(8.))
        );
        assert_eq!(
            (items[1].id.as_str(), items[1].frames, items[1].fps),
            ("--test", 1, None)
        );
        assert_eq!(
            (items[2].id.as_str(), items[2].width, items[2].height),
            ("01234", 192, 96)
        );
        assert_eq!(items[2].fps, Some(29.97002997002997));
    }

    #[test]
    fn rejects_unrecognised_inconsistent_or_partial_listings() {
        let row = "Motion    8       192x96         8 (1.00 sec)";
        assert!(parse_list(row).is_err());
        for extra in [
            "truncated",
            row,
            "Other     8       192x96         8 (4.00 sec)",
            "Other     NaN     192x96         8 (1.00 sec)",
        ] {
            assert!(
                parse_list(&format!(
                    "The following compositions are available:\n{row}\n{extra}"
                ))
                .is_err()
            );
        }
    }
}
