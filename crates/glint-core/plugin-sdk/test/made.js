// What the tests of the engine and of the check have in common: where Deno is, and a plugin that is made up.

import { spawnSync } from "node:child_process";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import process from "node:process";
import { test } from "node:test";

/** Where Deno is, as `GLINT_PLUGIN_ENGINE` says, or the one on the PATH. */
export const DENO = process.env.GLINT_PLUGIN_ENGINE ?? "deno";
const isMissing = spawnSync(DENO, ["--version"]).status !== 0;

/** A test of what Deno does. It is passed over where there is none. */
export const testInDeno = (name, does) => test(name, { skip: isMissing && "Deno isn't here" }, does);

/** A new folder that is gone once the test `t` is over. */
export async function scratch(t) {
    const folder = await mkdtemp(join(tmpdir(), "glint-plugin-"));
    t.after(() => rm(folder, { recursive: true, force: true }));
    return folder;
}

/** The smallest picture there is, for a plugin's page. */
export const PICTURE = Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
    "base64",
);

const MANIFEST = {
    name: "Line Count",
    version: "1.0.0",
    description: "Counts the lines of text files, and shows them in a table with a row for each file",
    author: "Ada",
    license: "MIT",
    categories: ["documents"],
    main: "main.ts",
    commands: [{ label: "Count lines", call: "count" }],
    may: [{ read: "chosen", why: "To count what is in the files" }],
};

const FILES = {
    "main.ts": `import { plugin, ui, type Item } from "glint";

export default plugin({
    commands: {
        async count({ items }) {
            const rows: [Item, number][] = [];
            for (const item of items) rows.push([item, (await item.text()).split("\\n").length]);
            return ui.table(["Name", "Lines"], rows);
        },
    },
});
`,
    "icon.svg":
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 6h16M4 12h16M4 18h9"/></svg>\n',
    "README.md":
        "# Line Count\n\nRight-click text files and choose **Count lines**. A table shows how many lines each of them has.\n",
    "pictures/1.png": PICTURE,
    "test/main.test.ts": `import assert from "node:assert/strict";
import { test } from "node:test";
import { startGlint } from "glint/test";
import manifest from "../plugin.json" with { type: "json" };
import plugin from "../main.ts";

test("the lines of a file are counted", async () => {
    const glint = await startGlint({ plugin, manifest, files: { "C:\\\\a.txt": "one\\ntwo" } });
    const page = await glint.run("Count lines", "C:\\\\a.txt");
    assert.deepEqual(page.rows, [["a.txt", 2]]);
});
`,
};

/** What `all` has once the keys of `set` are in it, where `null` takes one away. */
const having = (all, set) =>
    Object.fromEntries(Object.entries({ ...all, ...set }).filter(([, value]) => value !== null));

/** The files of a whole plugin by their paths, with the keys of `set` in its plugin.json and with these `files`. */
export function pluginOf(set = {}, files = {}) {
    return having({ ...FILES, "plugin.json": JSON.stringify(having(MANIFEST, set), undefined, 2) }, files);
}

/** `files` as they are once they are read. */
export const asRead = (files) => new Map(Object.entries(files).map(([path, content]) => [path, Buffer.from(content)]));

/** Writes `files`, by their paths, into `folder`, and gives that. */
export async function put(folder, files) {
    for (const [path, content] of Object.entries(files)) {
        await mkdir(dirname(join(folder, path)), { recursive: true });
        await writeFile(join(folder, path), content);
    }
    return folder;
}
