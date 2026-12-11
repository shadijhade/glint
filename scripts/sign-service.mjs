// Signs the instant search service, so an installed one takes it in place of itself without administrator
// approval (crates/glint-index/src/update.rs): the update key's minisign signature of the exe, the version
// sealed in the signature, then checked by the service executable itself, as an installed service checks an
// update. The same bytes are signed under each name the service has gone by (crates/glint-index/src/names.rs),
// into a signature beside the exe named after it: glint-index.exe.sig, and shadui-index.exe.sig for a service still
// under the former names, which takes the update as shadui-index.exe and moves to the current names.
// release.mjs signs the service it packs in the installer; msix.mjs the Store package's copy.
//
// Usage: node scripts/sign-service.mjs [path\to\glint-index.exe] [--copy-to path\to\glint-index.exe.sig]
//   (by default the build's, in the Cargo target folder: target\ui\release, or debug with --debug)
//   --copy-to: the signatures go there too, the former names' beside it (where the installer takes them from)
// The key and its password: TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD (update-key.mjs).
// With GLINT_UPDATE_PUBKEY set (a dry run with a throwaway key) the service, which trusts the committed key only,
// can't check the signatures itself: they are checked here with the key that made them, and the result says so.

import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { checkSignature, signatureOf, trustedComment } from "./lib/minisign.mjs";
import { targetDir, updatePubkey, usesCommittedPubkey, workspaceVersion } from "./lib/project.mjs";
import { unlockUpdateKey } from "./update-key.mjs";

/** The service executable's name, and the one it had before (crates/glint-index/src/names.rs). */
export const SERVICE_EXE = "glint-index.exe";
export const FORMER_SERVICE_EXE = "shadui-index.exe";

/**
 * Signs `exe` (a build of the service) under both names, into glint-index.exe.sig and shadui-index.exe.sig beside it,
 * and checks each signature; returns what the checks said, throws why not.
 */
export async function signService(exe) {
    if (!existsSync(exe)) throw new Error(`${exe} wasn't built`);
    const version = workspaceVersion();
    const signatures = [SERVICE_EXE, FORMER_SERVICE_EXE].map((name) => ({ name, path: join(dirname(exe), `${name}.sig`) }));
    const removeAll = () => {
        for (const { path } of signatures) rmSync(path, { force: true });
    };
    removeAll();
    const key = unlockUpdateKey();
    for (const { name, path } of signatures) writeFileSync(path, await signatureOf(exe, key, { trusted: trustedComment(name, version) }));
    if (!usesCommittedPubkey()) {
        // The service trusts the committed key, so only the signatures themselves can be checked, with the key given.
        for (const { name, path } of signatures) {
            const result = checkSignature(readFileSync(exe), readFileSync(path, "utf8"), updatePubkey());
            if (result.problems.length || result.comment.version !== version || result.comment.file !== name) {
                removeAll();
                throw new Error(`The service's signature as ${name} doesn't hold: ${result.problems.join("; ") || result.trusted}`);
            }
        }
        return `${exe} is signed with GLINT_UPDATE_PUBKEY's key for ${version}, as ${SERVICE_EXE} and as ${FORMER_SERVICE_EXE}. (The service itself trusts crates/glint-index/update-pubkey.txt, so no installed service takes this one: a dry run.)`;
    }
    // The key that signed it must be the one the service trusts (crates/glint-index/update-pubkey.txt).
    const said = [];
    for (const { name, path } of signatures) {
        const check = spawnSync(exe, ["verify-update", exe, path, "--as", name], { encoding: "utf8" });
        if (check.error || check.status !== 0) {
            removeAll();
            throw new Error(`The service doesn't take its signature as ${name}: ${(check.stderr || check.stdout || check.error?.message || "").trim()}`);
        }
        said.push(check.stdout.trim());
    }
    return said.join("\n  ");
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
    const args = process.argv.slice(2);
    const copyTo = args.includes("--copy-to") ? resolve(args.splice(args.indexOf("--copy-to"), 2)[1]) : undefined;
    const debug = args.includes("--debug");
    const exe = resolve(args.find((a) => !a.startsWith("--")) ?? join(targetDir(), debug ? "debug" : "release", SERVICE_EXE));
    try {
        console.log(`✓ ${await signService(exe)}`);
        if (copyTo) {
            copyFileSync(join(dirname(exe), `${SERVICE_EXE}.sig`), copyTo);
            copyFileSync(join(dirname(exe), `${FORMER_SERVICE_EXE}.sig`), join(dirname(copyTo), `${FORMER_SERVICE_EXE}.sig`));
        }
    } catch (e) {
        console.error(`\n✗ Couldn't sign the instant search service: ${e.message}`);
        process.exit(1);
    }
}
