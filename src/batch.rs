//! Reuse a compressed tail within one batch. Each group holds exactly one
//! renderer, hence the same asset directory, engine and options.
//! No cache entry survives the process or requires freshness heuristics.
use crate::{
    Composition,
    movie::{self, Codec, Options, Scratch},
    render::Renderer,
};
use serde_json::{Value, json};
use std::{collections::HashSet, fs, path::Path, process::Command, time::Instant};

pub fn read(dir: &Path) -> Result<Vec<Composition>, String> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|ext| ext == "json") && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
        })
        .collect()
}

fn compatible(a: &Composition, b: &Composition) -> bool {
    a.scenes.len() > 1
        && b.scenes.len() == a.scenes.len()
        && a.scenes[0].kind == b.scenes[0].kind
        && a.scenes[0].duration == b.scenes[0].duration
        && a.design_size() == b.design_size()
        && a.width == b.width
        && a.height == b.height
        && a.fps == b.fps
        && a.theme == b.theme
        && a.transition_frames == b.transition_frames
        && a.scenes[1..] == b.scenes[1..]
}

fn groups(specs: &[Composition], reuse: bool) -> Result<Vec<Vec<&Composition>>, String> {
    if specs.is_empty() {
        return Err("no JSON files to render".into());
    }
    let mut names = HashSet::new();
    let mut groups: Vec<Vec<&Composition>> = Vec::new();
    for comp in specs {
        let id = &comp.id;
        if id.is_empty()
            || id.len() > 251
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            || !names.insert(id.to_ascii_lowercase())
        {
            return Err(format!("invalid or duplicate output id {id:?}"));
        }
        if !comp.width.is_multiple_of(2) || !comp.height.is_multiple_of(2) {
            return Err(format!("{id}: 4:2:0 video requires even dimensions"));
        }
        Renderer::validate(comp).map_err(|e| format!("{id}: {e}"))?;
        if reuse && let Some(group) = groups.iter_mut().find(|g| compatible(g[0], comp)) {
            group.push(comp)
        } else {
            groups.push(vec![comp])
        }
    }
    Ok(groups)
}

pub fn render(
    specs: &[Composition],
    dir: &Path,
    opts: &Options,
    reuse: bool,
) -> Result<Value, String> {
    let start = Instant::now();
    let groups = groups(
        specs,
        reuse && opts.codec == Codec::VideoToolbox && opts.audio.is_none(),
    )?;
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let output = |c: &Composition| dir.join(format!("{}.mp4", c.id));
    let files: Vec<_> = specs.iter().map(output).collect();
    movie::preflight(specs, opts, files.iter().map(|p| p.as_path()))?;
    if (opts.codec == Codec::X264 || opts.audio.is_some())
        && !Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        return Err("this batch needs FFmpeg for audio or x264".into());
    }
    let mut total = 0u64;
    let mut reused = 0u64;
    let mut reports = Vec::new();
    for group in groups {
        let first = group[0];
        let spans = first.timeline()?;
        let frames = spans.last().unwrap().end;
        total += frames as u64 * group.len() as u64;
        let split = spans[0].end;
        if group.len() == 1 || split == frames {
            for comp in group {
                eprintln!("Rendering {}", comp.id);
                let stats = movie::render_checked(comp, &output(comp), opts)
                    .map_err(|e| format!("{}: {e}", comp.id))?;
                reports.push(json!({"id":comp.id,"movie":stats}));
            }
            continue;
        }
        let tmp = Scratch::new(&output(first))?;
        let tail_path = tmp.path().join("tail.mp4");
        let mut renderer = Renderer::new(first, &opts.assets)?;
        // Split AFTER every frame containing any part of the opening. The
        // next scene keeps its original local time and camera drift.
        let tail = movie::encode(first, &mut renderer, split..frames, &tail_path, opts, None)?;
        reused += (frames - split) as u64 * (group.len() - 1) as u64;
        let mut hooks = vec![];
        for (i, comp) in group.into_iter().enumerate() {
            eprintln!("Rendering {} with shared frames {split}..{frames}", comp.id);
            if i != 0 {
                renderer.set_opening(&comp.scenes[0])?;
            }
            let stats = movie::encode(
                comp,
                &mut renderer,
                0..split,
                &output(comp),
                opts,
                Some((&tail_path, frames - split)),
            )
            .map_err(|e| format!("{}: {e}", comp.id))?;
            hooks.push(json!({"id":comp.id,"opening":stats}));
        }
        reports.push(json!({"tail":tail,"variants":hooks}));
    }
    Ok(
        json!({"movies":specs.len(),"output_frames":total,"rendered_frames":total-reused,"reused_frames":reused,"wall_ms":start.elapsed().as_secs_f64()*1000.,"groups":reports}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cut(id: &str) -> Composition {
        let mut c: Composition =
            serde_json::from_str(include_str!("../fixtures/studio.json")).unwrap();
        for _ in 0..2 {
            c.scenes.push(crate::Scene {
                kind: "layers".into(),
                duration: 1.,
                fields: c.scenes[0].fields.clone(),
            });
        }
        c.id = id.to_owned();
        c
    }
    #[test]
    fn group_only_matching_render_inputs() {
        let a = cut("a");
        let mut b = cut("b");
        b.scenes[0].fields["layers"][0]["colour"] = json!("#110000");
        assert!(compatible(&a, &b));
        b.scenes[0].duration += 0.1;
        assert!(!compatible(&a, &b));
        b.scenes[0].duration = a.scenes[0].duration;
        b.theme = "dark".into();
        assert!(!compatible(&a, &b));
        b.theme = a.theme.clone();
        b.scenes[2].fields["layers"][0]["colour"] = json!("#001100");
        assert!(!compatible(&a, &b));
        assert_eq!(groups(&[a, b], true).unwrap().len(), 2);
    }
    #[test]
    fn preflight_dimensions_before_any_export() {
        let mut b = cut("b");
        b.resize(321, 480);
        assert!(groups(&[cut("a"), b], true).is_err());
        let mut b = cut("b");
        b.resize(40000, 40000);
        assert!(groups(&[cut("a"), b], true).is_err());
        let mut b = cut("b");
        b.width = 540;
        b.resize(1080, 1080);
        assert!(!compatible(&cut("a"), &b));
    }

    #[test]
    fn reject_unsafe_output_paths_and_collisions() {
        assert!(groups(&[cut("../bad")], false).is_err());
        assert!(groups(&[cut("Main"), cut("main")], true).is_err());
        assert!(groups(&[], false).is_err());
    }
}
