//! Keep project source, props and intermediate frame descriptions out of the
//! argument list and filesystem. Pipe backpressure keeps long movies bounded.
use super::{Action, Failure, Job, Meta, audio, typography};
use crate::canvas::Canvas;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use std::path::PathBuf;
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Child, Command, Stdio},
    time::Duration,
};

const SCRIPT: &str = concat!(
    include_str!("react.cjs"),
    "\n",
    include_str!("config.cjs"),
    "\n",
    include_str!("audio.cjs"),
    "\n",
    include_str!("fonts.cjs"),
    "\n",
    include_str!("measurement.cjs"),
    "\n",
    include_str!("styles.cjs"),
    "\n",
    include_str!("projective.cjs"),
    "\n",
    include_str!("text.cjs"),
    "\n",
    include_str!("layout.cjs"),
    "\n",
    include_str!("svg.cjs"),
    "\n",
    include_str!("stream.cjs"),
    "\n",
);
// Read the evaluator and request from the first line. Subsequent stdin
// records carry replies to batched text measurements, never shell arguments.
const BOOTSTRAP: &str = r#"
const lines = require("node:readline").createInterface({input:process.stdin, crlfDelay:Infinity})[Symbol.asyncIterator]();
lines.next().then(({value}) => {
  const [source, request] = JSON.parse(value);
  return new Function("require","request","replies",source + "\nreturn stream(request,replies);")(require,request,lines);
});
"#;
const MAX_RECORD: u64 = 16 * 1024 * 1024;

#[derive(Deserialize)]
struct Record<T> {
    data: Option<T>,
    measure: Option<Vec<typography::Query>>,
    audio: Option<Vec<audio::Event>>,
    error: Option<String>,
    invalid: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct Info {
    pub compositions: Vec<Meta>,
    pub assets: PathBuf,
}

pub(super) struct Reader {
    pub audio: audio::Timeline,
    pub assets: PathBuf,
    child: Child,
    output: BufReader<UnixStream>,
    record: Vec<u8>,
}
impl Reader {
    pub(super) fn new(job: &Job, assets_only: bool) -> Result<Self, Failure> {
        let request = json!({
            "assetsOnly":assets_only, "root":job.project.root, "entry":job.project.entry,
            "inputProps":job.project.props, "composition":job.project.composition,
            "inspect":job.action == Action::Inspect, "frame":job.frame(),
            "batch":job.action == Action::Batch, "render":job.action == Action::Render,
            "externalAudio":job.movie.audio.is_some(),
        });
        // Bound the wait for a single record (for example, an unresolved
        // calculateMetadata promise) without limiting the length of a movie.
        let (output, write) = UnixStream::pair().map_err(|e| e.to_string())?;
        output
            .set_read_timeout(Some(Duration::from_secs(120)))
            .map_err(|e| e.to_string())?;
        let child = Command::new("node")
            .current_dir(&job.project.root)
            .args(["--input-type=commonjs", "--eval", BOOTSTRAP])
            .env("NODE_ENV", "production")
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .stdout(Stdio::from(OwnedFd::from(write)))
            .spawn()
            .map_err(|e| format!("cannot start Node.js for Remotion: {e}"))?;
        let output = BufReader::new(output);
        let mut reader = Self {
            assets: PathBuf::new(),
            audio: audio::Timeline::default(),
            child,
            output,
            record: Vec::new(),
        };
        reader.reply(&(SCRIPT, request))?;
        Ok(reader)
    }
    fn reply(&mut self, value: &impl serde::Serialize) -> Result<(), Failure> {
        let mut bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        self.child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(&bytes)
            .map_err(|e| format!("cannot send project data to Node.js: {e}").into())
    }

    fn read_line(&mut self) -> Result<(), Failure> {
        self.record.clear();
        let n = self
            .output
            .by_ref()
            .take(MAX_RECORD + 1)
            .read_until(b'\n', &mut self.record)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
                    "timed out waiting for the React evaluator".to_owned()
                }
                _ => format!("cannot read Remotion frame: {e}"),
            })?;
        if n == 0 {
            return Err(Failure::Unsupported(
                "React evaluator exited before all frames arrived".into(),
            ));
        }
        if n as u64 > MAX_RECORD {
            return Err(Failure::Unsupported("React frame exceeds 16 MiB".into()));
        }
        Ok(())
    }

    fn parse<T: DeserializeOwned>(&self) -> Result<Record<T>, Failure> {
        let message: Record<T> = serde_json::from_slice(&self.record)
            .map_err(|e| Failure::Unsupported(format!("invalid React frame description: {e}")))?;
        if let Some(e) = message.error.as_ref() {
            return Err(if message.invalid == Some(true) {
                Failure::Fatal(e.clone())
            } else {
                Failure::Unsupported(e.clone())
            });
        }
        Ok(message)
    }

    pub(super) fn frame(&mut self, canvas: &mut Canvas, number: u32) -> Result<&[u8], Failure> {
        // A frame may need several measurement round trips, followed by
        // one optional audio record from the final React pass.
        let mut heard_audio = false;
        for _ in 0..34 {
            self.read_line()?;
            if self.record.first() == Some(&b'F') {
                return Ok(&self.record[1..]);
            }
            let message = self.parse::<serde::de::IgnoredAny>()?;
            let unsupported = |e: String| Failure::Unsupported(format!("Frame {number}: {e}"));
            match (message.measure, message.audio) {
                (Some(queries), None) if !heard_audio => {
                    let metrics = queries
                        .iter()
                        .map(|q| q.measure(canvas, &self.assets))
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(unsupported)?;
                    self.reply(&metrics)?;
                }
                (None, Some(events)) if !heard_audio => {
                    self.audio
                        .push(&self.assets, number, events)
                        .map_err(unsupported)?;
                    heard_audio = true;
                }
                _ => return Err(Failure::Fatal("unexpected React frame record".into())),
            }
        }
        Err(Failure::Unsupported(format!(
            "Frame {number}: too many measurement passes"
        )))
    }

    pub(super) fn next<T: DeserializeOwned>(&mut self) -> Result<T, Failure> {
        self.read_line()?;
        self.parse()?
            .data
            .ok_or_else(|| Failure::Fatal("missing React metadata".into()))
    }

    pub(super) fn finish(mut self) -> Result<(), String> {
        if !self
            .output
            .fill_buf()
            .map_err(|e| e.to_string())?
            .is_empty()
        {
            return Err("unexpected extra data after React evaluation".into());
        }
        let status = self.child.wait().map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("React evaluation failed ({status})"))
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
