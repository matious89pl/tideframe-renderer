// Read the same root config and asset base as Remotion 4 without launching
// its CLI or executing a second project entry. A dynamic config can select
// entirely different media, so defer it to the browser instead of guessing.
async function projectPublicDir({root}) {
  const fs = require("node:fs");
  const path = require("node:path");
  const {createRequire} = require("node:module");
  for (const ext of ["ts", "js"]) {
    let source;
    try {
      source = fs.readFileSync(path.join(root, "remotion.config." + ext), "utf8");
    } catch (error) {
      if (error.code === "ENOENT") continue;
      throw new TideframeError("Could not read the Remotion config");
    }
    let parse;
    try {
      const project = createRequire(path.join(root, "package.json"));
      // A native-only checkout can supply the parser directly. In a
      // nested installation it may be visible only from the CLI package.
      try {
        parse = project("@babel/parser").parse;
      } catch (error) {
        if (error.code !== "MODULE_NOT_FOUND") throw error;
        const cli = createRequire(project.resolve("@remotion/cli/config"));
        parse = cli("@babel/parser").parse;
      }
    } catch {
      throw new TideframeError(
        "Reading Remotion config requires @babel/parser in the project or @remotion/cli",
      );
    }
    let statements;
    try {
      statements = parse(source, {
        sourceType: "unambiguous",
        plugins: ext === "ts" ? ["typescript"] : [],
      }).program.body;
    } catch {
      throw new TideframeError("Could not parse the Remotion config");
    }
    return path.resolve(root, staticPublicDir(statements) || "public");
  }
  return path.join(root, "public");
}

function staticPublicDir(statements) {
  const unsupported = () => {
    throw new TideframeError(
      "Unsupported dynamic Remotion config. Use a literal Config.setPublicDir() or the Remotion engine",
    );
  };
  const moduleName = "@remotion/cli/config";
  const bindings = new Set();
  const constants = new Map();
  function literal(node) {
    if (node?.type === "NullLiteral") return null;
    if (["StringLiteral", "NumericLiteral", "BooleanLiteral"].includes(node?.type)) return node.value;
    if (node?.type === "TemplateLiteral" && !node.expressions.length) return node.quasis[0].value.cooked;
    if (node?.type === "Identifier" && constants.has(node.name)) return constants.get(node.name);
    if (node?.type === "TSAsExpression") return literal(node.expression);
    unsupported();
  }
  let directory = null;
  for (const statement of statements) {
    if (statement.type === "EmptyStatement") continue;
    if (statement.type === "ImportDeclaration") {
      if (statement.importKind === "type") continue;
      if (statement.source.value !== moduleName) unsupported();
      for (const spec of statement.specifiers) {
        if (spec.importKind !== "type" && spec.imported?.name === "Config") bindings.add(spec.local.name);
      }
      continue;
    }
    if (statement.type === "VariableDeclaration" && statement.kind === "const") {
      for (const {id, init} of statement.declarations) {
        if (id.type === "Identifier") {
          constants.set(id.name, literal(init));
          continue;
        }
        // CommonJS: const {Config} = require("@remotion/cli/config")
        const [prop] = id.properties ?? [];
        if (
          id.type !== "ObjectPattern" ||
          id.properties.length !== 1 ||
          prop.computed ||
          prop.key?.name !== "Config" ||
          prop.value?.type !== "Identifier" ||
          init?.type !== "CallExpression" ||
          init.callee.name !== "require" ||
          init.arguments.length !== 1 ||
          init.arguments[0].value !== moduleName
        )
          unsupported();
        bindings.add(prop.value.name);
      }
      continue;
    }
    const call = statement.expression;
    const member = call?.callee;
    if (
      statement.type !== "ExpressionStatement" ||
      call.type !== "CallExpression" ||
      member.type !== "MemberExpression" ||
      member.computed ||
      !bindings.has(member.object.name)
    )
      unsupported();
    const method = member.property.name;
    // The export command pins geometry and timing. Neither those overrides
    // nor simple encoding/Studio settings change the staticFile base.
    if (!/^(?:set[A-Z]\w*|override(?:Width|Height|Duration|Fps))$/.test(method)) unsupported();
    const args = call.arguments.map(literal);
    if (method === "setPublicDir") {
      const [dir] = args;
      if (args.length !== 1 || (dir !== null && (typeof dir !== "string" || dir.includes("\0"))))
        unsupported();
      directory = dir;
    }
  }
  return directory;
}
