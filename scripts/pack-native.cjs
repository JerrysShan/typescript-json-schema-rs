// Run via npm so npm_execpath selects the same CLI on Windows and Unix.
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const root = path.resolve(__dirname, "..");
const pkg = require("../package.json");
const platform = process.platform + "-" + process.arch;
const template = require("../packages/" + platform + "/package.json");
const stage = path.join(root, "target", "npm-stage", platform);
const dist = path.join(root, "target", "npm");
const binary = pkg.name + (process.platform === "win32" ? ".exe" : "");

const arch = { x64: "x86_64", arm64: "aarch64" }[process.arch];
const abi = { darwin: "apple-darwin", linux: "unknown-linux-gnu", win32: "pc-windows-msvc" }[process.platform];
const target = arch + "-" + abi;
const metadata = JSON.parse(execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1", "--locked"]));
const crate = metadata.packages.find(p => p.name === pkg.name);
if (crate.version !== pkg.version || template.version !== pkg.version ||
    pkg.optionalDependencies[template.name] !== pkg.version) {
  throw new Error("Cargo, npm and platform package versions must match");
}
execFileSync("cargo", ["build", "--locked", "--release", "--target", target, "--bin", pkg.name], { stdio: "inherit" });
fs.mkdirSync(path.join(stage, "bin"), { recursive: true });
fs.mkdirSync(dist, { recursive: true });
fs.copyFileSync(path.join(metadata.target_directory, target, "release", binary), path.join(stage, "bin", binary));
fs.cpSync(path.join(root, "licenses"), path.join(stage, "licenses"), { recursive: true });
const native = {
  name: template.name, version: pkg.version,
  repository: pkg.repository,
  os: [process.platform], cpu: [process.arch], files: ["bin/" + binary, "licenses"],
};
if (process.platform === "linux") native.libc = ["glibc"];
fs.writeFileSync(path.join(stage, "package.json"), JSON.stringify(native, null, 2) + "\n");
execFileSync(process.execPath, [process.env.npm_execpath, "pack", "--pack-destination", dist], {
  cwd: stage, stdio: "inherit",
});
