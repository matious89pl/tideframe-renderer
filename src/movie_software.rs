//! Optional codec-matched path for comparison and Macs without a hardware
//! H.264 encoder. FFmpeg reads packed BGRA on stdin, with no intermediate frames.
use crate::{Composition, movie::Scratch};
use std::{
    io::Write,
    path::Path,
    process::{Child, Command, Stdio},
};

pub(crate) struct Software {
    child: Child,
    tmp: Scratch,
}

impl Software {
    pub fn new(out: &Path, comp: &Composition) -> Result<Self, String> {
        let tmp = Scratch::new(out)?;
        let size = format!("{}x{}", comp.width, comp.height);
        let child = Command::new("ffmpeg")
            .current_dir(tmp.path())
            .args([
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "bgra",
                "-video_size",
                &size,
                "-framerate",
                &comp.fps.to_string(),
                "-i",
                "pipe:0",
                "-an",
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                "16",
                "-vf",
                concat!(
                    "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,",
                    "setparams=range=limited:color_primaries=bt709:color_trc=iec61966-2-1:colorspace=bt709"
                ),
                "-colorspace",
                "bt709",
                "-color_range",
                "tv",
                "-color_trc",
                "iec61966-2-1",
                "-color_primaries",
                "bt709",
                "-movflags",
                "+faststart",
                "video.mp4",
            ])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start FFmpeg for x264: {e}"))?;
        Ok(Self { child, tmp })
    }

    pub fn push(&mut self, frame: &[u8]) -> Result<(), String> {
        self.child
            .stdin
            .as_mut()
            .ok_or("closed FFmpeg input")?
            .write_all(frame)
            .map_err(|e| format!("sending frame to FFmpeg: {e}"))
    }

    pub fn finish(mut self, out: &Path) -> Result<(), String> {
        // Child::wait closes stdin before waiting for the encoder to flush.
        let status = self.child.wait().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("FFmpeg x264 failed: {status}"));
        }
        self.tmp.install("video.mp4", out)
    }
}
impl Drop for Software {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
