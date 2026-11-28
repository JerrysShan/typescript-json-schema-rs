# typescript-json-schema-rs

[简体中文](./README.zh-CN.md)

Generate Draft-07 JSON Schema from TypeScript declarations. The CLI, Node.js API and Rust library use the same Rust generator, with tsrs resolving types across your project.

## Quick start

Use Node.js 20 or later and keep npm optional dependencies enabled so npm can install the native binaries. The release targets are macOS, Windows and Linux (glibc), each on x64 and arm64.

```sh
npm install typescript-json-schema-rs
```

Create a file named `user.ts`:

```ts
export interface User {
  /** Display name */
  name: string;
  email?: string;
}
```

Generate a schema for `User`:

```sh
npx typescript-json-schema-rs user.ts User --required --noExtraProps --out user.schema.json
```

In `user.schema.json`, both properties have type `string`, only `name` is required, and extra properties are rejected. Omit `--out` to print the schema to stdout.

## Features

- **Project inputs.** Pass a single TypeScript file, a quoted glob or a `tsconfig.json`. Select a declaration by name, use a qualified name such as `Contract.Model`, or pass `"*"` to generate all declarations.
- **Type resolution.** Generate schemas for literals, enums, discriminated unions, intersections, tuples, generic instances and inherited class members. Cross-file and recursive references use Draft-07 definitions and `$ref`.
- **Schema options.** Enable `--required` to mark non-optional properties and `--noExtraProps` to close objects without index signatures. Both are off by default. Use `--topRef` for a root reference or `--aliasRefs` to share named alias definitions.
- **JSDoc annotations.** Comments supply descriptions. Tags such as `@minLength` add validation constraints, and `@ignore` excludes a member. For annotations that load values with `require(...)`, use `--tsNodeRegister` when the referenced module is TypeScript.

To generate the same schema from Node.js:

```js
const { getProgramFromFiles, generateSchema } = require("typescript-json-schema-rs");

const program = getProgramFromFiles(["user.ts"]);
const schema = generateSchema(program, "User", { required: true, noExtraProps: true });
console.log(JSON.stringify(schema, null, 2));
```

## Development guide

### Build and test

From the repository root, use a stable Rust toolchain, Node.js and npm. The first upstream test run uses `curl` and `tar` to download and extract the pinned sources from GitHub.

```sh
npm ci
cargo run -- tests/fixtures/tsconfig.json Response --required
cargo test --locked
npm run test:upstream
cargo clippy --locked --all-targets -- -D warnings
```

The upstream suite runs all 146 original tests against this project's Rust generator through its Node.js binding. Inputs, settings, expected schemas and assertions come from commit `9ec6bfce`. The checker is pinned to `tsrs@7.1.0-beta.tsrs5`. [Upstream tests](https://github.com/YousefED/typescript-json-schema/tree/9ec6bfce595a7b96d18a11ac12bed3f155f97bf2/test)

For Rust callers, import `typescript_json_schema_rs::{generate_schema, Settings}` and pass the input path, declaration name and settings to `generate_schema`. To select a checker explicitly, set `TS_RUST_BIN` to its executable and keep its bundled standard library alongside it. The npm CLI and Node.js API also accept `TJS_RS_BIN` to select a generator binary.

### CLI performance

On this machine, a fresh CLI process generated the small `Person` schema in 112 ms versus 661 ms upstream. When the root referenced 250 distinct models, the gap narrowed to 648 ms versus 706 ms. The table compares published npm packages. [Upstream source for typescript-json-schema 0.68.0](https://github.com/YousefED/typescript-json-schema/tree/9ec6bfce595a7b96d18a11ac12bed3f155f97bf2)

| Input | typescript-json-schema-rs 0.1.0 | typescript-json-schema 0.68.0 | Upstream time / Rust time |
|---|---:|---:|---:|
| `Person` · one annotated string property | 112 ms | 661 ms | 5.88× |
| `Feed` · cross-file `Page<Person>` and recursive `Tree<number>` | 135 ms | 762 ms | 5.64× |
| `Catalog` · synthetic root referencing 250 three-field interfaces | 648 ms | 706 ms | 1.09× |

**Method.** macOS 14.6.1 x64, Intel Core i7-9750H, 32 GiB RAM, Node.js 25.9.0. Both CLIs used the same strict ES2020 project and `--required --noExtraProps`. Each measurement covers process startup through JSON output, including type checking. Each CLI ran twice to warm the filesystem cache, then eight times per input in alternating order. Ratios use the unrounded median times. This measures one-shot CLI latency. A long-lived Node.js generator that reuses a compiled program has a different cost profile.

The runner checks parsed JSON for deep equality outside the timed interval. It also probes the repository’s `Response` fixture: for `metrics: Record<string, number>`, the Rust schema accepts numeric values under arbitrary keys, while the upstream schema rejects nonempty maps with these options. The runner reports the mismatch and excludes this fixture from the timing table.

To reproduce from a source checkout, install the two releases in an isolated directory and run the benchmark. The script prints every measured time in milliseconds.

```sh
npm install --prefix ./target/benchmark typescript-json-schema-rs@0.1.0 typescript-json-schema@0.68.0
node scripts/benchmark.cjs
```

### Test and publish npm packages

Build and install the tarballs for your current platform in a temporary consumer project, then exercise the installed CLI and run the full upstream suite against the installed Node.js API:

```sh
npm run pack:native
npm pack --workspaces=false --pack-destination target/npm
npm run test:packed
```

For a release, synchronize the versions in Cargo, the root npm manifest, the six platform templates in `packages/*` and the root `optionalDependencies`. Update both lockfiles. Configure the GitHub Actions secret `NPM_TOKEN` with CI publishing access to all seven packages.

Run the **npm release** workflow manually to build and test all six targets. Pushing a matching version tag (for example, `v0.1.0`) also publishes the six platform packages, followed by the main package. If publication is interrupted, rerun the failed job in the same workflow run to reuse the tested archives. The release script checks the integrity of already published archives before continuing.
