//! Paint display lists in isolated processes. React and text layout stay in the
//! producer. Submitting the next list to a lane releases its previous bitmap.
use super::{
    CLI, FAILED, FRAME, FrameError, Lane, MAX_ERROR, READY, Slot, Task, bounded_workers,
    read_record, send, worker_limit,
};
use crate::canvas::Canvas;
use std::{
    io::{self, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

const MAX_LIST: usize = 16 << 20;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Job {
    size: [u32; 2],
    // Preserve the exact scale across JSON round trips.
    scale_bits: u64,
    public: PathBuf,
    transfer: bool,
    count: usize,
    stride: usize,
}

// A scale is always the output width divided by a positive u32 design width.
fn valid_scale(width: u32, scale: f64) -> bool {
    let w = f64::from(width);
    (w / f64::from(u32::MAX)..=w).contains(&scale)
}

fn workers(size: [u32; 2], count: usize, limit: Option<usize>) -> usize {
    let [w, h] = size;
    if !(32..=u32::MAX as usize).contains(&count) || Canvas::check_size(w, h).is_err() {
        return 1;
    }
    let automatic = if count >= 90 && w * h >= 1_500_000 {
        4
    } else {
        1
    };
    bounded_workers(size, limit.unwrap_or(automatic))
}

pub(crate) struct Pool {
    lanes: Vec<Lane>,
    count: usize,
    submitted: usize,
    received: usize,
}

impl Pool {
    pub(crate) fn start(
        size: [u32; 2],
        scale: f64,
        public: &Path,
        transfer: bool,
        count: usize,
    ) -> Option<Self> {
        CLI.get()?;
        let stride = workers(size, count, worker_limit());
        if stride < 2 || !valid_scale(size[0], scale) {
            return None;
        }
        let job = Task::<super::Job>::React(Job {
            size,
            scale_bits: scale.to_bits(),
            public: public.to_owned(),
            transfer,
            count,
            stride,
        });
        let bytes = serde_json::to_vec(&job).ok()?;
        let len = if transfer {
            size[0] as usize * size[1] as usize * 4
        } else {
            0
        };
        let lanes = Lane::launch(stride, &bytes, len)?;
        Some(Self {
            lanes,
            count,
            submitted: 0,
            received: 0,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.lanes.len()
    }

    pub(crate) fn submit(&mut self, index: usize, raw: &[u8]) -> Result<(), String> {
        let stride = self.len();
        if index != self.submitted || index >= self.count || index - self.received >= stride {
            return Err("out of order or occupied drawing slot".into());
        }
        if raw.is_empty() || raw.len() > MAX_LIST {
            return Err("invalid display list size".into());
        }
        send(&mut self.lanes[index % stride].pipe, raw)
            .map_err(|e| format!("cannot submit frame {index}: {e}"))?;
        self.submitted += 1;
        Ok(())
    }

    pub(crate) fn receive(&mut self, index: usize) -> Result<&[u8], FrameError> {
        if index != self.received || index >= self.submitted {
            return Err(FrameError::Worker(
                "expected a pending frame in presentation order".into(),
            ));
        }
        let stride = self.len();
        let pixels = self.lanes[index % stride].read()?;
        self.received += 1;
        Ok(pixels)
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        if self.received != self.count {
            return Err("missing frames from drawing workers".into());
        }
        self.lanes.into_iter().try_for_each(Lane::finish)
    }
}

pub(super) fn worker(index: usize, job: Job, mut pipe: UnixStream) -> io::Result<()> {
    let Job {
        size,
        scale_bits,
        public,
        transfer,
        count,
        stride,
    } = job;
    let scale = f64::from_bits(scale_bits);
    if stride < 2
        || index >= stride
        || stride > workers(size, count, worker_limit())
        || !valid_scale(size[0], scale)
    {
        return Err(io::Error::other("invalid display list worker input"));
    }
    let [w, h] = size;
    let slot = Slot::output(transfer, w as usize * h as usize * 4)?;
    // SAFETY: the page-aligned writable mapping has exactly w*h*4 bytes.
    // Declared first, it outlives the canvas. Each incoming list releases
    // this lane's previous bitmap before Core Graphics starts the next.
    let mut canvas = match &slot {
        Some(slot) => unsafe { Canvas::with_pixels(w, h, slot.memory.as_ptr()) },
        None => Canvas::new(w, h),
    }
    .map_err(io::Error::other)?;
    let mut raw = Vec::new();
    pipe.write_all(&[READY])?;
    for _ in (index..count).step_by(stride) {
        read_record(&mut pipe, &mut raw, MAX_LIST)?;
        if let Err(error) =
            crate::remotion::paint_frame(&raw, &mut canvas, &public, size, scale, true)
        {
            // The producer handles fallback and supplies the frame number.
            pipe.write_all(&[FAILED])?;
            return send(&mut pipe, &error.as_bytes()[..error.len().min(MAX_ERROR)]);
        }
        // Flush pending Quartz commands before allowing the parent to read.
        let _ = canvas.pixels();
        pipe.write_all(&[FRAME])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_impossible_scale_before_reading_a_frame() {
        for scale in [0., -1., f64::INFINITY, f64::NAN, 1e12] {
            let (parent, child) = UnixStream::pair().unwrap();
            drop(parent);
            let job = Job {
                size: [1080, 1920],
                scale_bits: scale.to_bits(),
                public: PathBuf::new(),
                transfer: false,
                count: 540,
                stride: 2,
            };
            let error = worker(0, job, child).unwrap_err();
            assert_eq!(error.to_string(), "invalid display list worker input");
        }
    }

    #[test]
    fn avoids_small_jobs_and_limits_memory_even_with_overrides() {
        assert_eq!(workers([1080, 1920], 1, Some(4)), 1);
        assert_eq!(workers([1080, 1920], 89, None), 1);
        assert_eq!(workers([1280, 720], 540, None), 1);
        assert_eq!(workers([1080, 1920], 540, Some(1)), 1);
        assert!(workers([1080, 1920], 540, None) <= 4);
        assert!(workers([1080, 1920], 540, Some(50)) <= 6);
        assert!(workers([3840, 2160], 540, Some(6)) <= 2);
        assert_eq!(workers([8192, 4096], 540, Some(6)), 1);
        assert_eq!(workers([0, 1], 540, Some(6)), 1);
    }
}
