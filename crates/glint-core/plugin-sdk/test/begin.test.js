// The small plugins that Glint begins a new one with: each comes through the check whole once it has a picture, and does
// what it says.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFile, readdir } from "node:fs/promises";
import { registerHooks } from "node:module";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { check } from "../check/check.js";
import { environment } from "../check/deno.js";
import { startGlint } from "../test.js";
import { DENO, PICTURE, pluginOf, put, scratch, testInDeno } from "./made.js";

// In Glint, Deno knows the module by its name.
const GLINT = new URL("../glint.js", import.meta.url).href;
registerHooks({ resolve: (name, context, next) => next(name === "glint" ? GLINT : name, context) });

const BEGIN = fileURLToPath(new URL("../begin/", import.meta.url));
const KINDS = ["command", "preview", "column", "marks", "place", "search"];

/** The files of the plugin that begins as `kind`, as Glint writes them (`plugins/make.rs`). */
async function filesOf(kind) {
    const read = (name) => readFile(join(BEGIN, name), "utf8");
    const own = await Promise.all(
        ["plugin.json", "main.ts", "README.md"].map(async (name) => [name, await read(`${kind}/${name}`)]),
    );
    const forMaker = { "tsconfig.json": await read("tsconfig.json"), "AGENTS.md": await read("AGENTS.md") };
    const files = { ...Object.fromEntries(own), "icon.svg": pluginOf()["icon.svg"], ...forMaker };
    return { ...files, "plugin.json": files["plugin.json"].replace('"author": ""', '"author": "Ada"') };
}

/** The plugin that begins as `kind`, in a Glint with these `files`. */
async function begun(kind, files = {}, options = {}) {
    const { default: plugin } = await import(`../begin/${kind}/main.ts`);
    const manifest = JSON.parse(await readFile(join(BEGIN, kind, "plugin.json"), "utf8"));
    return startGlint({ plugin, manifest, files, ...options });
}

test("there is one for each kind, and what all of them have", async () => {
    const there = await readdir(BEGIN);
    assert.deepEqual(there.sort(), [...KINDS, "AGENTS.md", "gitignore", "tsconfig.json"].sort());
});

for (const kind of KINDS) {
    testInDeno(`a plugin that begins as "${kind}" is one that the marketplace takes with a picture`, async (t) => {
        const files = { ...(await filesOf(kind)), "pictures/1.png": PICTURE };
        const folder = await put(join(await scratch(t), "my-plugin"), files);
        const { steps, isFine } = await check(folder, { isHome: true, deno: DENO });
        assert.deepEqual(
            steps.flatMap(({ name, faults }) => faults.map((fault) => ({ name, ...fault }))),
            [],
        );
        assert.ok(isFine);
        assert.equal(steps.at(-1).name, "start");
    });
}

testInDeno("the example of a test in AGENTS.md is right", async (t) => {
    const [, example] = /```ts\n([^]*?)```/.exec(await readFile(join(BEGIN, "AGENTS.md"), "utf8"));
    const files = { ...(await filesOf("command")), "test/main.test.ts": example };
    const folder = await put(join(await scratch(t), "my-plugin"), files);
    const { steps } = await check(folder, { isHome: true, deno: DENO, only: ["types", "start", "tests"] });
    assert.deepEqual(steps.at(-1), { name: "tests", passed: 1, faults: [] });
});

testInDeno("a maker reads what is wrong in plain words", async (t) => {
    const files = { ...(await filesOf("command")), "main.ts": "const count: number = 'one';\nexport default count;\n" };
    const folder = await put(join(await scratch(t), "my-plugin"), files);
    const main = fileURLToPath(new URL("../check/main.js", import.meta.url));
    const child = spawn(DENO, ["run", "--quiet", "--no-config", "-A", main, folder, "--plain", "news,types"], {
        env: environment(),
    });
    const said = await Array.fromAsync(child.stdout.setEncoding("utf8"));
    const code = await new Promise((resolve) => child.on("close", resolve));
    assert.deepEqual(said.join("").split("\n"), [
        "ok     news",
        "wrong  types",
        "       main.ts, line 1: Type 'string' is not assignable to type 'number'.",
        "Some of it has to be put right.",
        "",
    ]);
    assert.equal(code, 1);
});

test("a command counts words and saves them", async () => {
    const glint = await begun("command", { "C:\\a.txt": "one two\nthree", "C:\\b.md": "" });
    const page = await glint.run("Count words", "C:\\a.txt", "C:\\b.md");
    assert.deepEqual(page.rows, [
        ["a.txt", 2, 3],
        ["b.md", 1, 0],
    ]);
    await page.press("Save as a table");
    assert.equal(glint.text("C:\\Words.tsv"), "Name\tLines\tWords\na.txt\t2\t3\nb.md\t1\t0\n");
    assert.ok(!page.isOpen);
});

test("a preview finds the problems in a log", async () => {
    const log = "10:01 started\n10:02 WARN disk is slow\n10:03 Error: disk is gone\n";
    const glint = await begun("preview", { "C:\\a.log": log, "C:\\b.log": "all is well" });
    const { rows } = await glint.preview("Problems", "C:\\a.log");
    assert.deepEqual(
        rows.map(([line, , says]) => [line, says]),
        [
            [2, "10:02 WARN disk is slow"],
            [3, "10:03 Error: disk is gone"],
        ],
    );
    const well = await glint.preview("Problems", "C:\\b.log");
    assert.deepEqual(well.texts, ["There are no problems in it"]);
});

test("a column counts lines", async () => {
    const glint = await begun("column", { "C:\\a.txt": "one\ntwo\n", "C:\\b.md": "one" });
    assert.deepEqual([await glint.columns("C:\\a.txt"), await glint.columns("C:\\b.md")], [{ Lines: 2 }, { Lines: 1 }]);
});

test("marks are on what was changed today", async () => {
    const files = {
        "C:\\Work\\a.txt": { data: "a", modified: new Date() },
        "C:\\Work\\b.txt": { data: "b", modified: 0 },
    };
    const glint = await begun("marks", files);
    const marks = await glint.marks("C:\\Work");
    assert.deepEqual(Object.keys(marks).sort(), [".", "a.txt"]);
});

test("a page in the sidebar keeps a list", async () => {
    const stored = { tasks: ["Buy milk"] };
    const glint = await begun("place", {}, { stored });
    const page = await glint.place("To do");
    await page.fill("What is next", "Call Ada");
    await page.press("Add");
    assert.deepEqual(page.rows, [["Buy milk"], ["Call Ada"]]);
    assert.equal(page.fields["What is next"], "", "there is room for the next");
    await page.tick(0);
    await page.press("Done");
    assert.deepEqual(page.rows, [["Call Ada"]]);
    const again = await glint.place("To do");
    assert.deepEqual(again.rows, [["Call Ada"]]);
});

test("a color is said in other ways", async () => {
    const glint = await begun("search");
    const found = await glint.search("color ff8000");
    assert.deepEqual(
        found.map(({ title }) => title),
        ["#ff8000", "rgb(255, 128, 0)", "1, 0.5019607843137255, 0"],
    );
    assert.deepEqual(await glint.search("color blue"), []);
});
