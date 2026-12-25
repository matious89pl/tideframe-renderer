//! Safe, single-owner wrapper around a top-down premultiplied BGRA bitmap.
//! The bridge never retains borrowed strings or Rust-owned pixels.
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ffi::{CString, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::NonNull,
};

#[path = "remotion/effects.rs"]
mod effects;
#[path = "remotion/filters.rs"]
mod filters;
#[path = "remotion/path.rs"]
mod path;
#[path = "remotion/projective.rs"]
mod projective;

type Handle = *mut c_void;
unsafe extern "C" {
    fn tf_canvas(w: u32, h: u32, pixels: *mut u8) -> Handle;
    fn tf_release(c: Handle);
    fn tf_pixels(c: Handle) -> *const u8;
    fn tf_font(c: Handle, path: *const c_char, weight: u32) -> bool;
    fn tf_named_font(c: Handle, name: *const c_char, key: u32) -> bool;
    fn tf_variable_face(c: Handle, key: u32, weight: u32, target: u32) -> bool;
    fn tf_tabular_face(c: Handle, key: u32, target: u32) -> bool;
    fn tf_text_offsets(
        c: Handle,
        bytes: *const u8,
        len: usize,
        size: f64,
        key: u32,
        tracking: f64,
        offsets: *mut f64,
        count: usize,
        x_height: *mut f64,
    ) -> bool;
    fn tf_text_bounds(
        c: Handle,
        bytes: *const u8,
        len: usize,
        size: f64,
        key: u32,
        tracking: f64,
        ink: u32,
        anchor: f64,
        bounds: *mut f64,
    ) -> bool;
    fn tf_clip_surface(c: Handle, bounds: *const f64);
    fn tf_font_metrics(c: Handle, size: f64, key: u32, metrics: *mut f64);
    fn tf_text(
        c: Handle,
        bytes: *const u8,
        len: usize,
        size: f64,
        weight: u32,
        tracking: f64,
        ink: u32,
        accent: u32,
        x: f64,
        baseline: f64,
        draw: bool,
    ) -> f64;
    fn tf_remove_image(c: Handle, key: *const c_char);
    fn tf_load_image(c: Handle, key: *const c_char, path: *const c_char) -> bool;
    fn tf_image_size(c: Handle, key: *const c_char, size: *mut f64) -> bool;
    fn tf_image(c: Handle, key: *const c_char, x: f64, y: f64, w: f64, h: f64, r: f64);
    fn tf_draw_frame(c: Handle, image: Handle, x: f64, y: f64, w: f64, h: f64, r: f64);
    fn tf_disc(c: Handle, key: *const c_char, rgb: u32, opacity: f64);
    fn tf_begin(c: Handle, alpha: f64);
    fn tf_end(c: Handle);
    fn tf_panel(
        c: Handle,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        r: f64,
        fill: u32,
        shadow: u32,
        alpha: f64,
    );
    fn tf_save(c: Handle);
    fn tf_restore(c: Handle);
    fn tf_transform(c: Handle, x: f64, y: f64, scale: f64, angle: f64);
    fn tf_alpha(c: Handle, alpha: f64);
    fn tf_clip(c: Handle, x: f64, y: f64, w: f64, h: f64);
    fn tf_concat(c: Handle, matrix: *const f64) -> bool;
    fn tf_rounded_clip(c: Handle, x: f64, y: f64, w: f64, h: f64, r: f64);
    fn tf_ellipse(c: Handle, x: f64, y: f64, w: f64, h: f64, rgb: u32, stroke: f64);
    fn tf_gradient(
        c: Handle,
        line: *const f64,
        rgba: *const f64,
        at: *const f64,
        count: usize,
    ) -> bool;
    fn tf_shadow(c: Handle, offset: f64, blur: f64, rgb: u32, opacity: f64);
    fn tf_rect(c: Handle, x: f64, y: f64, w: f64, h: f64, r: f64, rgb: u32, stroke: f64);
    fn tf_lines(c: Handle, points: *const f64, count: usize, width: f64, rgb: u32);
    fn tf_png(c: Handle, path: *const c_char) -> bool;
}

pub type Rect = [f64; 4];

#[derive(Clone, Copy)]
pub struct Text {
    pub size: f64,
    /// Native face key. Values 400–800 select built-in weights.
    pub face: u32,
    pub colour: u32,
    pub accent: u32,
    pub tracking: f64,
}
impl Text {
    pub fn new(size: f64, face: u32, colour: u32) -> Self {
        Self {
            size,
            face,
            colour,
            accent: colour,
            tracking: 0.,
        }
    }
    pub fn tracked(mut self, spacing: f64) -> Self {
        self.tracking = spacing;
        self
    }
    pub fn accent(mut self, colour: u32) -> Self {
        self.accent = colour;
        self
    }
    pub fn line_height(self) -> f64 {
        (self.size * 0.96875).round() + (self.size * 0.24121).round()
    }
}

#[derive(Hash, Eq, PartialEq)]
struct LineKey {
    text: String,
    width: u64,
    size: u64,
    weight: u32,
    tracking: u64,
}

pub struct Canvas {
    loaded_images: HashSet<CString>,
    // Only live local clips retain AVAssetReaders across React frames.
    clips: HashMap<PathBuf, (crate::media::Video, bool)>,
    custom_faces: HashMap<PathBuf, u32>,
    wraps: RefCell<HashMap<LineKey, Vec<String>>>,
    ptr: NonNull<c_void>,
    bytes: usize,
    opacity: f64,
}

fn path_str(path: &Path) -> Result<CString, String> {
    CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())
}

impl Canvas {
    pub(crate) fn check_size(w: u32, h: u32) -> Result<(), String> {
        if w == 0 || h == 0 || w > 8192 || h > 8192 || w as u64 * h as u64 > 33_554_432 {
            return Err(format!("invalid canvas dimensions {w}x{h}"));
        }
        Ok(())
    }
    pub fn new(w: u32, h: u32) -> Result<Self, String> {
        // SAFETY: a null pointer asks Core Graphics to own the storage.
        unsafe { Self::with_pixels(w, h, std::ptr::null_mut()) }
    }

    /// # Safety
    /// A non-null bitmap must be aligned for BGRA, have at least w*h*4
    /// readable and writable bytes, and remain mapped until this Canvas is
    /// dropped. Exclude other access while drawing and flush before sharing.
    pub(crate) unsafe fn with_pixels(w: u32, h: u32, pixels: *mut u8) -> Result<Self, String> {
        Self::check_size(w, h)?;
        let ptr =
            NonNull::new(unsafe { tf_canvas(w, h, pixels) }).ok_or("cannot allocate bitmap")?;
        Ok(Self {
            loaded_images: HashSet::new(),
            clips: HashMap::new(),
            custom_faces: HashMap::new(),
            ptr,
            bytes: w as usize * h as usize * 4,
            opacity: 1.,
            wraps: RefCell::default(),
        })
    }
    fn raw(&self) -> Handle {
        self.ptr.as_ptr()
    }
    pub fn pixels(&mut self) -> &[u8] {
        // The native bitmap owns exactly w*h*4 contiguous bytes. The exclusive
        // borrow prevents drawing, reallocating or dropping while they are read.
        unsafe { std::slice::from_raw_parts(tf_pixels(self.raw()), self.bytes) }
    }
    pub fn load_inter(&mut self, root: &Path) -> Result<(), String> {
        for weight in [400, 500, 600, 700, 800] {
            let path = root.join(format!("fonts/inter-{weight}.woff2"));
            if !unsafe { tf_font(self.raw(), path_str(&path)?.as_ptr(), weight) } {
                return Err(format!(
                    "expected Inter weight {weight} at {}",
                    path.display()
                ));
            }
        }
        Ok(())
    }
    /// Browser font aliases occupy keys 900–905, between the system weight
    /// keys and project-local fonts. Require an exact installed face.
    pub(crate) fn browser_face(&mut self, family: &str, weight: u32) -> Result<u32, String> {
        let (key, name) = match (family, weight >= 600) {
            ("system", _) => return Ok(weight),
            ("arial", false) => (900, c"ArialMT"),
            ("arial", true) => (901, c"Arial-BoldMT"),
            ("times", false) => (902, c"TimesNewRomanPSMT"),
            ("times", true) => (903, c"TimesNewRomanPS-BoldMT"),
            ("courier", false) => (904, c"CourierNewPSMT"),
            ("courier", true) => (905, c"CourierNewPS-BoldMT"),
            _ => return Err("unsupported font family".into()),
        };
        if unsafe { tf_named_font(self.raw(), name.as_ptr(), key) } {
            Ok(key)
        } else {
            Err(format!("missing local font {family}"))
        }
    }

    /// Keep a face local to this canvas. The cache key also distinguishes
    /// Core Text lines and wrapping for otherwise identical strings.
    pub(crate) fn load_face(&mut self, path: &Path) -> Result<u32, String> {
        if let Some(key) = self.custom_faces.get(path) {
            return Ok(*key);
        }
        let key = 1000 + self.custom_faces.len() as u32;
        if key >= 1 << 20 {
            return Err("too many custom font faces".into());
        }
        if !unsafe { tf_font(self.raw(), path_str(path)?.as_ptr(), key) } {
            return Err(format!("cannot load font {}", path.display()));
        }
        self.custom_faces.insert(path.to_owned(), key);
        Ok(key)
    }

    #[cfg(test)]
    pub(crate) fn active_image_count(&self) -> usize {
        self.loaded_images.len()
    }

    /// On a scene boundary, mark all file-backed images referenced by the new
    /// scene set. Keep shared ones and evict images exclusive to retired scenes.
    pub(crate) fn update_images(
        &mut self,
        load: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let old = std::mem::take(&mut self.loaded_images);
        let result = load(self);
        self.clips.retain(|_, (_, active)| std::mem::take(active));
        for id in old.difference(&self.loaded_images) {
            unsafe {
                tf_remove_image(self.raw(), id.as_ptr());
            }
        }
        result
    }

    pub fn load(&mut self, key: &str, path: &Path) -> Result<(), String> {
        let id = CString::new(key).map_err(|e| e.to_string())?;
        if unsafe { tf_load_image(self.raw(), id.as_ptr(), path_str(path)?.as_ptr()) } {
            self.loaded_images.insert(id);
            Ok(())
        } else {
            Err(format!("cannot load image {}", path.display()))
        }
    }
    pub fn png(&mut self, path: &Path) -> Result<(), String> {
        if unsafe { tf_png(self.raw(), path_str(path)?.as_ptr()) } {
            Ok(())
        } else {
            Err(format!("cannot save {}", path.display()))
        }
    }
    pub fn disc(&mut self, key: &str, rgb: u32, alpha: f64) {
        if let Ok(id) = CString::new(key) {
            unsafe { tf_disc(self.raw(), id.as_ptr(), rgb, alpha) }
        }
    }
    pub fn image(&mut self, key: &str, [x, y, w, h]: Rect, r: f64) {
        if let Ok(id) = CString::new(key) {
            unsafe { tf_image(self.raw(), id.as_ptr(), x, y, w, h, r) }
        }
    }
    pub(crate) fn image_size(&self, key: &str) -> Result<[f64; 2], String> {
        let id = CString::new(key).map_err(|e| e.to_string())?;
        let mut size = [0.; 2];
        if unsafe { tf_image_size(self.raw(), id.as_ptr(), size.as_mut_ptr()) } {
            Ok(size)
        } else {
            Err("missing image dimensions".into())
        }
    }
    pub(crate) fn sample_clip(
        &mut self,
        path: &Path,
        seconds: f64,
    ) -> Result<crate::media::Frame, String> {
        use std::collections::hash_map::Entry;
        let (source, active) = match self.clips.entry(path.to_owned()) {
            Entry::Occupied(slot) => slot.into_mut(),
            Entry::Vacant(slot) => slot.insert((crate::media::Video::open(path)?, false)),
        };
        if !seconds.is_finite() || seconds < 0. || seconds >= source.duration() {
            return Err("OffthreadVideo time outside local video track".into());
        }
        *active = true;
        source.frame(seconds)
    }
    pub(crate) fn video_frame(&mut self, frame: &crate::media::Frame, [x, y, w, h]: Rect, r: f64) {
        // The frame owns its CGImage until the synchronous draw returns.
        unsafe { tf_draw_frame(self.raw(), frame.as_ptr(), x, y, w, h, r) }
    }
    /// Blend the composited group as a single image. Use for scene fades;
    /// per-primitive alpha would let the outgoing scene bleed through text.
    pub fn layer(
        &mut self,
        alpha: f64,
        draw: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        if alpha <= 0. {
            return Ok(());
        }
        if alpha >= 1. {
            return self.group(draw);
        }
        self.masked_layer(alpha, draw)
    }
    pub fn group<T>(&mut self, draw: impl FnOnce(&mut Self) -> T) -> T {
        let opacity = self.opacity;
        unsafe { tf_save(self.raw()) }
        let result = draw(self);
        unsafe { tf_restore(self.raw()) }
        self.opacity = opacity;
        result
    }
    pub fn alpha(&mut self, value: f64) {
        self.opacity *= value.clamp(0., 1.);
        unsafe { tf_alpha(self.raw(), self.opacity) }
    }
    pub fn transform(&mut self, x: f64, y: f64, scale: f64, angle: f64) {
        unsafe { tf_transform(self.raw(), x, y, scale, angle) }
    }
    pub fn zoom(&mut self, x: f64, y: f64, scale: f64) {
        self.transform(x * (1. - scale), y * (1. - scale), scale, 0.)
    }
    pub fn clip(&mut self, [x, y, w, h]: Rect) {
        unsafe { tf_clip(self.raw(), x, y, w, h) }
    }
    pub(crate) fn concat(&mut self, matrix: [f64; 6]) -> bool {
        unsafe { tf_concat(self.raw(), matrix.as_ptr()) }
    }
    pub(crate) fn rounded_clip(&mut self, [x, y, w, h, r]: [f64; 5]) {
        if r > 0. {
            unsafe { tf_rounded_clip(self.raw(), x, y, w, h, r) }
        } else {
            self.clip([x, y, w, h])
        }
    }
    pub(crate) fn ellipse(&mut self, [x, y, w, h]: Rect, rgb: u32, stroke: f64) {
        unsafe { tf_ellipse(self.raw(), x, y, w, h, rgb, stroke) }
    }
    pub(crate) fn gradient(&mut self, line: [f64; 4], stops: &[(f64, u32)]) -> Result<(), String> {
        if !(2..=16).contains(&stops.len()) || line.iter().any(|v| !v.is_finite() || v.abs() > 2e6)
        {
            return Err("invalid gradient geometry".into());
        }
        let mut rgba = [[0.; 4]; 16];
        let mut at = [0.; 16];
        for (i, &(location, rgb)) in stops.iter().enumerate() {
            if !(0. ..=1.).contains(&location) || (i > 0 && location <= at[i - 1]) {
                return Err("invalid gradient stop".into());
            }
            let channel = |shift: u32| f64::from((rgb >> shift) & 255) / 255.;
            rgba[i] = [channel(16), channel(8), channel(0), 1.];
            at[i] = location;
        }
        // SAFETY: each stop has four contiguous double components and one
        // location. Core Graphics uses the arrays only during this call.
        if unsafe {
            tf_gradient(
                self.raw(),
                line.as_ptr(),
                rgba.as_flattened().as_ptr(),
                at.as_ptr(),
                stops.len(),
            )
        } {
            Ok(())
        } else {
            Err("cannot create linear gradient".into())
        }
    }
    pub fn panel(&mut self, [x, y, w, h]: Rect, r: f64, fill: u32, shadow: u32, opacity: f64) {
        unsafe { tf_panel(self.raw(), x, y, w, h, r, fill, shadow, opacity) }
    }
    pub fn shadow(&mut self, y: f64, blur: f64, rgb: u32, opacity: f64) {
        unsafe { tf_shadow(self.raw(), y, blur, rgb, opacity) }
    }
    pub fn fill(&mut self, [x, y, w, h]: Rect, r: f64, rgb: u32) {
        if w > 0. && h > 0. {
            unsafe { tf_rect(self.raw(), x, y, w, h, r, rgb, 0.) }
        }
    }
    pub fn stroke(&mut self, [x, y, w, h]: Rect, r: f64, rgb: u32, width: f64) {
        if w > 0. && h > 0. {
            unsafe { tf_rect(self.raw(), x, y, w, h, r, rgb, width) }
        }
    }
    pub fn line(&mut self, points: &[[f64; 2]], width: f64, rgb: u32) {
        if points.len() > 1 {
            unsafe { tf_lines(self.raw(), points.as_ptr().cast(), points.len(), width, rgb) }
        }
    }
    pub(crate) fn wrapped(
        &self,
        text: &str,
        style: Text,
        width: f64,
        layout: impl FnOnce() -> Vec<String>,
    ) -> Vec<String> {
        let key = LineKey {
            text: text.to_owned(),
            width: width.to_bits(),
            size: style.size.to_bits(),
            weight: style.face,
            tracking: style.tracking.to_bits(),
        };
        let mut cache = self.wraps.borrow_mut();
        if cache.len() >= 256 {
            cache.clear()
        }
        cache.entry(key).or_insert_with(layout).clone()
    }
    pub(crate) fn cached_face(&self, path: &Path) -> Option<u32> {
        self.custom_faces.get(path).copied()
    }
    pub(crate) fn text_bounds(&self, text: &str, t: Text, anchor: f64) -> Option<Rect> {
        let mut r = [0.; 4];
        let found = unsafe {
            tf_text_bounds(
                self.raw(),
                text.as_ptr(),
                text.len(),
                t.size,
                t.face,
                t.tracking,
                t.colour,
                anchor,
                r.as_mut_ptr(),
            )
        };
        found.then_some(r)
    }
    pub(crate) fn clip_surface(&mut self, bounds: Rect) {
        if bounds.iter().all(|v| v.is_finite() && v.abs() < 1e7) {
            unsafe { tf_clip_surface(self.raw(), bounds.as_ptr()) }
        }
    }
    pub(crate) fn variable_face(&mut self, key: u32, weight: u32) -> Result<u32, String> {
        // Base face in bits 0..20, wght in 20..30. Leave bit 31 for tabular figures.
        let variant = key | (weight << 20);
        if (1..=1000).contains(&weight)
            && key < 1 << 20
            && unsafe { tf_variable_face(self.raw(), key, weight, variant) }
        {
            Ok(variant)
        } else {
            Err("unsupported variable font weight".into())
        }
    }
    pub(crate) fn tabular_face(&mut self, key: u32) -> Result<u32, String> {
        let variant = key | (1 << 31);
        if unsafe { tf_tabular_face(self.raw(), key, variant) } {
            Ok(variant)
        } else {
            Err("tabular figures require a local or named face".into())
        }
    }
    pub(crate) fn font_metrics(&self, t: Text) -> [f64; 3] {
        let mut metrics = [0.; 3];
        unsafe { tf_font_metrics(self.raw(), t.size, t.face, metrics.as_mut_ptr()) };
        metrics.map(f64::round)
    }
    pub(crate) fn text_offsets(&self, text: &str, t: Text) -> Result<(Vec<f64>, f64), String> {
        let mut offsets = vec![0.; text.encode_utf16().count() + 1];
        let mut x_height = 0.;
        let measured = unsafe {
            tf_text_offsets(
                self.raw(),
                text.as_ptr(),
                text.len(),
                t.size,
                t.face,
                t.tracking,
                offsets.as_mut_ptr(),
                offsets.len(),
                &mut x_height,
            )
        };
        if !measured {
            return Err("cannot measure text offsets".into());
        }
        Ok((offsets, x_height))
    }
    pub fn measure(&self, text: &str, t: Text) -> f64 {
        unsafe {
            tf_text(
                self.raw(),
                text.as_ptr(),
                text.len(),
                t.size,
                t.face,
                t.tracking,
                t.colour,
                t.accent,
                0.,
                0.,
                false,
            )
        }
    }
    /// y is the centre of the line box, independent of leading.
    pub fn text(&mut self, text: &str, t: Text, x: f64, y: f64) {
        let baseline =
            (y + ((t.size * 0.96875).round() - (t.size * 0.24121).round()) * 0.5).round();
        self.text_baseline(text, t, x, baseline)
    }
    pub(crate) fn text_baseline(&mut self, text: &str, t: Text, x: f64, baseline: f64) {
        unsafe {
            tf_text(
                self.raw(),
                text.as_ptr(),
                text.len(),
                t.size,
                t.face,
                t.tracking,
                t.colour,
                t.accent,
                x,
                baseline,
                true,
            );
        }
    }
    pub fn centred(&mut self, text: &str, t: Text, x: f64, y: f64) {
        self.text(text, t, x - self.measure(text, t) * 0.5, y)
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe { tf_release(self.raw()) }
    }
}
