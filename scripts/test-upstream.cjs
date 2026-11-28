// Execute the pinned, unmodified upstream test sources against our Node binding.
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync, spawnSync } = require("node:child_process");
const ts = require("typescript");
const root = path.resolve(__dirname, "..");
const revision = "9ec6bfce595a7b96d18a11ac12bed3f155f97bf2";
const dir = path.join(root, "target", "upstream", revision);
const archive = path.join(path.dirname(dir), revision + ".tar.gz");
fs.mkdirSync(dir, { recursive: true });
if (!fs.existsSync(path.join(dir, ".extracted"))) {
  execFileSync("curl", [
    "-fLsS",
    "--retry",
    "3",
    "-o",
    archive,
    "https://codeload.github.com/YousefED/typescript-json-schema/tar.gz/" +
      revision,
  ]);
  execFileSync("tar", ["xzf", archive, "--strip-components=1", "-C", dir]);
  fs.writeFileSync(path.join(dir, ".extracted"), revision);
}
if (!process.env.TJS_TEST_BINDING) {
  execFileSync(
    "cargo",
    ["build", "--locked", "--bin", "typescript-json-schema-rs"],
    { cwd: root, stdio: "inherit" },
  );
}
const dist = path.join(dir, "dist");
fs.mkdirSync(path.join(dist, "test"), { recursive: true });
const binding = process.env.TJS_TEST_BINDING || path.join(root, "bindings", "index.cjs");
fs.writeFileSync(
  path.join(dist, "typescript-json-schema.js"),
  "module.exports=require(" + JSON.stringify(binding) + ");",
);
const tests = fs
  .readdirSync(path.join(dir, "test"))
  .filter((f) => f.endsWith(".test.ts"))
  .sort()
  .map((file) => {
    const source = fs.readFileSync(path.join(dir, "test", file), "utf8");
    const js = ts.transpileModule(source, {
      compilerOptions: {
        target: ts.ScriptTarget.ES2020,
        module: ts.ModuleKind.CommonJS,
        esModuleInterop: true,
      },
    }).outputText;
    const output = path.join(dist, "test", file.replace(/\.ts$/, ".js"));
    fs.writeFileSync(output, js);
    return output;
  });
const result = spawnSync(
  process.execPath,
  [
    require.resolve("mocha/bin/mocha.js"),
    "--timeout",
    "5000",
    ...process.argv.slice(2),
    ...tests,
  ],
  { stdio: "inherit", cwd: dir },
);
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
