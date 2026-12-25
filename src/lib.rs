//! Frame scheduling for local video compositions. Frame ranges are half-open.
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Composition {
    pub id: String,
    pub width: u32,
    pub height: u32,
    #[serde(skip)]
    authored: Option<[u32; 2]>,
    pub fps: u32,
    pub transition_frames: u32,
    pub theme: String,
    pub scenes: Vec<Scene>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct Scene {
    pub kind: String,
    pub duration: f64,
    // Preserve template-specific data for the rendering stages.
    #[serde(flatten)]
    pub fields: serde_json::Map<String, serde_json::Value>,
}

impl Composition {
    /// Change export resolution without changing the layer coordinate system.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.authored.get_or_insert([self.width, self.height]);
        self.width = width;
        self.height = height;
    }
    pub fn design_size(&self) -> [u32; 2] {
        self.authored.unwrap_or([self.width, self.height])
    }

    /// Round each scene separately, matching Remotion's positive Math.round.
    pub fn timeline(&self) -> Result<Vec<Range<u32>>, String> {
        if self.design_size().contains(&0)
            || self.width == 0
            || self.height == 0
            || self.fps == 0
            || self.scenes.is_empty()
        {
            return Err("expected positive dimensions, fps and at least one scene".into());
        }
        let mut spans = Vec::with_capacity(self.scenes.len());
        let mut start = 0u32;
        for (index, scene) in self.scenes.iter().enumerate() {
            let count = (scene.duration * f64::from(self.fps)).round();
            if !(1.0..=f64::from(u32::MAX)).contains(&count) {
                return Err(format!("invalid duration at scene {index}"));
            }
            let frames = count as u32;
            let has_next = index + 1 < self.scenes.len();
            let overlaps = u64::from(index > 0) + u64::from(has_next);
            if u64::from(frames) < overlaps * u64::from(self.transition_frames) {
                return Err(format!("transitions exceed duration at scene {index}"));
            }
            let end = start.checked_add(frames).ok_or("timeline too long")?;
            spans.push(start..end);
            if has_next {
                start = end - self.transition_frames;
            }
        }
        Ok(spans)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Composition {
        let mut c: Composition =
            serde_json::from_str(include_str!("../fixtures/studio.json")).unwrap();
        c.transition_frames = 9;
        let layer = c.scenes[0].fields.clone();
        c.scenes = [3., 5.6, 3.6, 3.5]
            .map(|duration| Scene {
                kind: "layers".into(),
                duration,
                fields: layer.clone(),
            })
            .into();
        c
    }

    #[test]
    fn schedules_three_overlaps() {
        let c = example();

        assert_eq!(c.timeline().unwrap(), [0..90, 81..249, 240..348, 339..444]);
    }

    #[test]
    fn single_scene_rounds_without_transition() {
        let mut c = example();
        c.scenes.truncate(1);
        c.scenes[0].duration = 0.25;
        assert_eq!(c.timeline().unwrap().first(), Some(&(0..8)));
    }

    #[test]
    fn prevents_overlapping_fades() {
        let mut c = example();
        c.scenes[1].duration = 0.5;
        assert!(c.timeline().is_err());
    }

    #[test]
    fn rejects_empty_or_invalid_timing() {
        let mut c = example();
        c.scenes[0].duration = -1.0;
        assert!(c.timeline().is_err());
        c.scenes.clear();
        assert!(c.timeline().is_err());
    }
}

pub mod canvas;
pub mod encoder;
mod media;
pub mod movie;
mod movie_draw;
mod movie_software;
pub mod remotion;
pub mod render;

pub mod batch;
