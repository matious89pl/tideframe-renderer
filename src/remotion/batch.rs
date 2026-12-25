//! Evaluate each composition exactly once. Compare display lists only inside
//! one project run, with the same assets, geometry, timeline and encoder.
//! Names and React props cannot prove that two frames look alike.
use super::{Action, Failure, Job, Meta, Segment, stream::Reader};
use crate::{
    canvas::Canvas,
    movie::{self, Codec, Scratch},
};
use serde_json::{Value, json};
use std::{collections::HashSet, fs, time::Instant};

type Lists = Vec<Box<[u8]>>;
const CACHE_BYTES: usize = 48 << 20;

fn compatible(a: &Meta, b: &Meta) -> bool {
    (a.width, a.height, a.fps, a.frames) == (b.width, b.height, b.fps, b.frames)
}

// Save at most one budget plus the record that crossed it. If that
// happens, rendering drains this prefix and streams the rest in order.
fn capture(
    group: &mut [Lists],
    frames: u32,
    mut budget: usize,
    mut read: impl FnMut(usize, u32) -> Result<Box<[u8]>, Failure>,
) -> Result<bool, Failure> {
    for (index, lists) in group.iter_mut().enumerate() {
        for n in 0..frames {
            let raw = read(index, n)?;
            budget = budget.saturating_sub(raw.len() + size_of::<Box<[u8]>>());
            lists.push(raw);
            if budget == 0 {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

// Work back from the end. Leave at least one frame for the opening encoder
// to establish a compatible H.264 format, even for identical compositions.
fn shared_from(group: &[Lists], minimum: usize) -> Option<usize> {
    let first = group.first()?;
    if group.len() < 2 || group.iter().any(|f| f.len() != first.len()) {
        return None;
    }
    let split = (1..first.len())
        .rev()
        .find(|&i| group[1..].iter().any(|f| f[i] != first[i]))
        .map_or(1, |i| i + 1);
    (first.len().saturating_sub(split) >= minimum).then_some(split)
}

fn context(id: &str, error: Failure) -> Failure {
    match error {
        Failure::Fatal(e) => Failure::Fatal(format!("{id}: {e}")),
        Failure::Unsupported(e) => Failure::Unsupported(format!("{id}: {e}")),
    }
}

impl Job {
    pub(super) fn batch(&self, mut reader: Reader, items: &[Meta]) -> Result<Value, Failure> {
        debug_assert_eq!(self.action, Action::Batch);
        let out = self
            .output
            .as_ref()
            .ok_or_else(|| "expected a new output directory".to_owned())?;
        let mut names = HashSet::new();
        for item in items {
            self.dimensions(item)?;
            let id = &item.id;
            if id.is_empty()
                || id.len() > 251
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                || !names.insert(id.to_ascii_lowercase())
            {
                return Err(format!("invalid or duplicate output id {id:?}").into());
            }
        }
        fs::create_dir_all(
            out.parent()
                .ok_or_else(|| "invalid output directory".to_owned())?,
        )
        .map_err(|e| e.to_string())?;
        let scratch = Scratch::new(out)?;
        let movies = scratch.path().join("movies");
        fs::create_dir(&movies).map_err(|e| e.to_string())?;
        let tail_path = scratch.path().join("tail.mp4");
        let mut measure = Canvas::new(1, 1)?;
        let hardware = self.movie.codec == Codec::VideoToolbox;
        let mut groups = vec![];
        let mut reused = 0_u64;
        let mut bytes = 0_u64;

        for group in items.chunk_by(compatible) {
            let first = &group[0];
            let minimum = first.fps.unwrap_or_default().ceil() as usize;
            let mut buffered = vec![Lists::new(); group.len()];
            let mut split = None;
            let mut capture_ms = 0.;
            if self.reuse && hardware && group.len() > 1 && first.frames as usize > minimum {
                let start = Instant::now();
                let complete = capture(&mut buffered, first.frames, CACHE_BYTES, |index, n| {
                    reader
                        .frame(&mut measure, n)
                        .map(Box::from)
                        .map_err(|e| context(&group[index].id, e))
                })?;
                if complete {
                    split = shared_from(&buffered, minimum);
                }
                capture_ms = movie::ms(start.elapsed());
            }
            let mut tail_stats = None;
            let mut tail = None;
            if let Some(at) = split {
                let segment = Segment {
                    buffered: &buffered[0][at..],
                    first: at as u32,
                    tail: None,
                };
                tail_stats = Some(
                    self.native(
                        &mut reader,
                        first,
                        Some(&tail_path),
                        Instant::now(),
                        segment,
                    )
                    .map_err(|e| context(&first.id, e))?,
                );
                let length = first.frames - at as u32;
                reused += u64::from(length) * (group.len() - 1) as u64;
                tail = Some((tail_path.as_path(), length));
            }
            let mut reports = vec![];
            for (meta, lists) in group.iter().zip(buffered) {
                let path = movies.join(format!("{}.mp4", meta.id));
                let segment = Segment {
                    buffered: &lists[..split.unwrap_or(lists.len())],
                    first: 0,
                    tail,
                };
                let mut stats = self
                    .native(&mut reader, meta, Some(&path), Instant::now(), segment)
                    .map_err(|e| context(&meta.id, e))?;
                let len = fs::metadata(&path).map_err(|e| e.to_string())?.len();
                bytes += len;
                stats["id"] = json!(meta.id);
                stats["bytes"] = len.into();
                stats["frames"] = meta.frames.into();
                reports.push(stats);
            }
            if tail.is_some() {
                fs::remove_file(&tail_path).map_err(|e| e.to_string())?;
            }
            let ids: Vec<_> = group.iter().map(|m| &m.id).collect();
            groups.push(
                json!({"ids":ids,"shared_from":split,"capture_ms":capture_ms,
                "tail":tail_stats,"outputs":reports}),
            );
        }
        reader.finish()?;
        scratch.install_directory("movies", out)?;
        let total: u64 = items.iter().map(|c| u64::from(c.frames)).sum();
        let encoder = if hardware { "videotoolbox" } else { "x264" };
        Ok(
            json!({"movies":items.len(),"encoder":encoder,"groups":groups,"bytes":bytes,
            "output_frames":total,"rendered_frames":total-reused,"reused_frames":reused}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lists(data: &[u8]) -> Lists {
        data.iter().map(|x| Box::from([*x].as_slice())).collect()
    }
    #[test]
    fn a_full_cache_preserves_stream_order_at_and_between_movie_boundaries() {
        let record = size_of::<Box<[u8]>>() + 1;
        for (budget, expected) in [
            (4 * record, [4, 0, 0]),
            (5 * record + 1, [4, 2, 0]),
            (13 * record, [4, 4, 4]),
        ] {
            let mut saved = vec![Lists::new(); 3];
            let mut frames = 0_u8..12;
            let complete = capture(&mut saved, 4, budget, |clip, n| {
                let value = frames.next().unwrap();
                assert_eq!(value, clip as u8 * 4 + n as u8);
                Ok(Box::from([value].as_slice()))
            });
            assert!(matches!(complete, Ok(ok) if ok == (expected == [4,4,4])));
            assert_eq!(saved.iter().map(Vec::len).collect::<Vec<_>>(), expected);
            for (index, prefix) in saved.iter().enumerate() {
                for frame in 0..4 {
                    let value = prefix
                        .get(frame)
                        .map_or_else(|| frames.next().unwrap(), |b| b[0]);
                    assert_eq!(value as usize, index * 4 + frame);
                }
            }
            assert!(frames.next().is_none());
        }
    }

    #[test]
    fn checks_every_frame_of_every_variant_before_sharing() {
        assert_eq!(
            shared_from(&[lists(b"a123"), lists(b"b123"), lists(b"c123")], 3),
            Some(1)
        );
        assert_eq!(
            shared_from(&[lists(b"a123"), lists(b"b123"), lists(b"c1x3")], 2),
            None
        );
        assert_eq!(
            shared_from(&[lists(b"a123"), lists(b"b123"), lists(b"c1x3")], 1),
            Some(3)
        );
        assert_eq!(shared_from(&[lists(b"a123"), lists(b"a123")], 3), Some(1));
        assert_eq!(shared_from(&[lists(b"a123"), lists(b"a124")], 1), None);
        assert_eq!(shared_from(&[lists(b"a123"), lists(b"a1234")], 1), None);
        assert_eq!(shared_from(&[lists(b"a123")], 1), None);
    }
}
