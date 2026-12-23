// Where the process begins that Glint runs a plugin's code in (`plugins/engine.rs`). Its last two arguments are the
// addresses of the plugin's folder and of the file there that `main` names in plugin.json.

import process from "node:process";
import { exit } from "./bare.js";
import { livesIn } from "./place.js";
import { Served } from "./serve.js";

const { stdin, stdout, argv } = process;
const [folder, main] = argv.slice(-2);
livesIn(folder);

// The standard output is for Glint alone. All that a plugin prints goes to its log.
for (const name of ["log", "info", "debug", "dir", "dirxml", "table"]) console[name] = console.error;

/** What went wrong with nobody waiting for it: the plugin goes on, and who writes it finds it in the log. */
const isLost = (error) => {
    if (error?.name !== "AbortError") console.error(error);
};
process.on("unhandledRejection", isLost);
process.on("uncaughtException", isLost);

const served = new Served(
    (pieces) => pieces.forEach((piece) => stdout.write(piece)),
    () => import(main),
    (error) => console.error(error),
);
stdin.on("data", (chunk) => served.hear(chunk));
// Glint is gone.
stdin.on("end", () => exit());
stdout.write("glint-plugin\n");
