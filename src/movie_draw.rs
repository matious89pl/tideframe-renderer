//! Draw independent, expensive vector frames concurrently. Only the producer
//! submits to the encoder, in presentation order, with one slot per worker.
pub(crate) mod react;

use crate::{Composition, canvas::Canvas, render::Renderer};
use std::{
    io::{self, Read, Write},
    ops::Range,
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::Path,
    process::{Child, Command, Stdio},
    ptr::NonNull,
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

const MAX_WORKERS: usize = 6;

fn workers(comp: &Composition, frames: usize) -> usize {
    // Keep streaming decoders and file-backed assets on one canvas. For
    // simple scenes, copying between processes costs more than drawing.
    if frames < 32 || comp.scenes.iter().any(|s| s.kind != "layers") {
        return 1;
    }
    let mut demand = 1;
    let [w, h] = comp.design_size().map(f64::from);
    let area = w * h;
    for scene in &comp.scenes {
        let Some(layers) = scene.fields.get("layers").and_then(|v| v.as_array()) else {
            return 1;
        };
        if layers
            .iter()
            .any(|l| l.get("file").is_some() || l.get("font").is_some())
        {
            return 1;
        }
        if layers.len() >= 128
            && layers.iter().any(|l| {
                l.get("keys")
                    .and_then(|v| v.as_array())
                    .is_some_and(|k| k.len() > 1)
            })
        {
            // Tiny particles are often limited by the encoder. Estimate both
            // primitive setup and painted area, allowing roughly 256 layers or
            // two canvas fills per worker. This only decides concurrency.
            let coverage = layers
                .iter()
                .filter_map(|l| {
                    Some((l.get("width")?.as_f64()? * l.get("height")?.as_f64()?).min(area))
                })
                .sum::<f64>()
                / area;
            demand = demand
                .max(layers.len().div_ceil(256))
                .max((coverage * 0.5).ceil() as usize);
        }
    }
    if demand == 1 {
        return 1;
    }
    bounded_workers(
        [comp.width, comp.height],
        demand.min(worker_limit().unwrap_or(MAX_WORKERS)),
    )
}

fn worker_limit() -> Option<usize> {
    std::env::var("TIDEFRAME_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
}

fn bounded_workers([w, h]: [u32; 2], demand: usize) -> usize {
    // Additional bitmap storage per worker: one canvas and one transfer
    // buffer. Limit those to 128 MiB in total, even for a large export.
    let bytes = w as usize * h as usize * 4;
    let capacity = (128 << 20) / (2 * bytes);
    thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_WORKERS)
        .min(demand)
        .min(capacity)
        .max(1)
}

// Concurrent antialiased, translucent fills can corrupt each other's edge
// coverage on macOS, even on separate bitmap contexts. Only the CLI can
// launch itself as isolated workers. Library users stay on the serial path.
static CLI: OnceLock<std::path::PathBuf> = OnceLock::new();

pub fn enable_workers() {
    if let Ok(bin) = std::env::current_exe() {
        let _ = CLI.set(bin);
    }
}

unsafe extern "C" {
    fn tf_slot(bytes: usize) -> i32;
    fn tf_map_slot(fd: i32, bytes: usize, write: bool) -> *mut u8;
    fn tf_unmap_slot(ptr: *mut u8, bytes: usize);
}

struct Slot {
    memory: NonNull<u8>,
    len: usize,
}
impl Slot {
    fn map(fd: i32, len: usize, write: bool) -> io::Result<Self> {
        let memory = NonNull::new(unsafe { tf_map_slot(fd, len, write) })
            .ok_or_else(io::Error::last_os_error)?;
        Ok(Self { memory, len })
    }

    fn output(transfer: bool, len: usize) -> io::Result<Option<Self>> {
        transfer
            .then(|| Self::map(io::stdout().as_raw_fd(), len, true))
            .transpose()
    }

    fn publish(slot: Option<&Self>, pixels: &[u8], pipe: &mut UnixStream) -> io::Result<()> {
        if let Some(slot) = slot {
            assert_eq!(slot.len, pixels.len());
            // SAFETY: only this worker writes this fixed-size mapping. The
            // parent reads it only between the ready and release signals.
            unsafe {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), slot.memory.as_ptr(), slot.len);
            }
        }
        pipe.write_all(&[FRAME])
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        unsafe {
            tf_unmap_slot(self.memory.as_ptr(), self.len);
        }
    }
}

const MAX_JOB: usize = 4 << 20;
const TIMEOUT: Duration = Duration::from_secs(120);
const READY: u8 = 0;
const FRAME: u8 = 1;
const FAILED: u8 = 2;
const MAX_ERROR: usize = 4096;
type Job = (Composition, [u32; 2], Range<u32>, usize, bool);

// The producer borrows a composition for serialization. A worker owns the
// decoded composition, or receives the display lists one at a time.
#[derive(serde::Serialize, serde::Deserialize)]
enum Task<T> {
    Layers(T),
    React(react::Job),
}

fn send(pipe: &mut UnixStream, bytes: &[u8]) -> io::Result<()> {
    pipe.write_all(&(bytes.len() as u32).to_le_bytes())?;
    pipe.write_all(bytes)
}

fn read_record(pipe: &mut UnixStream, buf: &mut Vec<u8>, limit: usize) -> io::Result<()> {
    let mut header = [0; 4];
    pipe.read_exact(&mut header)?;
    let size = u32::from_le_bytes(header) as usize;
    if size > limit {
        return Err(io::Error::other("drawing record too large"));
    }
    buf.resize(size, 0);
    pipe.read_exact(buf)
}

// Keep the original in-memory renderer when a round trip would change even a
// single floating-point value. One ULP can move a cut across a frame boundary.
fn request(
    comp: &Composition,
    range: Range<u32>,
    stride: usize,
    transfer: bool,
) -> Option<Vec<u8>> {
    let mut raw = vec![0; MAX_JOB];
    let mut out = io::Cursor::new(raw.as_mut_slice());
    serde_json::to_writer(
        &mut out,
        &Task::Layers((comp, comp.design_size(), range, stride, transfer)),
    )
    .ok()?;
    let len = out.position() as usize;
    raw.truncate(len);
    let Task::Layers((mut round_trip, ..)) = serde_json::from_slice::<Task<Job>>(&raw).ok()? else {
        return None;
    };
    round_trip.authored = comp.authored;
    (round_trip == *comp).then_some(raw)
}

pub fn draw_worker(index: usize) -> Result<(), String> {
    worker(index).map_err(|e| format!("drawing worker {index}: {e}"))
}
fn worker(index: usize) -> io::Result<()> {
    // The control socket is duplex. Stdout is the inherited memory descriptor.
    let mut pipe = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    pipe.set_read_timeout(Some(TIMEOUT))?;
    pipe.set_write_timeout(Some(TIMEOUT))?;
    let mut raw = vec![];
    read_record(&mut pipe, &mut raw, MAX_JOB)?;
    let (mut comp, design, range, stride, transfer) =
        match serde_json::from_slice::<Task<Job>>(&raw)? {
            Task::Layers(job) => job,
            Task::React(job) => return react::worker(index, job, pipe),
        };
    drop(raw);
    comp.authored = Some(design);
    Canvas::check_size(comp.width, comp.height).map_err(io::Error::other)?;
    if !(2..=MAX_WORKERS).contains(&stride)
        || index >= stride
        || workers(&comp, range.len()) < stride
    {
        return Err(io::Error::other("invalid worker input"));
    }
    let mut source = Renderer::new(&comp, Path::new(".")).map_err(io::Error::other)?;
    let len = comp.width as usize * comp.height as usize * 4;
    drop(comp);
    let slot = Slot::output(transfer, len)?;
    pipe.write_all(&[READY])?;
    for (i, frame) in range.skip(index).step_by(stride).enumerate() {
        let pixels = source.draw(frame).map_err(io::Error::other)?;
        // The next draw can overlap encoding. Wait for the parent to release
        // the previous slot before copying, never while rendering a frame.
        if i != 0 {
            pipe.read_exact(&mut [0])?;
        }
        Slot::publish(slot.as_ref(), pixels, &mut pipe)?;
    }
    Ok(())
}

struct Lane {
    process: Child,
    pipe: UnixStream,
    slot: Option<Slot>,
}
// Only a complete FAILED record denotes unsupported paint. EOF, timeout
// and protocol errors must never start a second render in another engine.
#[derive(Debug)]
pub(crate) enum FrameError {
    Paint(String),
    Worker(String),
}

impl From<io::Error> for FrameError {
    fn from(e: io::Error) -> Self {
        FrameError::Worker(e.to_string())
    }
}

fn read_status(pipe: &mut UnixStream) -> Result<(), FrameError> {
    let mut status = [0];
    pipe.read_exact(&mut status)?;
    match status[0] {
        FRAME => Ok(()),
        FAILED => {
            let mut bytes = Vec::new();
            read_record(pipe, &mut bytes, MAX_ERROR)?;
            Err(FrameError::Paint(
                String::from_utf8_lossy(&bytes).into_owned(),
            ))
        }
        _ => Err(FrameError::Worker("invalid drawing worker response".into())),
    }
}

impl Lane {
    // Require every worker to confirm setup before handing the first frame
    // to the encoder. On startup failure drop the group and render locally.
    fn launch(count: usize, request: &[u8], len: usize) -> Option<Vec<Self>> {
        let bin = CLI.get()?;
        if !(2..=MAX_WORKERS).contains(&count) || request.len() > MAX_JOB {
            return None;
        }
        let mut lanes = (0..count)
            .map(|i| Self::start(bin, i, request, len))
            .collect::<io::Result<Vec<_>>>()
            .ok()?;
        for lane in &mut lanes {
            let mut status = [0];
            lane.pipe.read_exact(&mut status).ok()?;
            if status != [READY] {
                return None;
            }
        }
        Some(lanes)
    }

    fn start(bin: &Path, index: usize, request: &[u8], len: usize) -> io::Result<Self> {
        let (pipe, worker) = UnixStream::pair()?;
        pipe.set_read_timeout(Some(TIMEOUT))?;
        pipe.set_write_timeout(Some(TIMEOUT))?;
        let (output, slot) = if len > 0 {
            let fd = unsafe { tf_slot(len) };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: tf_slot returns a new descriptor and unlinks the name.
            let fd = unsafe { OwnedFd::from_raw_fd(fd) };
            let slot = Slot::map(fd.as_raw_fd(), len, false)?;
            (Stdio::from(fd), Some(slot))
        } else {
            (Stdio::null(), None)
        };
        let process = Command::new(bin)
            .arg("__draw-worker")
            .arg(index.to_string())
            .stdin(Stdio::from(OwnedFd::from(worker)))
            .stdout(output)
            .spawn()?;
        let mut lane = Self {
            process,
            pipe,
            slot,
        };
        send(&mut lane.pipe, request)?;
        Ok(lane)
    }
    fn read(&mut self) -> Result<&[u8], FrameError> {
        read_status(&mut self.pipe)?;
        // SAFETY: the worker finished writing. The borrow prevents sending
        // the release acknowledgement until the callback has returned.
        Ok(self.slot.as_ref().map_or(&[], |slot| unsafe {
            std::slice::from_raw_parts(slot.memory.as_ptr(), slot.len)
        }))
    }

    fn finish(mut self) -> Result<(), String> {
        if self.pipe.read(&mut [0]).map_err(|e| e.to_string())? != 0 {
            return Err("unexpected extra frame from drawing worker".into());
        }
        let status = self.process.wait().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("drawing worker failed ({status})"));
        }
        Ok(())
    }
}
impl Drop for Lane {
    fn drop(&mut self) {
        if let Ok(None) = self.process.try_wait() {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}

/// Timings passed to the callback are wall time on the producer, excluding
/// downstream encoding. For parallel draws this is the wait for each frame.
pub(crate) fn draw(
    comp: &Composition,
    renderer: &mut Renderer,
    range: Range<u32>,
    transfer_pixels: bool,
    mut consume: impl FnMut(u32, &[u8], Duration) -> Result<(), String>,
) -> Result<usize, String> {
    let count = workers(comp, range.len());
    let mut start = Instant::now();
    let mut lanes = Vec::new();
    if count > 1
        && CLI.get().is_some()
        && let Some(job) = request(comp, range.clone(), count, transfer_pixels)
    {
        let len = if transfer_pixels {
            comp.width as usize * comp.height as usize * 4
        } else {
            0
        };
        lanes = Lane::launch(count, &job, len).unwrap_or_default();
    }
    if lanes.is_empty() {
        for frame in range {
            let start = Instant::now();
            let pixels = renderer.draw(frame)?;
            consume(frame, pixels, start.elapsed())?;
        }
        return Ok(1);
    }
    let frames = range.len();
    for (i, frame) in range.enumerate() {
        let lane = &mut lanes[i % count];
        let pixels = lane.read().map_err(|e| match e {
            FrameError::Paint(msg) | FrameError::Worker(msg) => {
                format!("worker failed on frame {frame}: {msg}")
            }
        })?;
        consume(frame, pixels, start.elapsed())?;
        start = Instant::now();
        if i + count < frames {
            lane.pipe
                .write_all(&[1])
                .map_err(|e| format!("cannot release worker slot: {e}"))?;
        }
    }
    lanes.into_iter().try_for_each(Lane::finish)?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_oversized_messages_and_short_slot_descriptors() {
        let (mut parent, mut child) = UnixStream::pair().unwrap();
        parent.write_all(&u32::MAX.to_le_bytes()).unwrap();
        let mut raw = Vec::new();
        assert!(read_record(&mut child, &mut raw, MAX_JOB).is_err());
        assert_eq!(raw.capacity(), 0);
        // A profile worker inherits /dev/null, never a writable pixel slot.
        let fd = std::fs::File::open("/dev/null").unwrap();
        assert!(Slot::map(fd.as_raw_fd(), 8192, true).is_err());
    }

    fn study() -> Composition {
        let mut layers =
            vec![json!({"type":"rect","x":3,"y":8,"width":6,"height":3,"colour":"#135bea"}); 128];
        layers.push(
            json!({"type":"rect","x":4,"y":12,"width":6,"height":9,"colour":"#ffac72",
            "keys":[{"at":0},{"at":2,"dx":48,"rotate":90}]}),
        );
        let scene = json!({"kind":"layers","duration":1,"layers":layers});
        serde_json::from_value(json!({
            "id":"test","width":56,"height":24,"fps":30,"theme":"dark",
            "transitionFrames":5,"scenes":[scene,scene]
        }))
        .unwrap()
    }

    #[test]
    fn only_a_complete_paint_error_allows_a_browser_retry() {
        let (mut sender, mut reader) = UnixStream::pair().unwrap();
        sender.write_all(&[FRAME, FAILED]).unwrap();
        send(&mut sender, b"unsupported asset").unwrap();
        sender.write_all(&[0xff, FAILED, 8, 0]).unwrap();
        drop(sender);
        assert!(read_status(&mut reader).is_ok());
        assert!(
            matches!(read_status(&mut reader), Err(FrameError::Paint(e)) if e == "unsupported asset")
        );
        for _ in 0..3 {
            assert!(matches!(
                read_status(&mut reader),
                Err(FrameError::Worker(_))
            ));
        }
    }

    #[test]
    fn serial_library_draws_in_order_across_fades_and_stops_on_error() {
        let c = study();
        let assets = Path::new(".");
        let mut source = Renderer::new(&c, assets).unwrap();
        let mut reference = Renderer::new(&c, assets).unwrap();
        let mut next = 4;
        let count = draw(&c, &mut source, 4..53, true, |n, pixels, _| {
            assert_eq!(n, next);
            assert_eq!(pixels, reference.draw(n)?);
            next += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(next, 53);
        assert_eq!(count, 1);
        assert_eq!(
            draw(&c, &mut source, 4..53, true, |_, _, _| Err("cancel".into())),
            Err("cancel".into())
        );
    }

    #[test]
    fn precision_sensitive_jobs_stay_local_unless_exact() {
        let mut comp = study();
        comp.resize(112, 48);
        assert!(request(&comp, 0..55, 2, true).is_some());
        comp.scenes[0].duration = serde_json::from_str("0.90833333333333333").unwrap();
        comp.scenes[0].fields["layers"][1]["start"] =
            serde_json::from_str("1.06666666666666665").unwrap();
        if let Some(bytes) = request(&comp, 0..55, 2, true) {
            let Task::Layers((mut other, design, ..)) =
                serde_json::from_slice::<Task<Job>>(&bytes).unwrap()
            else {
                panic!("expected layer task")
            };
            other.authored = Some(design);
            assert_eq!(comp, other);
        }
        comp.id = "x".repeat(MAX_JOB);
        assert!(request(&comp, 0..55, 2, false).is_none());
    }

    #[test]
    fn memory_and_asset_limits_disable_workers() {
        let mut c = study();
        assert_eq!(workers(&c, 6), 1);
        c.resize(8192, 4096);
        assert_eq!(workers(&c, 55), 1);
        c.resize(1920, 1080);
        c.scenes[0].fields["layers"][0] = json!({"type":"image","file":"photo.png"});
        assert_eq!(workers(&c, 55), 1);
    }
}
