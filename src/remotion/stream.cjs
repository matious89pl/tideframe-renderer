// One metadata record followed by one display list per requested frame.
// Respect pipe backpressure even when React outruns the Movie encoder.
async function stream(request, replies) {
  const write = process.stdout.write.bind(process.stdout);
  process.stdout.write = process.stderr.write.bind(process.stderr);
  const send = (value, tag = "") =>
    new Promise((resolve, reject) => {
      const line = tag + JSON.stringify(value) + "\n";
      if (Buffer.byteLength(line) > 16 * 1024 * 1024)
        throw new TideframeError("Frame description exceeds 16 MiB");
      write(line, (err) => (err ? reject(err) : resolve()));
    });
  let current;
  try {
    const assets = await projectPublicDir(request);
    if (request.assetsOnly) {
      await send({data: assets});
      process.exit(0);
    }
    const items = await loadProject(request);
    // Keep compatible timelines adjacent for bounded comparison in Rust.
    if (request.batch)
      items.sort((a, b) => a.width - b.width || a.height - b.height || a.fps - b.fps || a.frames - b.frames);
    const compositions = items.map(({sample, fonts, ...meta}) => meta);
    await send({data: {compositions, assets}});
    if (request.inspect || (!request.batch && items.length !== 1)) process.exit(0);
    for (const {sample, width, height, frames, fonts} of items) {
      const last = request.frame == null ? frames : request.frame + 1;
      // Cache by typography and text, independent of colour, opacity or
      // location. A moving title needs just one round-trip to Core Text.
      const cache = new Map();
      for (let frame = request.frame ?? 0; frame < last; ++frame) {
        current = frame;
        const queries = [],
          pending = [];
        if (cache.size > 2048) cache.clear();
        const measure = (query) => {
          const key = JSON.stringify(query);
          if (!cache.has(key)) {
            const result = {};
            cache.set(key, result);
            queries.push(query);
            pending.push(result);
          }
          return cache.get(key);
        };
        const flush = async () => {
          if (!queries.length) return;
          await send({measure: queries});
          const metrics = JSON.parse((await replies.next()).value);
          pending.forEach((entry, i) => Object.assign(entry, metrics[i]));
          queries.length = pending.length = 0;
        };
        const nodes = await sample(frame, measure, flush);
        const paint = layout(nodes, width, height, fonts, measure);
        await flush();
        const sounds = sample.audio.end();
        if (sounds) await send({audio: sounds});
        // A frame record can go directly to a drawing process without
        // parsing and reserializing all its coordinates in the producer.
        await send(paint(), "F");
      }
    }
  } catch (error) {
    const prefix = current == null ? "" : "Frame " + current + ": ";
    // Project exceptions can contain props, environment values or full source.
    // Report our own feature checks and keep arbitrary exceptions private.
    const known = error instanceof TideframeError;
    const message = known
      ? error.message.split("\n")[0].slice(0, 500)
      : error?.code === "MODULE_NOT_FOUND"
        ? "Missing native evaluation dependency (React, React DOM, Remotion or esbuild)"
        : current == null
          ? "Could not bundle or evaluate this project"
          : "Project component threw during evaluation";
    await send({error: prefix + message, invalid: known && error.invalid === true});
    process.exit(1);
  }
  process.exit(0);
}
