// Loads the code of a plugin, and prints the names of its functions by what they are for, or what is wrong. Its last
// two arguments are the addresses of the plugin's folder and of the file there that `main` names.

import process from "node:process";
import { exit } from "../bare.js";
import { faultIn, livesIn, placeOf } from "../place.js";

const { argv, stdout } = process;
const [folder, main] = argv.slice(-2);
livesIn(folder);
for (const name of ["log", "info", "debug", "dir", "dirxml", "table"]) console[name] = console.error;

/** The functions of `plugin`, or `undefined` when it is no plugin. */
function functionsOf(plugin) {
    if (Object(plugin) !== plugin) return undefined;
    const kinds = Object.entries(plugin).filter(([, functions]) => Object(functions) === functions);
    const names = (functions) => Object.keys(functions).filter((name) => typeof functions[name] === "function");
    return Object.fromEntries(kinds.map(([kind, functions]) => [kind, names(functions)]));
}

let said;
try {
    const { default: plugin } = await import(main);
    said = { functions: functionsOf(plugin) };
} catch (error) {
    said = { fault: { text: faultIn(error), ...placeOf(error) } };
}
stdout.write(`${JSON.stringify(said)}\n`, () => exit());
