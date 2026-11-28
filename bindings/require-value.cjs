// Arguments and filenames are passed as data, never interpolated into code.
const { createRequire } = require("node:module");
const path = require("node:path");
const [source, specifier, member, register] = process.argv.slice(1);
if (register === "true") {
  require(process.env.TJS_RS_TS_NODE || "ts-node").register({
    transpileOnly: true,
    skipProject: true,
    compilerOptions: { module: "CommonJS", moduleResolution: "Node" },
  });
}
const load = createRequire(path.resolve(source));
const moduleValue = load(specifier === "." ? path.resolve(source) : specifier);
const value = moduleValue[member || "default"];
if (value === undefined || typeof value === "function")
  throw new Error("Expected a JSON value from " + specifier);
process.stdout.write(JSON.stringify(value));
