//! Built-in keyframed layer scenes. Parsing and asset loading happen before
//! the first frame. Sampling one frame never depends on earlier drawing.
use crate::{
    Composition,
    canvas::{Canvas, Text},
};
use serde::Deserialize;
use std::path::Path;
pub const DEFAULT_ASSETS: &str = "assets";
mod layers;
mod shared;
use layers::Layers;
pub use shared::Renderer;
use shared::*;

#[derive(Clone, Copy)]
struct Theme {
    bg: u32,
    text: u32,
    accent: u32,
}
impl Theme {
    fn get(name: &str) -> Result<Self, String> {
        match name {
            "light" => Ok(Self {
                bg: 0xf6f2ec,
                text: 0x1f1a1c,
                accent: 0x2d6a4f,
            }),
            "dark" => Ok(Self {
                bg: 0x141213,
                text: 0xf3eeea,
                accent: 0x8ccb94,
            }),
            _ => Err(format!("unsupported theme {name:?}")),
        }
    }
}

type Template = Layers;

impl Layers {
    fn parse(scene: &crate::Scene) -> Result<Self, String> {
        if scene.kind != "layers" {
            return Err(format!("unknown scene {:?}, expected layers", scene.kind));
        }
        let item: Self =
            serde_json::from_value(scene.fields.clone().into()).map_err(|e| e.to_string())?;
        item.validate()?;
        Ok(item)
    }

    fn needs_inter(&self) -> bool {
        false
    }

    fn files(&self) -> Vec<String> {
        self.inputs().map(str::to_string).collect()
    }

    fn prepare(&self, c: &mut Canvas, assets: &Path, _: Theme) -> Result<(), String> {
        self.load(c, assets)
    }

    fn paint(&self, c: &mut Canvas, t: Theme, timing: SceneFrame) -> Result<(), String> {
        let [w, h] = timing.output;
        let [dw, dh] = timing.design;
        c.fill([0., 0., w, h], 0., t.bg);
        let scale = (w / dw).min(h / dh);
        c.transform((w - dw * scale) / 2., (h - dh * scale) / 2., scale, 0.);
        if dw != w || dh != h {
            c.clip([0., 0., dw, dh]);
        }
        self.draw(c, t, timing.local, timing.fps)
    }
}
