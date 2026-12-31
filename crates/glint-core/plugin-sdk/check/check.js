// All that is looked at before a plugin comes into the marketplace. Glint looks at a plugin with this while it is being
// made, and so does the marketplace's repository, once it is sent in.

import { realpathSync } from "node:fs";
import { basename } from "node:path";
import process from "node:process";
import { cardFaults } from "./card.js";
import { codeFaults, typeFaults } from "./code.js";
import { ShutIn } from "./deno.js";
import { filesIn, folderFaults, newsOf } from "./folder.js";
import { isId, readManifest } from "./manifest.js";
import { runTests, startFaults, testsIn } from "./run.js";
import { textOf } from "./text.js";

/** Names that would be taken for Glint's own, or for a part of Windows. */
const RESERVED = ["glint", "official", "plugin", "plugins", "windows", "microsoft", "store"];

/** What is wrong with calling a plugin `id`. */
export function idFaults(id) {
    let text;
    if (!isId(id)) {
        text = `"${id}" can't be its folder's name. Use 2 to 40 small letters and digits, with single dashes: "data-peek"`;
    } else if (/^(con|prn|aux|nul|com\d|lpt\d)$/.test(id)) {
        text = `Windows keeps "${id}" for itself`;
    } else if (RESERVED.includes(id)) {
        text = `"${id}" would be taken for something of Glint's own`;
    }
    return text ? [{ text }] : [];
}

/**
 * Looks at the plugin in `folder`.
 *
 * Each of the `steps` has what was looked at, and the `faults` that were found: "files", "manifest", "card", "news",
 * "code", "packages", "types", "start" and "tests", in this order. One isn't made when it can't be right without an
 * earlier one.
 *
 * @param {object} options
 * @param {string} [options.id] What the plugin is called, when that isn't its folder's name.
 * @param {boolean} [options.isHome] Whether the folder is the one that its maker works in.
 * @param {string[]} [options.only] The steps to make, when that isn't all of them.
 * @param {(files: Map<string, Uint8Array>) => Promise<object[]>} [options.packages] Finds the faults of what is in
 * `lib`.
 * @param {string} [options.deno] Where Deno is.
 * @param {(step: object) => void} [options.say] Hears of each step once it is made.
 */
export async function check(folder, options = {}) {
    const { id = basename(folder), isHome, only, packages, deno = process.execPath, say = () => {} } = options;
    const home = realpathSync.native(folder);
    const found = filesIn(home, { isHome });
    const { files } = found;
    const steps = [];
    /** Makes a step, unless one of those that it `needs` has found something. */
    async function step(name, needs, look) {
        const isWanted = only?.includes(name) ?? true;
        if (!isWanted || steps.some((step) => needs.includes(step.name) && step.faults.length > 0)) return;
        const made = { name, ...(await look()) };
        steps.push(made);
        say(made);
    }

    const text = files.has("plugin.json") ? textOf(files.get("plugin.json")) : undefined;
    const read = text === undefined ? { faults: [{ text: "It has no plugin.json" }] } : readManifest(text);
    const { manifest, faults } = read;
    // A plugin of Glint's own makers can have a program for its code: that file, and no other of its kind.
    const program = faults.length === 0 ? manifest.native?.exe : undefined;
    if (faults.length === 0 && manifest.main !== undefined && !files.has(manifest.main)) {
        faults.push({ text: `\`main\` names ${manifest.main}, which isn't there`, file: "plugin.json" });
    }
    if (program !== undefined && !files.has(program)) {
        faults.push({ text: `\`native.exe\` names ${program}, which isn't there`, file: "plugin.json" });
    }
    const shutIn = new ShutIn(home, deno);
    const tests = testsIn(files);
    try {
        await step("files", [], () => ({ faults: [...idFaults(id), ...folderFaults(found, program)] }));
        await step("manifest", [], () => ({ faults }));
        // What it lacks can always be said, and that it lacks nothing only with a plugin.json that is as it should be.
        const card = cardFaults({ manifest, files });
        await step("card", card.length > 0 ? [] : ["manifest"], () => ({ faults: card }));
        await step("news", ["manifest"], () => ({ faults: newsFaults(files, manifest.version) }));
        await step("code", [], async () => ({ faults: await codeFaults(deno, home, files) }));
        if (packages) await step("packages", [], async () => ({ faults: await packages(files) }));
        await step("types", ["code"], async () => ({ faults: await typeFaults(deno, home, files) }));
        // Code runs only once everything about it is as it should be.
        const all = ["files", "manifest", "code", "start"];
        if (files.has(manifest?.main)) {
            await step("start", all, async () => ({ faults: await startFaults(shutIn, manifest) }));
        }
        if (tests.length > 0) await step("tests", all, () => runTests(shutIn, tests));
    } finally {
        await shutIn.ends();
    }
    return { id, folder, files, manifest, steps, isFine: steps.every(({ faults }) => faults.length === 0) };
}

/** CHANGELOG.md says what is new in each version but the first. */
function newsFaults(files, version) {
    const isFirst = /^(0\.\d+|1\.0)\.0$/.test(version) && !files.has("CHANGELOG.md");
    if (isFirst) return [];
    const said = files.has("CHANGELOG.md") ? textOf(files.get("CHANGELOG.md")) : "";
    if (newsOf(said ?? "", version)) return [];
    const text = `It says nothing of ${version}. Write what is new below the line "## ${version}"`;
    return [{ text, file: "CHANGELOG.md" }];
}
