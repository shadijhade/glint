// Signs the program that is a plugin's code (plugin.json's `native`), so that Glint runs it
// (crates/glint-core/src/plugins/native.rs): the update key's minisign signature of the exe, written into the
// plugin's plugin.json as `native.sig`. Its trusted comment says whose program it is, `file:<id>/<exe>@<version>`,
// and has no `version:`, so that it is never taken for an update of Glint or of its search service, nor one of
// those for a plugin's program. Only Glint's own plugins have a program: nobody else has the key.
//
// Usage: node scripts/sign-plugin.mjs <the plugin's folder> [--dev]
//   The folder's name is the plugin's id. Its plugin.json names the program (`native.exe`) and the `version`,
//   and the program lies in the folder already. Signing comes last: any change to the program, the id or the
//   version afterwards needs a new signature.
// The key and its password: TAURI_SIGNING_PRIVATE_KEY and TAURI_SIGNING_PRIVATE_KEY_PASSWORD (update-key.mjs).
//   --dev: with a key of this checkout's own in place of it (kept in the Cargo target folder), for trying a program
//   that was just built. A debug build of Glint trusts that key when GLINT_PLUGIN_NATIVE_KEY has its public half,
//   which is printed here. A release build never does.

import { createPrivateKey, createPublicKey, randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { checkSignature, publicKeyText, signatureOf } from "./lib/minisign.mjs";
import { targetDir, updatePubkey } from "./lib/project.mjs";
import { unlockUpdateKey } from "./update-key.mjs";

/** How an Ed25519 key begins as PKCS#8, before its 32 bytes. */
const PKCS8_SEED = Buffer.from("302e020100300506032b657004220420", "hex");

/** The file with the seed of this checkout's own key. */
const devKeyFile = () => join(targetDir(), "plugin-dev-key");

/** A key of this checkout's own, made at its first use. It signs nothing that a release build of Glint runs. */
export function devKey() {
    const file = devKeyFile();
    if (!existsSync(file)) {
        mkdirSync(targetDir(), { recursive: true });
        writeFileSync(file, randomBytes(40).toString("hex"));
    }
    const bytes = Buffer.from(readFileSync(file, "utf8").trim(), "hex");
    if (bytes.length !== 40) throw new Error(`${file} isn't a key of this script's. Delete it to get a new one`);
    const privateKey = createPrivateKey({ key: Buffer.concat([PKCS8_SEED, bytes.subarray(8)]), format: "der", type: "pkcs8" });
    const publicKey = createPublicKey(privateKey).export({ format: "der", type: "spki" }).subarray(-32);
    return { keyId: bytes.subarray(0, 8), publicKey, privateKey };
}

/** What the signature of the program `exe` of the plugin `id` in this `version` says in its trusted comment. */
export const trustedOf = (id, exe, version, now = Date.now()) => `timestamp:${Math.floor(now / 1000)}\tfile:${id}/${exe}@${version}`;

/**
 * Signs the program of the plugin in `folder` with `key` and writes the signature into its plugin.json. Returns
 * { id, exe, version, signature }; throws why not.
 */
export async function signPlugin(folder, key) {
    const id = basename(resolve(folder));
    const manifestPath = join(folder, "plugin.json");
    if (!existsSync(manifestPath)) throw new Error(`${folder} has no plugin.json`);
    const text = readFileSync(manifestPath, "utf8");
    const manifest = JSON.parse(text);
    const exe = manifest.native?.exe;
    const version = manifest.version;
    if (typeof exe !== "string" || !/^[^\\/:]+\.exe$/i.test(exe)) throw new Error("plugin.json names no program: `native.exe`");
    if (!/^\d+\.\d+\.\d+$/.test(version ?? "")) throw new Error("plugin.json has no `version` of three numbers");
    const program = join(folder, exe);
    if (!existsSync(program)) throw new Error(`${program} isn't there: build it and put it in the folder first`);
    const signature = await signatureOf(program, key, { trusted: trustedOf(id, exe, version), untrusted: "signature of a plugin's program" });
    const check = checkSignature(readFileSync(program), signature, publicKeyText(key));
    if (check.problems.length || check.comment.file !== `${id}/${exe}@${version}` || check.comment.version !== undefined) {
        throw new Error(`The signature doesn't hold: ${check.problems.join("; ") || check.trusted}`);
    }
    // As it is written, but for the one value.
    const written = /("native"\s*:\s*\{[^{}]*?"sig"\s*:\s*)"(?:[^"\\]|\\.)*"/s;
    const signed = written.test(text)
        ? text.replace(written, (_, before) => `${before}${JSON.stringify(signature)}`)
        : `${JSON.stringify({ ...manifest, native: { exe, sig: signature } }, undefined, 4)}\n`;
    writeFileSync(manifestPath, signed);
    return { id, exe, version, signature };
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
    const args = process.argv.slice(2);
    const isDev = args.includes("--dev");
    const folder = args.find((arg) => !arg.startsWith("--"));
    try {
        if (!folder) throw new Error("Say which plugin: node scripts/sign-plugin.mjs <the plugin's folder> [--dev]");
        const key = isDev ? devKey() : unlockUpdateKey({ expectedPublicKey: updatePubkey() });
        const { id, exe, version } = await signPlugin(resolve(folder), key);
        console.log(`✓ ${exe} is signed as the program of ${id} ${version}, and plugin.json has the signature.`);
        if (isDev) {
            console.log("  With this checkout's own key: only a debug build of Glint runs it, started with");
            console.log(`  GLINT_PLUGIN_NATIVE_KEY=${publicKeyText(key)}`);
        }
    } catch (e) {
        console.error(`\n✗ Couldn't sign the plugin's program: ${e.message}`);
        process.exit(1);
    }
}
