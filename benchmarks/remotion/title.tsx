// A self-contained Remotion entry. Change the title with --props '{"title":"Echo"}'.
import React from "react";
import {
  AbsoluteFill,
  Composition,
  Sequence,
  interpolate,
  registerRoot,
  spring,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";

type Props = {title: string};
const ink = "#181527";
const paper = "#f8f2e8";
const vermilion = "#ff512b";
const violet = "#5336db";

function Wave() {
  const frame = useCurrentFrame();
  const {durationInFrames, width, height} = useVideoConfig();
  const phase = (2 * Math.PI * frame) / durationInFrames;
  const bars = 49;
  return (
    <svg width={width} height={height} style={{position: "absolute", left: 0, top: 0}}>
      {Array.from({length: bars}, (_, i) => {
        const u = i / (bars - 1);
        const a = 2 * Math.PI * u - phase;
        const x = 76 + u * (width - 152);
        const y = 245 + 76 * Math.sin(a * 2) + 31 * Math.cos(a + phase * 2);
        const span = 28 + 79 * (1 + Math.cos(2 * a - 0.6));
        const angle = 26 * Math.cos(2 * a) - 10 * Math.sin(phase);
        return (
          <g key={i} transform={`translate(${x} ${y}) rotate(${angle})`}>
            <rect
              x={-8}
              y={-span / 2}
              width={16}
              height={span}
              rx={8}
              fill={Math.sin(a) > 0 ? violet : vermilion}
            />
            <circle cy={span / 2 + 19} r={5} fill={ink} />
          </g>
        );
      })}
    </svg>
  );
}

function Heading({title}: Props) {
  const frame = useCurrentFrame();
  const {fps} = useVideoConfig();
  const enter = spring({frame, fps, config: {damping: 19, stiffness: 130}});
  const rise = interpolate(enter, [0, 1], [150, 0]);
  const size = Math.min(166, 1250 / Math.max(title.length, 1));
  return (
    <div style={{position: "absolute", top: 432, left: 60, width: 1160, height: 196, overflow: "hidden"}}>
      <div
        style={{
          width: 1160,
          height: 196,
          fontSize: size,
          fontWeight: 700,
          lineHeight: "196px",
          letterSpacing: -size * 0.029,
          transform: `translateY(${rise}px)`,
          opacity: Math.min(1, enter),
        }}
      >
        {title}
      </div>
    </div>
  );
}

function TitleCard({title}: Props) {
  const frame = useCurrentFrame();
  const {durationInFrames} = useVideoConfig();
  const progress = frame / (durationInFrames - 1);
  const marker: React.CSSProperties = {position: "absolute", top: 654, height: 3, left: 68};
  return (
    <AbsoluteFill style={{backgroundColor: paper, fontFamily: "system-ui", color: ink}}>
      <Wave />
      <Sequence from={3} layout="none">
        <Heading title={title} />
      </Sequence>
      <div style={{...marker, width: 1144, backgroundColor: ink}} />
      <div style={{...marker, width: progress * 1144, backgroundColor: vermilion}} />
      <div
        style={{
          ...marker,
          width: 16,
          height: 16,
          borderRadius: 8,
          backgroundColor: vermilion,
          transform: `translate(${progress * 1144 - 8}px, -6.5px)`,
        }}
      />
    </AbsoluteFill>
  );
}

registerRoot(() => (
  <Composition
    id="TitleCard"
    component={TitleCard}
    defaultProps={{title: "Overtone"}}
    width={1280}
    height={720}
    durationInFrames={180}
    fps={30}
  />
));
