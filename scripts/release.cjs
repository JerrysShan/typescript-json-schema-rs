// Publish the tested archives, including when resuming a partial release.
const fs = require("node:fs");
const path = require("node:path");
const { createHash } = require("node:crypto");
const { execFileSync } = require("node:child_process");
const pkg = require("../package.json");

async function publish() {
  const args = process.argv.slice(2);
  if (args.some(arg => arg !== "--dry-run")) throw new Error("Supported option: --dry-run");
  const registry = "https://registry.npmjs.org";
  const tag = process.env.GITHUB_REF_TYPE === "tag" && process.env.GITHUB_REF_NAME;
  if (tag && tag !== "v" + pkg.version) throw new Error("Tag must match v" + pkg.version);
  const distTag = pkg.version.includes("-") ? pkg.version.split("-")[1].split(".")[0] : "latest";
  const archives = [...Object.keys(pkg.optionalDependencies), pkg.name].map(name => {
    const file = path.resolve("target", "npm", name + "-" + pkg.version + ".tgz");
    const data = fs.readFileSync(file);
    return { name, file, integrity: "sha512-" + createHash("sha512").update(data).digest("base64") };
  });
  for (const { name, file, integrity } of archives) {
    const response = await fetch(registry + "/" + name + "/" + pkg.version);
    if (response.ok) {
      const existing = await response.json();
      if (existing.dist.integrity !== integrity) throw new Error("Published archive differs for " + name);
      console.log("Already published", name, pkg.version);
      continue;
    }
    if (response.status !== 404) throw new Error(name + " registry lookup returned " + response.status);
    execFileSync(process.execPath, [process.env.npm_execpath, "publish", file, "--registry", registry, "--access", "public", "--tag", distTag, ...args], { stdio: "inherit" });
  }
}
publish().catch(error => { console.error(error.message); process.exitCode = 1; });
