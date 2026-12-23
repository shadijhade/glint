// Runs the tests of a plugin, and prints how each of them ended: a line of JSON with its name, and with its fault if it
// has one. `isOver` stands in the last line. The arguments are the address of the plugin's folder, and the paths of the
// files with tests in it.

import process from "node:process";
import { exit } from "../bare.js";
import { faultIn, livesIn, placeOf } from "../place.js";
import { runAll } from "./test.js";

const { argv, stdout } = process;
const [folder, ...paths] = argv.slice(2);
livesIn(folder);
for (const name of ["log", "info", "debug", "dir", "dirxml", "table"]) console[name] = console.error;

/** The most of what is told of a test: what differs in two values can be long. */
const LONGEST = 4000;

const say = (said) => stdout.write(`${JSON.stringify(said)}\n`);
const fault = (error, file) => {
    const text = error?.name === "AssertionError" ? error.message : faultIn(error);
    return { text: text.slice(0, LONGEST), file, ...placeOf(error) };
};

let isLoaded = true;
for (const path of paths) {
    try {
        await import(new URL(path, folder).href);
    } catch (error) {
        isLoaded = false;
        say({ name: path, fault: fault(error, path) });
    }
}
if (isLoaded) await runAll(({ name, error }) => say({ name, ...(error !== undefined && { fault: fault(error) }) }));
stdout.write(`${JSON.stringify({ isOver: true })}\n`, () => exit());
