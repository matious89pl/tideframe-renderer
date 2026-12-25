// Exercise the actual project bundler, server React renderer and metrics cache.
const {test, after} = require("node:test");
const assert = require("node:assert/strict");
const path = require("node:path");
const fs = require("node:fs");

process.env.NODE_ENV = "production";
const repo = path.resolve(__dirname, "..");
const source = ["react", "audio", "fonts", "measurement", "text", "layout"]
  .map((name) => fs.readFileSync(path.join(repo, "src/remotion", name + ".cjs"), "utf8"))
  .join("\n");
const loadProject = new Function("require", source + "\nreturn loadProject")(require);
fs.mkdirSync(path.join(repo, "build"), {recursive: true});
const root = fs.mkdtempSync(path.join(repo, "build/measure-"));
after(() => fs.rmSync(root, {recursive: true, force: true}));
fs.symlinkSync(path.join(repo, "benchmarks/remotion/node_modules"), path.join(root, "node_modules"));
fs.writeFileSync(path.join(root, "package.json"), '{"type":"module"}');
const entry = path.join(root, "index.tsx");
async function fixture(render) {
  fs.writeFileSync(
    entry,
    `
    import React, {useLayoutEffect, useRef, useState} from 'react';
    import {registerRoot, Still, delayRender, continueRender} from 'remotion';
    const hidden = {position:'absolute', visibility:'hidden', whiteSpace:'pre'};
    const font = {fontFamily:'Arial', fontSize:20, letterSpacing:'-0.05em'};
    ${render}
    registerRoot(() => <Still component={Clip} id="Test" width={300} height={100}/>);
  `,
  );
  const [{sample}] = await loadProject({root, entry});
  return sample;
}

test("batch hidden words and UTF-16 ranges, then rerender once measured", async () => {
  const sample = await fixture(`
    function Words() {
      const ref = useRef(null);
      const [handle] = useState(() => delayRender());
      const [widths, update] = useState([]);
      useLayoutEffect(() => {
        document.fonts.ready.then(() => {
          update(Array.from(ref.current.querySelectorAll('[data-measure]'), n => n.offsetWidth));
          continueRender(handle);
        });
      }, [handle]);
      return <div style={font}>
        <div style={hidden} ref={ref}>
          {['A', 'AV'].map(w => <span key={w} data-measure="yes" style={{display:'inline-block'}}>{w}</span>)}
        </div>
        {widths.join(',')}
      </div>;
    }
    function Line() {
      const [handle] = useState(() => delayRender());
      const [box, setBox] = useState(null);
      useLayoutEffect(() => {
        document.fonts.load('20px Arial').then(() => document.fonts.ready).then(() => {
          const el = document.createElement('div');
          Object.assign(el.style, hidden, font, {lineHeight:'1.5', left:'-20px'});
          const text = document.createTextNode('X💧V');
          const marker = document.createElement('span');
          Object.assign(marker.style, {verticalAlign:'baseline', width:'0', height:'0'});
          const ex = document.createElement('span');
          Object.assign(ex.style, {position:'absolute', width:'1px', height:'1ex', left:'0', top:'0'});
          el.append(text, marker, ex);
          document.body.appendChild(el);
          const line = el.getBoundingClientRect();
          const range = document.createRange();
          range.setStart(text, 1);
          range.setEnd(text, 3);
          const emoji = range.getBoundingClientRect();
          setBox([line.width, line.height, marker.getBoundingClientRect().bottom,
            ex.getBoundingClientRect().height, emoji.left - line.left, emoji.width].join(','));
          el.remove();
          continueRender(handle);
        });
      }, [handle]);
      return <span>{box}</span>;
    }
    const Clip = () => <><Words/><Line/><Line/></>;
  `);
  const cache = new Map();
  const measure = (query) => {
    const key = JSON.stringify(query);
    if (!cache.has(key)) cache.set(key, {});
    return cache.get(key);
  };
  let flushes = 0;
  const flush = async () => {
    ++flushes;
    assert.equal(cache.size, 3);
    for (const [key, metrics] of cache) {
      const {font, strings, ranges} = JSON.parse(key);
      assert.deepEqual(font, {family: "arial", weight: 400, size: 20, tracking: -1});
      metrics.widths = [{A: 8.6, AV: 16.3, "X💧V": 30.25}[strings[0]]];
      if (ranges) Object.assign(metrics, {vertical: [16, 4, 0], offsets: [0, 7, 7, 23, 30.25], xHeight: 9.5});
    }
  };
  for (let i = 0; i < 2; ++i) {
    const nodes = await sample(0, measure, flush);
    assert.deepEqual(
      nodes.map((n) => n.children),
      [["9,16"], ["30.25,30,21,9.5,7,16"], ["30.25,30,21,9.5,7,16"]],
    );
  }
  assert.equal(flushes, 1);
});

test("unrelated effects, visible refs, browser globals and unresolved delays still fail", async () => {
  for (const [code, reason] of [
    ["useLayoutEffect(() => {}, []);", /useLayoutEffect/],
    ["return <div ref={useRef(null)}/>;", /DOM ref/],
    ["return document.title;", /document/],
    [
      `const [h] = useState(delayRender);
      useLayoutEffect(() => {
        const el = document.createElement('span');
        Object.assign(el.style, {position:'absolute', display:'none', visibility:'hidden', whiteSpace:'pre'});
        el.textContent = 'Hi';
        document.body.appendChild(el);
        void el.offsetWidth;
        continueRender(h);
      }, [h]);`,
      /measurement display/,
    ],
    ["const [h] = useState(delayRender); useLayoutEffect(() => document.title, [h]);", /document/],
    ["delayRender();", /delayRender/],
    ["const [h] = useState(delayRender); useLayoutEffect(() => continueRender(h), [h]);", /continueRender/],
  ]) {
    const sample = await fixture(`function Clip() { ${code} return null; }`);
    await assert.rejects(
      async () =>
        sample(
          0,
          () => ({}),
          async () => {},
        ),
      reason,
    );
  }
});
