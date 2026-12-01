// Downloads the bundled search tools (ripgrep and fd) into crates/glint/binaries and verifies them.
//
// crates/glint/binaries/pinned.json lists, for each tool, the official release archive, the archive's SHA-256
// (the digest GitHub shows for the release asset), the program's path inside the archive and the program's own
// SHA-256. The programs themselves are not in git.
//
// Usage: node scripts/fetch-tools.mjs [--check | --pin]
//   (no option)  download each tool that is missing or differs from pinned.json, verify both digests, install it
//   --check      verify only; exit 1 if a tool is missing or differs
//   --pin        for updating a tool: after editing version, url, archiveSha256 and member in pinned.json,
//                download it, verify the archive, and write the program's digest back to pinned.json
//
// Windows only: the archives are zip files, extracted with the tar.exe that Windows ships.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { root } from "./lib/project.mjs";

const dir = join(root, "crates", "glint", "binaries");
const pinnedPath = join(dir, "pinned.json");
const options = process.argv.slice(2);
const unknown = options.filter((o) => o !== "--check" && o !== "--pin");
if (unknown.length || options.length > 1) {
    console.error("Usage: node scripts/fetch-tools.mjs [--check | --pin]");
    process.exit(2);
}
const checkOnly = options.includes("--check");
const pin = options.includes("--pin");

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const tar = process.platform === "win32" ? join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe") : "tar";

/** How many times a download is tried. The waits between tries are 2, 4, 8 and 16 seconds. */
const TRIES = 5;

/**
 * Downloads `url`. A network error or a temporary status is tried again. GitHub's download server sometimes answers
 * 618 ("jwt:expired") for a link that github.com has just made. Each try asks github.com for a new link.
 */
async function get(name, url) {
    for (let attempt = 1; ; attempt++) {
        let problem;
        let temporary = true;
        try {
            const response = await fetch(url, { redirect: "follow" });
            if (response.ok) return Buffer.from(await response.arrayBuffer());
            problem = `returned HTTP ${response.status} ${response.statusText}`.trimEnd();
            temporary = response.status === 408 || response.status === 429 || response.status >= 500;
        } catch (error) {
            // fetch's own message doesn't say why. The cause does.
            problem = `couldn't be downloaded: ${error.cause?.message || error.message}`;
        }
        if (!temporary || attempt === TRIES) throw new Error(`${name}: ${url} ${problem}`);
        const seconds = 2 ** attempt;
        console.log(`${name}: ${url} ${problem}, trying again in ${seconds} seconds`);
        await sleep(seconds * 1000);
    }
}

/** Downloads `tool`'s archive, verifies it, and returns the program's bytes. */
async function download(name, tool) {
    const url = new URL(tool.url);
    if (url.protocol !== "https:" || url.hostname !== "github.com") {
        throw new Error(`${name}: ${tool.url} is not an https://github.com address`);
    }
    const archive = await get(name, tool.url);
    const digest = sha256(archive);
    if (digest !== tool.archiveSha256) {
        throw new Error(`${name}: the archive's SHA-256 is ${digest}, pinned.json has ${tool.archiveSha256}`);
    }
    const work = mkdtempSync(join(tmpdir(), "glint-tools-"));
    try {
        const zip = join(work, "archive.zip");
        writeFileSync(zip, archive);
        execFileSync(tar, ["-xf", zip, "-C", work, tool.member], { stdio: ["ignore", "ignore", "inherit"] });
        return readFileSync(join(work, ...tool.member.split("/")));
    } finally {
        rmSync(work, { recursive: true, force: true });
    }
}

/** Returns false when --check found a tool missing or different. Throws when a download fails verification. */
async function run() {
    const pinned = JSON.parse(readFileSync(pinnedPath, "utf8"));
    let ok = true;
    let repinned = false;
    for (const [name, tool] of Object.entries(pinned.tools)) {
        const target = join(dir, `${name}-x86_64-pc-windows-msvc.exe`);
        const present = existsSync(target);
        if (!pin && present && sha256(readFileSync(target)) === tool.sha256) {
            console.log(`${name} ${tool.version}: present, SHA-256 matches`);
            continue;
        }
        if (checkOnly) {
            console.error(`${name} ${tool.version}: ${present ? "SHA-256 differs from pinned.json" : "missing"}. Run: node scripts/fetch-tools.mjs`);
            ok = false;
            continue;
        }
        const program = await download(name, tool);
        const digest = sha256(program);
        if (pin) {
            repinned ||= digest !== tool.sha256;
            tool.sha256 = digest;
        } else if (digest !== tool.sha256) {
            throw new Error(`${name}: ${tool.member} has SHA-256 ${digest}, pinned.json has ${tool.sha256}`);
        }
        mkdirSync(dir, { recursive: true });
        writeFileSync(target, program);
        console.log(`${name} ${tool.version}: downloaded and verified (${program.length} bytes, SHA-256 ${digest})`);
    }
    if (repinned) {
        writeFileSync(pinnedPath, `${JSON.stringify(pinned, null, 4)}\n`);
        console.log("pinned.json updated");
    }
    return ok;
}

try {
    process.exit((await run()) ? 0 : 1);
} catch (error) {
    console.error(error.message);
    process.exit(1);
}
