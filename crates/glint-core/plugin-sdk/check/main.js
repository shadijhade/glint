// Looks at the plugin in a folder, and prints what it finds: a line of JSON for each step, once it is made
// (`check.js`), or with `--plain` what a person can read.
//
//     deno run -A check/main.js <folder> [--plain] [the steps to make, when that isn't all of them: code,types]
//
// Glint runs this on a plugin that is being made (`plugins/check.rs`), and so does the script that it puts there for the
// maker (`plugins/make.rs`). It only reads the plugin's files, and runs them in a process that is shut in as Glint has
// it.

import { resolve } from "node:path";
import process from "node:process";
import { check } from "./check.js";
import { said } from "./text.js";

const isPlain = process.argv.includes("--plain");
const [folder, only] = process.argv.slice(2).filter((argument) => argument !== "--plain");

// Its name is the plugin's, however the folder is called here.
const { isFine } = await check(resolve(folder), {
    isHome: true,
    only: only?.split(","),
    say: (step) => process.stdout.write(isPlain ? plain(step) : `${JSON.stringify(step)}\n`),
});
if (isPlain) {
    process.stdout.write(isFine ? "All of it is as it should be.\n" : "Some of it has to be put right.\n");
    process.exitCode = isFine ? 0 : 1;
}

/** A step as a few lines, in letters that every console has. */
function plain({ name, faults, passed, printed }) {
    const head = `${faults.length === 0 ? "ok   " : "wrong"}  ${name}${passed === undefined ? "" : ` (${passed} passed)`}`;
    const lines = faults.map((fault) => `       ${said(fault).replaceAll("\n", "\n       ")}`);
    return `${[head, ...lines, ...(printed ? [printed] : [])].join("\n")}\n`;
}
