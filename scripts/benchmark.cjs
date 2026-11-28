// Benchmark the published CLI entry points installed under target/benchmark.
const { isDeepStrictEqual } = require("node:util");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { performance } = require("node:perf_hooks");

const root = path.resolve(__dirname, "..");
const modules = path.join(root, "target/benchmark/node_modules");
const tools = ["typescript-json-schema-rs", "typescript-json-schema"].map(name => {
  const dir = path.join(modules, name);
  const pkg = require(path.join(dir, "package.json"));
  return { name, version: pkg.version, bin: path.join(dir, pkg.bin[name]) };
});
const env = { ...process.env };
delete env.TJS_RS_BIN;
delete env.TS_RUST_BIN;
const warmups = 2;
const samples = 8;

function benchmark(cwd, symbol) {
  const times = tools.map(() => []);
  for (let round = 0; round < warmups + samples; round++) {
    const schemas = [];
    for (const i of (round % 2 === 0 ? [0, 1] : [1, 0])) {
      const start = performance.now();
      const stdout = execFileSync(process.execPath, [
        tools[i].bin, "tsconfig.json", symbol, "--required", "--noExtraProps",
      ], { cwd, env, maxBuffer: 32 * 1024 * 1024 });
      const elapsed = performance.now() - start;
      if (round >= warmups) times[i].push(elapsed);
      schemas[i] = JSON.parse(stdout);
    }
    if (!isDeepStrictEqual(schemas[0], schemas[1])) {
      console.log(JSON.stringify({ symbol, status: "Schema mismatch; timing excluded" }));
      return;
    }
  }
  const medians = times.map(values => {
    const sorted = [...values].sort((a, b) => a - b);
    const mid = sorted.length / 2;
    return (sorted[mid - 1] + sorted[mid]) / 2;
  });
  console.log(JSON.stringify({ symbol, timesMs: times, medianMs: medians, speedup: medians[1] / medians[0] }));
}

const work = fs.mkdtempSync(path.join(os.tmpdir(), "tjs-benchmark-"));
try {
  console.log(process.version, process.platform, process.arch, tools.map(t => t.name + "@" + t.version).join(", "));
  const compilerOptions = { strict: true, target: "es2020", lib: ["es2020"], types: [] };
  function configure(files) {
    fs.writeFileSync(path.join(work, "tsconfig.json"), JSON.stringify({ compilerOptions, files }));
  }
  for (const file of ["models.ts", "api.ts"]) {
    fs.copyFileSync(path.join(root, "tests/fixtures", file), path.join(work, file));
  }
  configure(["models.ts"]);
  benchmark(work, "Person");
  configure(["models.ts", "api.ts"]);
  benchmark(work, "Response");

  fs.writeFileSync(path.join(work, "feed.ts"), [
    'import type { Page, Person, Tree } from "./models";',
    "export interface Feed { data: Page<Person>; tree: Tree<number> }",
  ].join("\n"));
  configure(["models.ts", "feed.ts"]);
  benchmark(work, "Feed");

  const models = [];
  const fields = [];
  for (let i = 0; i < 250; i++) {
    models.push(`export interface Model${i} { id: number; name: string; enabled?: boolean }`);
    fields.push(`m${i}: Model${i}`);
  }
  models.push(`export interface Catalog { ${fields.join("; ")} }`);
  fs.writeFileSync(path.join(work, "catalog.ts"), models.join("\n"));
  configure(["catalog.ts"]);
  benchmark(work, "Catalog");
} finally {
  fs.rmSync(work, { recursive: true, force: true });
}
