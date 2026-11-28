const fs = require("node:fs");
const path = require("node:path");
const { createRequire } = require("node:module");
const { spawnSync } = require("node:child_process");
const { name } = require("../package.json");

const platform = process.platform + "-" + process.arch;
const suffix = process.platform === "win32" ? ".exe" : "";

function generator() {
  if (process.env.TJS_RS_BIN) return process.env.TJS_RS_BIN;
  const pkg = name + "-" + platform;
  try {
    return require.resolve(pkg + "/bin/" + name + suffix);
  } catch (cause) {
    const root = path.resolve(__dirname, "..");
    const debug = path.join(root, "target", "debug", name + suffix);
    if (fs.existsSync(path.join(root, "Cargo.toml")) && fs.existsSync(debug)) return debug;
    throw new Error("Missing native generator " + pkg + ". Install with optional dependencies enabled on a supported platform.", { cause });
  }
}

function checkerBinary() {
  const fromChecker = createRequire(require.resolve("tsrs/package.json"));
  let pkg = "@tsrs/" + platform;
  if (process.platform === "linux") {
    pkg += process.report.getReport().header.glibcVersionRuntime ? "-gnu" : "-musl";
  }
  const manifest = fromChecker.resolve(pkg + "/package.json");
  return path.join(path.dirname(manifest), "tsrs" + suffix);
}

let installedChecker;
function runNative(args, options) {
  const binary = generator();
  const env = { ...process.env };
  if (!env.TS_RUST_BIN && !args.some(arg => arg === "--checker" || arg.startsWith("--checker="))) {
    installedChecker ??= checkerBinary();
    env.TS_RUST_BIN = installedChecker;
  }
  // The Rust annotation helper starts Node in the caller's working directory.
  env.TJS_RS_TS_NODE = require.resolve("ts-node");
  return spawnSync(binary, args, { ...options, env });
}

module.exports = { runNative };
