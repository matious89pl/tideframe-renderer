//! Measure each distinct run on the same canvas and face that will paint it.
//! The evaluator can then size a line, shrink a flex item, or wrap a paragraph
//! without a font parser in Node or a browser to inspect the DOM.
use super::draw::asset;
use crate::canvas::{Canvas, Text};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Font {
    pub family: String,
    pub src: Option<String>,
    fontsource: Option<String>,
    pub weight: u32,
    pub size: f64,
    pub tracking: f64,
    #[serde(default)]
    pub tabular: bool,
}

// Unlike staticFile(), package fonts live outside public/. Only allow the
// canonical Latin files the project loader resolves from an installed package.
fn fontsource_face(canvas: &mut Canvas, source: &str) -> Result<u32, String> {
    let error = "invalid local Fontsource face";
    let path = Path::new(source);
    let (slug, file) = source
        .rsplit_once("/node_modules/@fontsource-variable/")
        .and_then(|(_, name)| name.split_once("/files/"))
        .ok_or(error)?;
    if slug.is_empty()
        || !slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || !matches!(
            file.strip_prefix(slug),
            Some("-latin-wght-normal.woff2" | "-latin-opsz-normal.woff2")
        )
    {
        return Err(error.into());
    }
    if let Some(key) = canvas.cached_face(path) {
        return Ok(key);
    }
    if path.canonicalize().as_deref().ok() != Some(path) || !path.is_file() {
        return Err(error.into());
    }
    canvas.load_face(path).map_err(|_| error.into())
}

impl Font {
    pub(super) fn style(
        &self,
        canvas: &mut Canvas,
        public: &Path,
        colour: u32,
    ) -> Result<Text, String> {
        if !(1. ..=8192.).contains(&self.size)
            || (self.fontsource.is_none() && !matches!(self.weight, 400 | 500 | 600 | 700 | 800))
            || (self.fontsource.is_some() && self.src.is_some())
            || self.tracking.abs() > 1e6
        {
            return Err("unsupported text geometry".into());
        }
        let mut face = if let Some(source) = &self.fontsource {
            let base = fontsource_face(canvas, source)?;
            canvas.variable_face(base, self.weight)?
        } else if let Some(src) = &self.src {
            if let Some(key) = canvas.cached_face(&public.join(src)) {
                key
            } else {
                let path = asset(public, src)?;
                canvas
                    .load_face(&path)
                    .map_err(|_| format!("cannot load font {src}"))?
            }
        } else {
            canvas.browser_face(&self.family, self.weight)?
        };
        if self.tabular {
            face = canvas.tabular_face(face)?;
        }
        Ok(Text::new(self.size, face, colour).tracked(self.tracking))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    font: Font,
    strings: Vec<String>,
    #[serde(default)]
    ranges: bool,
}

#[derive(Serialize)]
pub(super) struct Metrics {
    vertical: [f64; 3],
    widths: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    offsets: Option<Vec<f64>>,
    #[serde(rename = "xHeight", skip_serializing_if = "Option::is_none")]
    x_height: Option<f64>,
}
impl Query {
    pub(super) fn measure(&self, canvas: &mut Canvas, public: &Path) -> Result<Metrics, String> {
        let style = self.font.style(canvas, public, 0)?;
        if self.strings.len() > 16384
            || self
                .strings
                .iter()
                .any(|s| s.contains('\x1f') || s.len() > 65536)
        {
            return Err("unsupported text run".into());
        }
        let (offsets, x_height) = if self.ranges {
            let [text] = self.strings.as_slice() else {
                return Err("range metrics need one string".into());
            };
            if text.len() > 4096 {
                return Err("text range too long".into());
            }
            let (offsets, x_height) = canvas.text_offsets(text, style)?;
            (Some(offsets), Some(x_height))
        } else {
            (None, None)
        };
        Ok(Metrics {
            offsets,
            x_height,
            vertical: canvas.font_metrics(style),
            widths: self
                .strings
                .iter()
                .map(|s| canvas.measure(s, style))
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn range_metrics_use_utf16_and_end_at_the_shaped_width() {
        let mut canvas = Canvas::new(1, 1).unwrap();
        let mut query: Query = serde_json::from_value(json!({
            "font": {"family":"system", "size":48, "weight":400, "tracking":-0.5},
            "strings": ["AV🙂x"],
            "ranges": true,
        }))
        .unwrap();
        let metrics = query.measure(&mut canvas, Path::new(".")).unwrap();
        let offsets = metrics.offsets.unwrap();
        assert_eq!(offsets.len(), 6);
        assert_eq!(offsets[0], 0.);
        assert!((offsets[5] - metrics.widths[0]).abs() < 0.001);
        assert!(metrics.x_height.unwrap() > 0.);
        query.strings.push("second".to_owned());
        assert!(query.measure(&mut canvas, Path::new(".")).is_err());
        query.ranges = false;
        let metrics = query.measure(&mut canvas, Path::new(".")).unwrap();
        assert_eq!(metrics.widths.len(), 2);
        assert!(metrics.offsets.is_none());
    }

    #[test]
    fn variable_weights_require_an_installed_fontsource_face() {
        let mut canvas = Canvas::new(1, 1).unwrap();
        let mut font: Font = serde_json::from_value(json!({
            "family":"system", "size":48, "weight":520, "tracking":0,
        }))
        .unwrap();
        assert!(font.style(&mut canvas, Path::new("."), 0).is_err());
        for source in [
            "/fonts/variable.woff2",
            "/node_modules/@fontsource-variable/a/files/b-latin-opsz-normal.woff2",
            "/node_modules/@fontsource-variable/../files/a-latin-wght-normal.woff2",
        ] {
            font.fontsource = Some(source.into());
            assert!(font.style(&mut canvas, Path::new("."), 0).is_err());
        }
    }
}
