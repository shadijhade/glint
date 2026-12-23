// Runs the code of a plugin to see whether it starts and has the functions that plugin.json names, and runs its tests.

import { callsOf } from "./manifest.js";

const LONGEST_START = 30_000;
const LONGEST_TESTS = 300_000;

/** The files of a plugin with tests in them, by their paths. */
export const testsIn = (files) => [...files.keys()].filter((path) => /^test\/[^/]+\.test\.(ts|js|mjs)$/.test(path));

/** Whether the code of the plugin that runs `shutIn` starts, and has each function that `manifest` names. */
export async function startFaults(shutIn, manifest) {
    const file = manifest.main;
    const child = await shutIn.start("check/functions.js", [shutIn.address(), shutIn.address(file)]);
    const { said, errors, isLate } = await ended(child, LONGEST_START);
    if (isLate) return [{ text: `It doesn't come to its end within ${LONGEST_START / 1000} seconds`, file }];
    const [found] = said;
    if (errors.includes("Top-level await promise never resolved")) {
        return [{ text: "It waits for something that never comes, with an `await` outside of any function", file }];
    }
    if (found === undefined) return [{ text: `It ends by itself: ${lastOf(errors)}`, file }];
    if (found.fault) return [{ file, ...found.fault }];
    if (!found.functions) return [{ text: "It has no `export default plugin({ … })`", file }];
    return callsOf(manifest)
        .filter(({ kind, call }) => !found.functions[kind]?.includes(call))
        .map(({ kind, call, by }) => ({
            text: `There is no function \`${call}\` among its \`${kind}\`, which ${by} calls`,
            file,
        }));
}

/** Runs the tests at `paths` in the plugin's folder. `passed` is how many are fine, and `printed` what they printed. */
export async function runTests(shutIn, paths) {
    const child = await shutIn.start("check/tests.js", [shutIn.address(), ...paths], "check/imports.json");
    const { said, errors, isLate } = await ended(child, LONGEST_TESTS);
    const failed = said.filter(({ fault }) => fault);
    const faults = failed.map(({ name, fault }) => ({ ...fault, text: `${name}: ${fault.text}` }));
    if (isLate) faults.push({ text: "They don't come to an end" });
    else if (!said.at(-1)?.isOver) faults.push({ text: `They end by themselves: ${lastOf(errors)}` });
    const passed = said.filter(({ name, fault }) => name !== undefined && !fault).length;
    return {
        passed,
        faults,
        ...(faults.length > 0 && errors.trim() !== "" && { printed: errors.trim().slice(-6000) }),
    };
}

/** What `child` prints until it ends: the lines on its standard output as what their JSON `said`, and all `errors`. */
async function ended(child, longest) {
    const printed = { out: "", errors: "" };
    child.stdout.setEncoding("utf8").on("data", (text) => (printed.out += text));
    child.stderr.setEncoding("utf8").on("data", (text) => (printed.errors += text));
    let isLate = false;
    const timer = setTimeout(() => (isLate = child.kill()), longest);
    await new Promise((resolve, reject) => child.on("error", reject).on("close", resolve));
    clearTimeout(timer);
    const lines = printed.out.split("\n").filter((line) => line !== "");
    return { said: lines.flatMap(readLine), errors: printed.errors, isLate };
}

/** A process that is ended in the middle of a line leaves half of it. */
function readLine(line) {
    try {
        return [JSON.parse(line)];
    } catch {
        return [];
    }
}

const lastOf = (errors) =>
    errors
        .trim()
        .split("\n")
        .findLast((line) => /error|fatal/i.test(line)) ?? "it says nothing";
