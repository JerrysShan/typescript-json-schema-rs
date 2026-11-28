const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const pkg = require("../package.json");
const root = path.resolve(__dirname, "..");
const dist = path.join(root, "target", "npm");
const temp = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "tjs-npm-")));
const platform = process.platform + "-" + process.arch;
const npm = process.env.npm_execpath;
const env = { ...process.env };
delete env.TJS_RS_BIN;
delete env.TS_RUST_BIN;

try {
  const tarballs = [pkg.name, pkg.name + "-" + platform].map(name =>
    path.join(dist, name + "-" + pkg.version + ".tgz"));
  fs.writeFileSync(path.join(temp, "package.json"), '{"private":true}\n');
  execFileSync(process.execPath, [npm, "install", "--no-audit", "--no-fund", ...tarballs], {
    cwd: temp, env, stdio: "inherit",
  });
  fs.writeFileSync(path.join(temp, "model.ts"), "export interface Model { name: string }\n");
  const result = execFileSync(process.execPath, [npm, "exec", "--offline", "--", pkg.name, "model.ts", "Model", "--required"], { cwd: temp, env });
  assert.deepEqual(JSON.parse(result).required, ["name"]);
  const consumer = require("node:module").createRequire(path.join(temp, "package.json"));
  const binding = consumer.resolve(pkg.name);
  assert.ok(binding.startsWith(path.join(temp, "node_modules") + path.sep));
  execFileSync(process.execPath, [path.join(root, "scripts", "test-upstream.cjs")], {
    cwd: root, env: { ...env, TJS_TEST_BINDING: binding }, stdio: "inherit",
  });
} finally {
  fs.rmSync(temp, { recursive: true, force: true });
}
