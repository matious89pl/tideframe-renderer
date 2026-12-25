// Collect only the winning React pass. Source positions are in media frames,
// while the gain callback follows the composition's local Sequence / Loop clock.
function createAudio({React, remotion, publicFile, request}) {
  const I = remotion.Internals;
  let events;
  function Audio({
    src,
    volume = 1,
    muted = false,
    playbackRate = 1,
    preservePitch = true,
    loopVolumeCurveBehavior = "repeat",
    trimBefore,
    trimAfter,
    startFrom,
    endAt,
    durationInFrames,
    loop = false,
    ...props
  }) {
    if (!events || !I.SequenceContext || !I.useFrameForVolumeProp)
      throw new TideframeError("Unsupported Audio context");
    const local = remotion.useCurrentFrame();
    const parent = React.useContext(I.SequenceContext);
    const frozen = React.useContext(I.TimelineContext).isInsideFreeze;
    const frame = I.useFrameForVolumeProp(loopVolumeCurveBehavior);
    const extra = Object.keys(props).find((key) => !["name", "showInTimeline"].includes(key));
    if (extra || loop !== false) throw new TideframeError("Unsupported Audio property: " + (extra ?? "loop"));
    if (!publicFile(src) || !/\.(mp3|ogg|wav|m4a|aac|flac|opus)$/i.test(src))
      throw new TideframeError("Audio requires a local audio file via staticFile()");
    const start = trimBefore ?? startFrom ?? 0;
    const end = Math.min(trimAfter ?? endAt ?? Infinity, start + (durationInFrames ?? Infinity));
    const rate = playbackRate * (parent?.playbackRate ?? 1);
    if (
      (trimBefore !== undefined && startFrom !== undefined) ||
      (trimAfter !== undefined && endAt !== undefined) ||
      ![trimBefore, trimAfter, startFrom, endAt, durationInFrames].every(
        (n) => n === undefined || Number.isSafeInteger(n),
      ) ||
      start < 0 ||
      end <= start ||
      !Number.isFinite(playbackRate) ||
      !Number.isFinite(rate) ||
      rate < 0.5 ||
      rate > 2 ||
      typeof muted !== "boolean" ||
      typeof preservePitch !== "boolean" ||
      !["repeat", "extend"].includes(loopVolumeCurveBehavior)
    )
      throw new TideframeError("Unsupported Audio trim, playback rate or volume options");
    const source = start + local * playbackRate;
    if (muted || frozen || source >= end) return null;
    const gain = typeof volume === "function" ? volume(frame) : volume;
    if (!Number.isFinite(gain) || gain < 0 || gain > 1)
      throw new TideframeError("Expected Audio volume between 0 and 1");
    if (request.batch || request.externalAudio)
      throw new TideframeError("Embedded Audio requires a single composition without --audio");
    if (events.length >= 64) throw new TideframeError("Too many simultaneous Audio clips");
    events.push({src, source, rate, preservePitch, volume: gain});
    return null;
  }
  return {
    Audio,
    begin() {
      events = [];
    },
    end() {
      const result = events;
      events = null;
      return request.render && result?.length ? result : null;
    },
  };
}
