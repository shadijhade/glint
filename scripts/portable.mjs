// Makes Glint-portable.zip, the Glint that keeps its settings in its own folder (docs/portable.md), from a release's setup
// program. 7-Zip unpacks the setup without running it, what belongs to the setup alone is left out, and the .portable file
// goes in. The programs in the zip are the setup's own, byte for byte, so nothing is built or signed again.
//
// The files are at the top of the zip and not in a folder, so that a newer zip unpacks over an older copy. The folder with
// the settings, data, is never in it.
//
// Usage: node scripts/portable.mjs <Glint_x.y.z_x64-setup.exe> [--out <folder>]    (needs 7-Zip)
//   --out   where the zip goes (default: beside the setup)

import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { REPO } from "./lib/project.mjs";

const args = process.argv.slice(2);
const outIndex = args.indexOf("--out");
const outArg = outIndex >= 0 ? args.splice(outIndex, 2)[1] : undefined;
const [setup] = args;
if (!setup || args.length > 1 || (outIndex >= 0 && !outArg)) {
    console.error("Usage: node scripts/portable.mjs <Glint_x.y.z_x64-setup.exe> [--out <folder>]");
    process.exit(2);
}
const zip = join(resolve(outArg ?? dirname(setup)), "Glint-portable.zip");

// NSIS's own folder, and the uninstaller: a Glint with that beside it takes itself for the installed one, which .portable
// doesn't change (crates/glint-core/src/portable.rs). The Scoop manifest takes out the same (package-manifests.mjs).
const SETUP_ONLY = ["$PLUGINSDIR", "uninstall.exe"];
const NEEDED = ["Glint.exe", "rg.exe", "fd.exe", "LICENSE.txt", "THIRD_PARTY_LICENSES.md", "THIRD_PARTY_CRATES.md"];

const stage = mkdtempSync(join(tmpdir(), "glint-portable-"));
process.on("exit", () => rmSync(stage, { recursive: true, force: true }));
const fail = (message) => {
    console.error(`✗ ${message}`);
    process.exit(1);
};

const programs = [join(process.env.ProgramFiles ?? "", "7-Zip", "7z.exe"), "7z", "7zz"];
const sevenZip = programs.find((program) => !spawnSync(program, ["i"]).error);
if (!sevenZip) fail("7-Zip isn't installed: winget install 7zip.7zip");
const run = (...params) => {
    const { error, status, stdout, stderr } = spawnSync(sevenZip, params, { cwd: stage, encoding: "utf8" });
    if (error || status !== 0) fail(`7-Zip ${params[0]}: ${error?.message ?? `${stdout}${stderr}`.trim()}`);
    return stdout;
};

run("x", resolve(setup), "-y");
for (const name of SETUP_ONLY) rmSync(join(stage, name), { recursive: true, force: true });
writeFileSync(
    join(stage, ".portable"),
    `This file makes the Glint beside it portable: its settings are in the folder "data" here.\r\n${REPO}/blob/master/docs/portable.md\r\n`,
);

const names = readdirSync(stage).sort();
const missing = NEEDED.filter((name) => !names.includes(name));
if (missing.length) fail(`${setup} has no ${missing.join(", ")}`);
const foreign = names.filter((name) => name.startsWith("$") || name === "data");
if (foreign.length) fail(`${setup} unpacked to ${foreign.join(", ")}, which has no place in the zip`);

// 7-Zip adds to a zip that is there, which would keep files the setup no longer has.
rmSync(zip, { force: true });
mkdirSync(dirname(zip), { recursive: true });
run("a", "-tzip", "-mx=9", zip, ...names);
run("t", zip);
console.log(`✓ ${zip} (${(statSync(zip).size / 1_000_000).toFixed(1)} MB)\n  ${names.join("\n  ")}`);
