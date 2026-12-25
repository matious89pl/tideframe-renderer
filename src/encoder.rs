//! Offline, hardware-only H.264. The destination is replaced atomically once
//! every sample has been written. Dropping an unfinished encoder cancels it.

use std::{
    ffi::{CString, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::NonNull,
};

unsafe extern "C" {
    fn tf_encoder_open(
        path: *const c_char,
        width: i32,
        height: i32,
        fps: i32,
        bitrate: u32,
        quality: f64,
        error: *mut u8,
        capacity: usize,
    ) -> *mut c_void;
    fn tf_encoder_push(
        ctx: *mut c_void,
        pixels: *const u8,
        error: *mut u8,
        capacity: usize,
    ) -> bool;
    fn tf_encoder_finish(
        ctx: *mut c_void,
        tail: *const c_char,
        frames: u32,
        encode: *mut f64,
        mux: *mut f64,
        copy: *mut f64,
        drain: *mut f64,
        error: *mut u8,
        capacity: usize,
    ) -> bool;
    fn tf_encoder_release(ctx: *mut c_void);
}

pub struct Encoder {
    ctx: NonNull<c_void>,
    bytes: usize,
    failed: bool,
}

/// Hardware H.264 accepts one target at a time. The same normalized values
/// feed both VideoToolbox and the export report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RateControl {
    Bitrate(u32),
    Quality(u8),
}

impl RateControl {
    pub(crate) fn validate(self) -> Result<(), String> {
        match self {
            Self::Bitrate(0) => Err("expected a positive bitrate".into()),
            Self::Quality(q) if !(1..=100).contains(&q) => {
                Err("expected an integer quality from 1 to 100".into())
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn targets(self) -> (Option<u32>, Option<f64>) {
        match self {
            Self::Bitrate(bps) => (Some(bps), None),
            Self::Quality(q) => (None, Some(f64::from(q) / 100.0)),
        }
    }
}

/// Producer-thread timings. Asynchronous codec work overlaps drawing and
/// muxing. The copy and drain counters are subsets of encode_ms.
#[derive(Debug, Default)]
pub struct Stats {
    /// Codec setup, BGRA copies, frame submission, backpressure and final drain.
    pub encode_ms: f64,
    /// Writer setup, sample appends, MP4 finalization and atomic rename.
    pub mux_ms: f64,
    /// Copying pixels to the pool, excluding buffer allocation and locks.
    pub copy_ms: f64,
    /// Waiting for compression and draining the sample queue, excluding muxing.
    pub drain_ms: f64,
}

fn diagnostic(error: &[u8]) -> String {
    let n = error.iter().position(|&b| b == 0).unwrap_or(error.len());
    String::from_utf8_lossy(&error[..n]).into_owned()
}

impl Encoder {
    /// Width and height must be even. Bitrate is the target in bits per second.
    pub fn new(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
    ) -> Result<Self, String> {
        Self::with_rate(path, width, height, fps, RateControl::Bitrate(bitrate))
    }

    pub(crate) fn with_rate(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        rate: RateControl,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err("H.264 requires positive even dimensions for 4:2:0".into());
        }
        if width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err("video dimensions too large".into());
        }
        if fps == 0 || fps > i32::MAX as u32 {
            return Err("invalid H.264 frame rate".into());
        }
        rate.validate()?;
        let (bitrate, quality) = rate.targets();
        if path.file_name().is_none() || path.is_dir() {
            return Err(format!("expected MP4 file path: {}", path.display()));
        }
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let mut error = [0; 1024];
        // SAFETY: All borrowed pointers remain valid for this call. On success
        // the Objective-C bridge transfers one retained reference to us.
        let ctx = unsafe {
            tf_encoder_open(
                path.as_ptr(),
                width as i32,
                height as i32,
                fps as i32,
                bitrate.unwrap_or_default(),
                quality.unwrap_or_default(),
                error.as_mut_ptr(),
                error.len(),
            )
        };
        Ok(Self {
            ctx: NonNull::new(ctx).ok_or_else(|| diagnostic(&error))?,
            bytes: width as usize * height as usize * 4,
            failed: false,
        })
    }

    /// Submit one opaque, tightly packed BGRA frame, top row first.
    pub fn push(&mut self, data: &[u8]) -> Result<(), String> {
        if self.failed {
            return Err("encoder already failed".into());
        }
        if data.len() != self.bytes {
            self.failed = true;
            return Err(format!(
                "expected {} bytes of BGRA data, got {}",
                self.bytes,
                data.len()
            ));
        }
        let mut error = [0; 1024];
        // SAFETY: The native method copies exactly width * height * 4 bytes
        // into a pool buffer before returning and never retains the slice.
        self.failed = !unsafe {
            tf_encoder_push(
                self.ctx.as_ptr(),
                data.as_ptr(),
                error.as_mut_ptr(),
                error.len(),
            )
        };
        if self.failed {
            Err(diagnostic(&error))
        } else {
            Ok(())
        }
    }

    pub fn finish(self) -> Result<Stats, String> {
        self.finish_with_tail(None)
    }

    /// Append the already encoded remainder of a matching batch composition
    /// after every original frame has been written, without re-encoding.
    pub(crate) fn finish_with_tail(self, tail: Option<(&Path, u32)>) -> Result<Stats, String> {
        if self.failed {
            return Err("cannot finalize a failed encoder".into());
        }
        let frames = tail.map_or(0, |(_, n)| n);
        let path = tail
            .map(|(p, _)| CString::new(p.as_os_str().as_bytes()))
            .transpose()
            .map_err(|e| e.to_string())?;
        let mut stats = Stats::default();
        let mut error = [0; 1024];
        // SAFETY: The session is uniquely owned until Drop, and the result
        // buffers outlive this synchronous call.
        if unsafe {
            tf_encoder_finish(
                self.ctx.as_ptr(),
                path.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
                frames,
                &mut stats.encode_ms,
                &mut stats.mux_ms,
                &mut stats.copy_ms,
                &mut stats.drain_ms,
                error.as_mut_ptr(),
                error.len(),
            )
        } {
            Ok(stats)
        } else {
            Err(diagnostic(&error))
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: This is the unique reference obtained by tf_encoder_open.
        unsafe { tf_encoder_release(self.ctx.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_encoding_settings_before_opening_a_session() {
        let path = Path::new("build/invalid.mp4");
        for (w, h, fps, bitrate) in [
            (0, 100, 30, 500_000),
            (101, 100, 30, 500_000),
            (100, 101, 30, 500_000),
            (100, 100, 0, 500_000),
            (100, 100, 30, 0),
        ] {
            assert!(Encoder::new(path, w, h, fps, bitrate).is_err());
        }
    }

    #[test]
    #[ignore = "requires hardware H.264 and ffprobe"]
    fn writes_exact_frame_count_and_preserves_output_on_failure() {
        use std::{fs, process::Command};

        fs::create_dir_all("build").unwrap();
        let dir = Path::new("build").join(format!("encoder-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("movie.mp4");
        let open = || Encoder::new(&path, 320, 240, 24, 1_000_000).unwrap();
        let frame = [15, 10, 230, 255].repeat(320 * 240);
        fs::write(&path, b"existing").unwrap();

        assert!(open().finish().is_err());
        let mut interrupted = open();
        for _ in 0..12 {
            interrupted.push(&frame).unwrap();
        }
        assert!(interrupted.push(&frame[4..]).is_err());
        assert!(interrupted.finish().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"existing");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        let mut encoder = open();
        for _ in 0..24 {
            encoder.push(&frame).unwrap();
        }
        let stats = encoder.finish().unwrap();
        assert!(stats.encode_ms > 0. && stats.mux_ms > 0.);
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-count_frames",
                "-show_entries",
                "stream=codec_name,pix_fmt,duration,avg_frame_rate,nb_read_frames,color_range",
                "-of",
                "default=nw=1",
            ])
            .arg(&path)
            .output()
            .unwrap();
        assert!(probe.status.success());
        let output = String::from_utf8(probe.stdout).unwrap();
        for expected in [
            "codec_name=h264",
            "pix_fmt=yuv420p",
            "duration=1.000000",
            "avg_frame_rate=24/1",
            "nb_read_frames=24",
            "color_range=tv",
        ] {
            assert!(output.lines().any(|line| line == expected), "{output}");
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
