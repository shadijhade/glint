// What is wrong in the code of a plugin: what it imports, the names that lead nowhere, and types that don't fit. Deno
// reads it, with the rule in `lint.js`.

import { spawn } from "node:child_process";
import { posix, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { environment } from "./deno.js";
import { isCode, typeOf } from "./folder.js";
import { textOf } from "./text.js";

const CONFIG = fileURLToPath(new URL("./deno.json", import.meta.url));

/** What does the same as what other engines have for all code. */
const INSTEAD = new Map(
    [
        ["Deno Bun", "What a plugin can do is in `glint`"],
        ["process navigator", "What a plugin can know of the PC is in `app`, from `glint`"],
        ["Buffer", "Use Uint8Array"],
        ["require importScripts __dirname __filename", "Import the file: import … from …"],
        ["module exports", "Use `export`"],
        ["global window self", "Use globalThis"],
        ["document", "Glint draws the pages: `ui`, from `glint`"],
        ["alert", "Use `notify`, which the function of a command gets"],
        ["confirm prompt", "Show a page, with `ui` from `glint`"],
        ["WebSocket XMLHttpRequest EventSource", "Use `fetch`"],
        ["localStorage sessionStorage indexedDB caches", "Use `store`, from `glint`"],
        ["setImmediate", "Use setTimeout"],
    ].flatMap(([names, words]) => names.split(" ").map((name) => [name, words])),
);

/** What is wrong with the code in `files`, which are in `folder`. `deno` is where Deno is. */
export async function codeFaults(deno, folder, files) {
    const own = [...files.keys()].filter((path) => isCode(path) && !path.startsWith("lib/"));
    const faults = own.flatMap((file) => {
        const line = (textOf(files.get(file)) ?? "").split("\n").findIndex((line) => line.includes("deno-lint-ignore"));
        return line < 0 ? [] : [{ text: "Nothing in the code is passed over here", file, line: line + 1 }];
    });
    for (const { out } of await runs(deno, folder, ["lint", "--json"], own)) {
        const { diagnostics, errors } = JSON.parse(out);
        for (const { filename, range, message } of diagnostics) {
            const file = pathIn(folder, filename);
            const text = textFor(JSON.parse(message), file, files);
            if (text) faults.push({ text, file, line: range.start.line, column: range.start.col + 1 });
        }
        for (const { file_path: path, message } of errors) {
            const [, line, column] = /:(\d+):(\d+)$/.exec(message) ?? [];
            const file = relative(folder, path).replaceAll("\\", "/");
            faults.push({ text: message.split("\n", 1)[0], file, line: Number(line), column: Number(column) });
        }
    }
    return faults;
}

/** What doesn't fit in the types of the code in `files`, which are in `folder`. */
export async function typeFaults(deno, folder, files) {
    const own = [...files.keys()].filter((path) => typeOf(path) === "ts" && !path.startsWith("lib/"));
    const args = ["check", "--quiet", "--no-lock", "--no-remote", "--no-npm"];
    const faults = new Map();
    for (const { out, errors, code } of await runs(deno, folder, args, own)) {
        const found = typeFaultsIn(folder, `${out}\n${errors}`);
        if (code !== 0 && found.length === 0) found.push({ text: errors.trim() });
        // What a file imports is looked at along with it, and so perhaps twice.
        for (const fault of found) faults.set(JSON.stringify(fault), fault);
    }
    return [...faults.values()];
}

/**
 * The faults in what `deno check` says: a code and a message, perhaps more of it, the line of code, and where that is.
 */
function typeFaultsIn(folder, said) {
    const faults = [];
    let words;
    for (const line of said.split(/\r?\n/)) {
        const [, begins] = /^TS\d+ \[ERROR\]: (.*)$/.exec(line) ?? [];
        const [, address, at, column] = /^ {4}at (file:\/\/.+):(\d+):(\d+)$/.exec(line) ?? [];
        if (begins !== undefined) {
            words = [begins];
        } else if (address !== undefined && words) {
            if (/^\s*[~^]+\s*$/.test(words.at(-1))) words.splice(-2);
            const place = { file: pathIn(folder, address), line: Number(at), column: Number(column) };
            faults.push({ text: words.join("\n"), ...place });
            words = undefined;
        } else {
            words?.push(line);
        }
    }
    return faults;
}

const pathIn = (folder, address) => relative(folder, fileURLToPath(address)).replaceAll("\\", "/");

/**
 * Runs Deno with `args` on the files at `paths` in `folder`: more than once when a command line has no room for all.
 */
async function runs(deno, folder, args, paths) {
    const parts = [];
    let room = 0;
    for (const path of paths) {
        if (room < path.length) {
            parts.push([]);
            room = 20_000;
        }
        parts.at(-1).push(`./${path}`);
        room -= path.length + 3;
    }
    return Promise.all(parts.map((part) => run(deno, folder, [...args, `--config=${CONFIG}`, ...part])));
}

function run(deno, folder, args) {
    const child = spawn(deno, args, {
        cwd: folder,
        env: environment(),
        stdio: ["ignore", "pipe", "pipe"],
        windowsHide: true,
    });
    const said = { out: "", errors: "" };
    child.stdout.setEncoding("utf8").on("data", (text) => (said.out += text));
    child.stderr.setEncoding("utf8").on("data", (text) => (said.errors += text));
    return new Promise((resolve, reject) => {
        child.on("error", reject);
        child.on("close", (code) => resolve({ ...said, code }));
    });
}

/** What there is to say of something that `lint.js` has found in the file at `path`. */
function textFor({ what, name }, path, files) {
    switch (what) {
        case "import":
            return importFault(name, path, files);
        case "unnamed":
            return "Name what is imported here, so that anybody sees it";
        case "equals":
            return "Import it as a module does: import … from …";
        case "builds":
            return `\`${name}\` makes code out of a text, which nobody can read before it runs`;
        case "foreign":
            return `\`${name}\` isn't there. ${INSTEAD.get(name) ?? "Import it, or give the name to something"}`;
    }
}

/** What is wrong with importing `name` in the file at `path`. */
function importFault(name, path, files) {
    const isTest = path.startsWith("test/");
    if (name === "glint" || (name === "glint/test" && isTest)) return undefined;
    if (name === "glint/test") return "`glint/test` is for tests alone";
    if (isTest && /^node:(test|assert(\/strict)?)$/.test(name)) return undefined;
    if (!/^\.\.?\//.test(name)) {
        return `It imports "${name}". A plugin has its own files and \`glint\`, and packages from npm in \`lib\``;
    }
    const to = posix.join(posix.dirname(path), name);
    if (to.startsWith("../")) return `It imports "${name}", which is outside of its folder`;
    if (!files.has(to)) {
        return `It imports "${name}", which isn't there. Write the whole name of the file: "./table.ts"`;
    }
    if (!isTest && to.startsWith("test/")) return `It imports "${name}", which doesn't come along with the plugin`;
    return undefined;
}
