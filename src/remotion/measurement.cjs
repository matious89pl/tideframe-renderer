// A frame can suspend for the same Core Text queries as layout. The only
// supported layout effects read hidden, single-line text and release their
// own Remotion delay. No mounted DOM, timers or state shared between frames.
function createMeasurement(React, fonts) {
  let frame;
  const pending = Symbol("pending metrics");
  const check = (condition, feature) => {
    if (!condition) throw new TideframeError("Unsupported text measurement: " + feature);
  };
  const scalar = (v) => {
    check(/^-?(?:\d+\.?\d*|\.\d+)$/.test(v) && Math.abs(Number(v)) <= 1e6, "number");
    return Number(v);
  };
  const px = (v) => scalar(String(v).replace(/px$/, ""));
  const probeStyles = new Set([
    "fontFamily",
    "fontSize",
    "fontWeight",
    "fontVariantNumeric",
    "fontStyle",
    "letterSpacing",
    "lineHeight",
    "color",
    "visibility",
    "position",
    "display",
    "left",
    "top",
    "transform",
    "whiteSpace",
  ]);
  function validate(style, inline = false) {
    for (const key of Object.keys(style)) {
      check(probeStyles.has(key) || (inline && key === "width"), "probe style " + key);
    }
    check([undefined, "block", "inline-block"].includes(style.display), "measurement display");
    check(
      (style.visibility ?? "hidden") === "hidden" && (style.transform ?? "none") === "none",
      "visible or transformed probe",
    );
  }
  function query(style, text, ranges = false) {
    check(typeof text === "string" && !/[\x00-\x1f]/.test(text), "multiline or control characters");
    check((style.fontStyle ?? "normal") === "normal", "fontStyle");
    const font = textFont(style, fonts, {check, scalar, px}, [text]);
    const metrics = frame.measure({font, strings: [text], ...(ranges && {ranges})});
    return {metrics, font};
  }
  function read(metrics) {
    check(frame?.effect, "read outside useLayoutEffect");
    if (!metrics.widths) throw pending;
    frame.effect.measured = true;
    return metrics.widths[0];
  }

  // Attach refs only to offscreen measurement copies. They are absolutely
  // positioned and invisible, so they have no box in the painted tree.
  const refs = new WeakSet();
  function host(tag, props) {
    const {ref, ...rest} = props;
    check(
      frame &&
        refs.has(ref) &&
        ["div", "span"].includes(tag) &&
        props.style?.position === "absolute" &&
        props.style.visibility === "hidden",
      "DOM ref",
    );
    validate(props.style);
    frame.hasRefs = true;
    return {...rest, __tfMeasure: ref};
  }
  function attach(nodes, inherited = {}) {
    for (let i = nodes.length - 1; i >= 0; --i) {
      const node = nodes[i];
      if (typeof node === "string") continue;
      const style = node.props.style ? {...inherited, ...node.props.style} : inherited;
      const ref = node.props.__tfMeasure;
      if (!ref) {
        attach(node.children, style);
        continue;
      }
      check(refs.has(ref) && !ref.current, "ref");
      for (const child of node.children) {
        check(
          child.tag === "span" &&
            child.props.style?.display === "inline-block" &&
            child.children.every((s) => typeof s === "string"),
          "inline measurement",
        );
        validate(child.props.style, true);
      }
      ref.current = {
        querySelectorAll(selector) {
          const attr = /^\[(data-[a-z\d-]+)\]$/.exec(selector)?.[1];
          check(attr && frame?.effect, "selector");
          return node.children
            .filter((child) => child.props?.[attr] != null)
            .map((child) => {
              const own = child.props.style;
              // Schedule the entire group before the first offsetWidth read.
              const metrics =
                own.width != null
                  ? {widths: [px(own.width)]}
                  : query({...style, ...own}, child.children.join("")).metrics;
              return {
                get offsetWidth() {
                  return Math.round(read(metrics));
                },
              };
            });
        },
      };
      nodes.splice(i, 1);
    }
  }

  function rect(left, top, width, height) {
    return {left, top, width, height, x: left, y: top, right: left + width, bottom: top + height};
  }
  // Registered fonts are already local. Run only the synchronous continuation
  // of a font wait, keeping all document access inside its measurement effect.
  const ready = {
    catch() {
      return ready;
    },
    then(fn) {
      const result = fn();
      check(result == null || result === ready, "asynchronous callback");
      return ready;
    },
  };
  const document = {
    fonts: {ready, load: () => ready},
    createTextNode: (text) => ({textContent: String(text)}),
    createElement(tag) {
      // Permit optional capability detection. No canvas is available.
      if (tag === "canvas") return {getContext: () => null};
      check(tag === "div" || tag === "span", "element");
      return {
        style: {},
        append(...nodes) {
          this.nodes = nodes;
        },
        remove() {
          this.attached = false;
        },
        get offsetWidth() {
          check(this.attached && typeof this.textContent === "string", "offsetWidth");
          return Math.round(read(query(this.style, this.textContent).metrics));
        },
        getBoundingClientRect() {
          check(this.attached && this.nodes, "text bounding box");
          const [text, ...markers] = this.nodes;
          const s = this.style;
          const {metrics, font} = query(s, text.textContent, true);
          const width = read(metrics);
          const [ascent, descent] = metrics.vertical;
          check(!String(s.lineHeight).endsWith("%"), "percentage probe line height");
          const {leading: height, baseline: base} = lineMetrics(s, font.size, metrics.vertical, {
            check,
            scalar,
            px,
          });
          const x = px(s.left ?? 0),
            y = px(s.top ?? 0);
          const baseline = y + base;
          const offsets = metrics.offsets;
          check(offsets?.length === text.textContent.length + 1, "range offsets");
          text.range = (from, to) => {
            check(
              Number.isInteger(from) &&
                Number.isInteger(to) &&
                from >= 0 &&
                to >= from &&
                to < offsets.length &&
                offsets[from] <= offsets[to],
              "range",
            );
            return rect(x + offsets[from], baseline - ascent, offsets[to] - offsets[from], ascent + descent);
          };
          for (const marker of markers) {
            const m = marker.style;
            if (m?.verticalAlign === "baseline" && px(m.width) === 0 && px(m.height) === 0) {
              marker.getBoundingClientRect = () => rect(x + width, baseline, 0, 0);
            } else {
              check(
                m?.position === "absolute" && m.height === "1ex" && Number.isFinite(metrics.xHeight),
                "marker",
              );
              marker.getBoundingClientRect = () =>
                rect(x + px(m.left), y + px(m.top), px(m.width), metrics.xHeight);
            }
          }
          return rect(x, y, width, height);
        },
      };
    },
    body: {
      appendChild(el) {
        const style = el.style;
        check(
          style?.visibility === "hidden" && style.position === "absolute" && style.whiteSpace === "pre",
          "visible or wrapping probe",
        );
        validate(style);
        el.attached = true;
        return el;
      },
    },
    createRange() {
      let text, from, to;
      return {
        setStart(node, offset) {
          text = node;
          from = offset;
        },
        setEnd(node, offset) {
          check(node === text, "multiple text nodes");
          to = offset;
        },
        getBoundingClientRect() {
          check(text?.range, "range before measurement");
          return text.range(from, to);
        },
      };
    },
  };
  const probeDocument = new Proxy(document, {
    get(target, key) {
      check(frame?.effect && Object.hasOwn(target, key), "document property");
      return target[key];
    },
  });
  const browser = {
    get document() {
      check(frame?.effect, "document");
      return probeDocument;
    },
    get getComputedStyle() {
      check(frame?.effect, "getComputedStyle");
      return (el) => {
        check(el?.attached, "getComputedStyle outside probe");
        return {fontWeight: "400", fontStyle: "normal", fontSize: "16px", ...el.style};
      };
    },
  };

  const react = {
    useRef(initial) {
      const ref = React.useRef(initial);
      if (frame) refs.add(ref);
      return ref;
    },
    useState(initial) {
      if (!frame) return React.useState(initial);
      // A component can mount new siblings once widths are known. React's
      // server IDs keep hook slots stable across the passes for this frame.
      const key = React.useId();
      const {state} = frame;
      const [value, set] = React.useState(state.has(key) ? () => state.get(key) : initial);
      state.set(key, value);
      return [
        value,
        (next) => {
          if (!frame?.effect) return set(next);
          check(frame.effect.measured && state === frame.state, "unmeasured state change");
          // Do not commit any updates if another read in the same effect
          // still needs metrics and we have to retry it.
          const updates = frame.effect.updates;
          const prev = updates.has(key) ? updates.get(key) : state.get(key);
          updates.set(key, typeof next === "function" ? next(prev) : next);
        },
      ];
    },
    useLayoutEffect(fn, deps) {
      check(frame && Array.isArray(deps), "useLayoutEffect");
      const handle = deps.find((v) => frame.handles.has(v));
      check(handle && !frame.effects.has(handle), "useLayoutEffect without a render delay");
      const previous = frame.handles.get(handle);
      if (previous) {
        check(
          previous.length === deps.length && deps.every((v, i) => Object.is(v, previous[i])),
          "changing useLayoutEffect dependencies",
        );
      } else {
        frame.effects.set(handle, {fn, deps});
      }
    },
  };
  const remotion = {
    delayRender() {
      check(frame && !frame.effect, "delayRender");
      const handle = {};
      frame.handles.set(handle, false);
      return handle;
    },
    continueRender(handle) {
      check(
        frame?.effect && frame.effect.handle === handle && frame.effect.measured && !frame.effect.continued,
        "continueRender without measurement",
      );
      frame.effect.continued = true;
    },
  };
  function run(render, measure, flush) {
    if (!measure || !flush) return render();
    const session = {measure, handles: new Map(), state: new Map()};
    function pass(attempt) {
      check(attempt < 8, "unstable layout effects");
      frame = session;
      try {
        frame.effects = new Map();
        frame.hasRefs = false;
        const tree = render();
        if (frame.hasRefs) {
          check(frame.handles.size, "ref outside measurement");
          attach(tree);
        }
        if (!frame.effects.size) {
          check(![...frame.handles.values()].includes(false), "unresolved delayRender");
          return tree;
        }
        let missing = false;
        for (const [handle, {fn, deps}] of frame.effects) {
          frame.effect = {handle, updates: new Map()};
          try {
            const cleanup = fn();
            check(frame.effect.continued, "useLayoutEffect did not measure and continueRender");
            if (cleanup != null) {
              check(typeof cleanup === "function", "async useLayoutEffect");
              cleanup();
            }
            frame.handles.set(handle, deps);
            for (const [key, value] of frame.effect.updates) frame.state.set(key, value);
          } catch (e) {
            if (e !== pending) throw e;
            missing = true;
          } finally {
            frame.effect = null;
          }
        }
        if (missing) return flush().then(() => pass(attempt + 1));
      } finally {
        frame = null;
      }
      return pass(attempt + 1);
    }
    return pass(0);
  }
  return {browser, react, remotion, host, run};
}
