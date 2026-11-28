// JavaScript calling convention for applications migrating from typescript-json-schema.
// Schema generation, declaration lookup and reference traversal run in the Rust binary.
const fs = require("node:fs");
const path = require("node:path");
const { runNative } = require("./native.cjs");
const regexRequire = (value) =>
  /^(\s+)?require\(('@?[a-zA-Z0-9./_-]+'|"@?[a-zA-Z0-9./_-]+")\)(\.([a-zA-Z0-9_$]+))?(\s+|$)/.exec(
    value,
  );
const getDefaultArgs = () => ({
  ref: true,
  aliasRef: false,
  required: false,
  noExtraProps: false,
  topRef: false,
});
function getProgramFromFiles(files, options = {}) {
  return { files, options };
}
function programFromConfig(config, files) {
  return { config, files };
}
function run(program, name, settings, extra = []) {
  // Keep tsconfig inheritance for root-file restrictions, and pass multiple
  // roots and compiler options to the native checker as one program.
  const options = program.options || {};
  if (
    program.files &&
    (program.files.length !== 1 ||
      program.config ||
      Object.keys(options).some((k) => k !== "strictNullChecks"))
  ) {
    const dir = fs.mkdtempSync(
      path.join(require("node:os").tmpdir(), "tjs-program-"),
    );
    try {
      const config = path.join(dir, "tsconfig.json");
      fs.writeFileSync(
        config,
        JSON.stringify({
          extends: program.config && path.resolve(program.config),
          compilerOptions: program.config
            ? options
            : { strict: false, target: "es2020", types: [], ...options },
          files: program.files.map((f) => path.resolve(f)),
          include: [],
        }),
      );
      return run({ config }, name, settings, extra);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  }
  const input = program.files?.length === 1 ? program.files[0] : program.config;
  if (!input) throw new Error("Expected a TypeScript project or root file");
  const argv = [input, name, ...extra];
  if (program.options?.strictNullChecks) argv.push("--strictNullChecks");
  const optionNames = {
    ref: "refs",
    aliasRef: "aliasRefs",
    typeOfKeyword: "useTypeOfKeyword",
    rootFilesOnly: "root-files-only",
  };
  for (const [key, value] of Object.entries(settings)) {
    if (key === "strictNullChecks" || key === "out") continue;
    const option = "--" + (optionNames[key] || key);
    if (key === "ref") {
      argv.push(option, String(value));
      continue;
    }
    if (value === true) argv.push(option);
    else if (typeof value === "string") argv.push(option, value);
    else if (Array.isArray(value) && value.length) argv.push(option, ...value);
  }
  const processResult = runNative(argv, {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (processResult.error) throw processResult.error;
  if (processResult.status !== 0)
    throw new Error(processResult.stderr.trim() || "Generation failed");
  return JSON.parse(processResult.stdout);
}
class JsonSchemaGenerator {
  constructor(program, settings = {}) {
    this.program = program;
    this.settings = settings;
    this.overrides = new Map();
  }
  setSchemaOverride(name, schema) {
    this.overrides.set(name, structuredClone(schema));
  }
  getSymbols(type) {
    return run(this.program, "*", this.settings, ["--list-symbols"]).filter(
      (s) => !type || s.typeName === type,
    );
  }
  getUserSymbols() {
    return this.getSymbols().map((s) => s.name);
  }
  getSchemaForSymbol(name, includeRefs = true, includeAll = false) {
    const extra = [];
    if (this.overrides.size) {
      extra.push("--overrides", JSON.stringify(Object.fromEntries(this.overrides)));
      if (includeAll) extra.push("--include-all-overrides");
    }
    const result = run(this.program, name, this.settings, extra);
    if (!includeRefs) delete result.definitions;
    return result;
  }
}
function buildGenerator(program, settings) {
  return new JsonSchemaGenerator(program, settings);
}
function generateSchema(program, type, settings, files, generator) {
  return (
    generator ||
    buildGenerator(program, { ...settings, rootFilesOnly: !!files })
  ).getSchemaForSymbol(type);
}
async function exec(input, type, settings = {}) {
  let result;
  try {
    result = run({ config: input }, type, settings);
  } catch (cause) {
    if (
      !/no files match|opening config |No such file or directory|TypeScript get\w+Diagnostics/.test(
        cause.message,
      )
    )
      throw cause;
    throw new Error(
      "No output definition. Probably caused by errors prior to this?",
      { cause },
    );
  }
  const text = JSON.stringify(result, null, 4) + "\n\n";
  if (settings.out) {
    fs.mkdirSync(path.dirname(settings.out), { recursive: true });
    fs.writeFileSync(settings.out, text);
  } else process.stdout.write(text);
}
module.exports = {
  ts: require("typescript"),
  regexRequire,
  getDefaultArgs,
  getProgramFromFiles,
  programFromConfig,
  JsonSchemaGenerator,
  buildGenerator,
  generateSchema,
  exec,
};
