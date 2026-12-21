import React from "react";
import {Composition, registerRoot, Series, useCurrentFrame} from "remotion";
import fixture from "../../fixtures/cinema.json";

const {width, height, fps, scenes} = fixture;
const lengths = scenes.map((scene) => Math.round(scene.duration * fps));

// This reference only models the features exercised by the shared fixture.
if (fixture.transitionFrames !== 0 || scenes.some((scene) => scene.kind !== "layers")) {
  throw new Error("Cinema requires layer scenes joined by hard cuts");
}

const stationary = [{at: 0}];

function pose(keys, seconds) {
  // Before the first key and after the last key, keep the nearest pose.
  const index = keys.findLastIndex((key) => key.at <= seconds);
  const a = keys[Math.max(0, index)];
  const b = keys[index + 1] ?? a;
  const t = a === b ? 0 : (seconds - a.at) / (b.at - a.at);
  let progress;
  switch (b.ease ?? "smooth") {
    case "linear": progress = t; break;
    case "smooth": progress = t * t * (3 - 2 * t); break;
    case "hold": progress = 0; break;
    default: throw new Error(`Unsupported easing: ${b.ease}`);
  }
  // Missing values reset at each key. Easing belongs to the arriving key.
  const mix = (property, fallback = 0) => {
    const from = a[property] ?? fallback;
    return from + ((b[property] ?? fallback) - from) * progress;
  };
  return {
    dx: mix("dx"), dy: mix("dy"), rotate: mix("rotate"),
    scale: mix("scale", 1), opacity: mix("opacity", 1),
  };
}

function shape(layer) {
  if (layer.type === "rect") {
    const {width: w, height: h, radius = 0, stroke, colour} = layer;
    return (
      <rect x={-w / 2} y={-h / 2} width={w} height={h}
        rx={Math.min(radius, w / 2, h / 2)}
        fill={stroke ? "none" : colour} stroke={stroke ? colour : "none"} strokeWidth={stroke} />
    );
  }
  if (layer.type === "text" && !layer.width && !/[\n*]/.test(layer.text)) {
    const {size, weight = 600, tracking = 0, align = "centre", text, colour} = layer;
    // The native renderer anchors y at the centre of its line box.
    const baseline = Math.round((Math.round(size * 0.96875) - Math.round(size * 0.24121)) / 2);
    return (
      <text y={baseline} textAnchor={{left: "start", centre: "middle", right: "end"}[align]}
        fontFamily="-apple-system, system-ui, sans-serif" fontSize={size} fontWeight={weight}
        letterSpacing={tracking} fill={colour}
        style={{whiteSpace: "pre"}}>
        {text}
      </text>
    );
  }
  throw new Error("Cinema supports rectangles and unwrapped plain text");
}

function Layer({layer, seconds, id}) {
  if (seconds < (layer.start ?? 0) || seconds >= (layer.end ?? Infinity)) return null;
  const {dx, dy, rotate, scale, opacity} = pose(layer.keys?.length ? layer.keys : stationary, seconds);
  if (!opacity || !scale) return null;
  const transform = `translate(${layer.x + dx} ${layer.y + dy}) rotate(${rotate}) scale(${scale})`;
  const content = <g transform={transform} opacity={opacity}>{shape(layer)}</g>;
  if (!layer.clip) return content;

  // Clip in the stationary scene coordinate system, outside the transform.
  const [x, y, w, h] = layer.clip;
  return (
    <g clipPath={`url(#${id})`}>
      <defs><clipPath id={id}><rect x={x} y={y} width={w} height={h} /></clipPath></defs>
      {content}
    </g>
  );
}

function Scene({layers}) {
  const seconds = useCurrentFrame() / fps;
  return (
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}>
      <rect width={width} height={height} fill={fixture.theme === "dark" ? "#141213" : "#f6f2ec"} />
      {layers.map((layer, i) => <Layer key={i} id={`clip-${i}`} layer={layer} seconds={seconds} />)}
    </svg>
  );
}

function Cinema() {
  return (
    <Series>
      {scenes.map((scene, i) => (
        <Series.Sequence key={i} durationInFrames={lengths[i]}>
          <Scene layers={scene.layers} />
        </Series.Sequence>
      ))}
    </Series>
  );
}

registerRoot(() => (
  <Composition id="Cinema" component={Cinema} width={width} height={height}
    fps={fps} durationInFrames={lengths.reduce((sum, length) => sum + length, 0)} />
));
