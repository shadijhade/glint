// The check that a plugin goes through before it comes into the marketplace: its code is read, and run, by the engine.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { check, idFaults } from "../check/check.js";
import { codeFaults, typeFaults } from "../check/code.js";
import { environment } from "../check/deno.js";
import { isForMaker } from "../check/folder.js";
import { said } from "../check/text.js";
import { DENO, asRead, pluginOf, put, scratch, testInDeno } from "./made.js";

const MODULE = fileURLToPath(new URL("../", import.meta.url));

/** What the check finds in a whole plugin with the keys of `set` in its plugin.json, and with these `files`. */
async function found(t, set, files, options) {
    const folder = await put(join(await scratch(t), "line-count"), pluginOf(set, files));
    return check(folder, { deno: DENO, ...options });
}

/** The faults that there are, as lines for people, by the steps they were found in. */
const wrong = ({ steps }) =>
    Object.fromEntries(
        steps.filter(({ faults }) => faults.length > 0).map(({ name, faults }) => [name, faults.map(said)]),
    );

const MAIN = 'import { plugin } from "glint";\n';

testInDeno("a whole plugin comes through", async (t) => {
    const heard = [];
    const result = await found(t, {}, {}, { packages: async () => [], say: ({ name }) => heard.push(name) });
    assert.deepEqual(wrong(result), {});
    assert.ok(result.isFine);
    assert.deepEqual([result.id, result.manifest.name], ["line-count", "Line Count"]);
    const steps = ["files", "manifest", "card", "news", "code", "packages", "types", "start", "tests"];
    assert.deepEqual([result.steps.map(({ name }) => name), heard], [steps, steps]);
    assert.equal(result.steps.at(-1).passed, 1);
});

testInDeno("code has its own files, `glint` and nothing else", async (t) => {
    const main = [
        'import { readFileSync } from "node:fs";',
        'import a from "./a";',
        'import b from "../../other/b.ts";',
        'import c from "left-pad";',
        'import d from "./test/d.ts";',
        "export * from 'https://a.example/e.js';",
        "const f = await import(`./${a}.ts`);",
        'eval("1");',
        'new Function("return 1");',
        'import { startGlint } from "glint/test";',
        'import g = require("g");',
        "// deno-lint-ignore-file",
    ];
    const result = await found(
        t,
        {},
        { "main.ts": main.join("\n"), "test/d.ts": 'import "node:test";\nimport "node:fs";\n' },
    );
    const { code } = wrong(result);
    const lines = (name) => code.map((fault) => new RegExp(`^${name}, line (\\d+)`).exec(fault)?.[1]).filter(Boolean);
    assert.deepEqual(
        lines("main.ts").sort((a, b) => a - b),
        main.map((_, at) => `${at + 1}`),
        code.join("\n"),
    );
    assert.deepEqual(lines("test/d.ts"), ["2"]);
    // None of it was run.
    assert.ok(!result.steps.some(({ name }) => name === "start"));
});

testInDeno("names that lead nowhere are found, and no others", async (t) => {
    const good = `
        import type { Item } from "glint";
        import data from "./a.json" with { type: "json" };
        import other, * as all from "./b.ts";
        const { process: own, Buffer } = { process: 1, Buffer: 2 };
        const a = { process: own, b: own.process, Deno: 1 };
        function f(process: number, [Buffer]: number[], { x: process = 1 }) { return arguments[process]; }
        class C extends EventTarget { process = 1; Buffer() {} }
        for (const [, close, , frames = close] of []) frames;
        try {} catch (self) { self; }
        label: for (;;) { continue label; }
        export { a as alert };
        type T = typeof stop; interface I { focus: Blur } declare const declared: number;
        declare function said(event: number): void;
        import.meta.url; typeof Deno; typeof process === "object"; declared; said(1);
        enum Color { Red } namespace Names { export const one = 1; } Color.Red; Names.one;
        const g = ({ y }, ...rest) => [y, rest, data, other, all, f, C, Temporal, structuredClone, fetch, crypto, globalThis.process];
        export default g;
    `;
    const bad = [
        ["Buffer.from([1]);", "`Buffer` isn't there. Use Uint8Array"],
        ["process.cwd();", "`process` isn't there. What a plugin can know of the PC is in `app`, from `glint`"],
        ["const a = { window };", "`window` isn't there. Use globalThis"],
        [
            "const b = { [navigator]: 1 };",
            "`navigator` isn't there. What a plugin can know of the PC is in `app`, from `glint`",
        ],
        ["(<any>self);", "`self` isn't there. Use globalThis"],
        ["Deno!.cwd() satisfies string;", "`Deno` isn't there. What a plugin can do is in `glint`"],
        ["const c = ({ y = parent }) => y;", "`parent` isn't there. Import it, or give the name to something"],
        ["export { origin as x };", "`origin` isn't there. Import it, or give the name to something"],
        ["const d = eval;", "`eval` makes code out of a text, which nobody can read before it runs"],
    ];
    const files = {
        "good.ts": good,
        "bad.ts": bad.map(([line]) => line).join("\n"),
        "a.json": "{}",
        "b.ts": "export default 1;",
    };
    const faults = await codeFaults(DENO, await put(await scratch(t), files), asRead(files));
    const inOrder = faults.sort((a, b) => a.line - b.line).map(said);
    assert.deepEqual(
        inOrder,
        bad.map(([, words], at) => `bad.ts, line ${at + 1}: ${words}`),
    );
});

testInDeno("code that can't be read is said with its place", async (t) => {
    const { code } = wrong(await found(t, {}, { "main.ts": `${MAIN}export default plugin({;\n` }));
    assert.match(code[0], /^main\.ts, line 2: /);
});

testInDeno("types that don't fit are said with their place", async (t) => {
    const main = `${MAIN}const wrong: number = "a";\nexport default plugin({ commands: { async count() { return String(wrong); } } });\n`;
    const { types } = wrong(await found(t, {}, { "main.ts": main }));
    assert.deepEqual(types, ["main.ts, line 2: Type 'string' is not assignable to type 'number'."]);
    // While a plugin is being written, that is all that is looked at.
    const { steps } = await found(t, {}, { "main.ts": main }, { only: ["code", "types"] });
    assert.deepEqual(
        steps.map(({ name }) => name),
        ["code", "types"],
    );
});

testInDeno("the types of `glint` are for all that it can do", async () => {
    const files = new Map([["all-types.ts", await readFile(join(MODULE, "test", "all-types.ts"))]]);
    assert.deepEqual((await typeFaults(DENO, join(MODULE, "test"), files)).map(said), []);
});

testInDeno("whatever a plugin adds has a function", async (t) => {
    const commands = [
        { label: "Count lines", call: "count" },
        { label: "Count letters", call: "letters" },
    ];
    // There is a `count`, but it is a command's.
    const marks = [{ call: "count" }];
    assert.deepEqual(wrong(await found(t, { commands, marks })), {
        start: [
            'main.ts: There is no function `letters` among its `commands`, which "Count letters" calls',
            "main.ts: There is no function `count` among its `marks`, which `marks` calls",
        ],
    });
});

testInDeno("code that doesn't start is said to, with why and where", async (t) => {
    const start = async (main) => wrong(await found(t, {}, { "main.ts": main })).start;
    assert.deepEqual(await start(`${MAIN}throw new Error("not today");\n`), ["main.ts, line 2: Error: not today"]);
    assert.deepEqual(await start(`${MAIN}export const a = plugin({});\n`), [
        "main.ts: It has no `export default plugin({ … })`",
    ]);
    assert.deepEqual(await start(`${MAIN}await new Promise(() => {});\n`), [
        "main.ts: It waits for something that never comes, with an `await` outside of any function",
    ]);
});

testInDeno("code is shut in while it is looked at", async (t) => {
    const outside = pathToFileURL(join(await put(await scratch(t), { "a.json": "{}" }), "a.json"));
    const main = `${MAIN}
        import { load } from "./load.ts";
        const loaded = (name: string) => load(name).then(() => "it is there", (error: Error) => error.message);
        const [builtin, file, own] = await Promise.all(["node:fs", "${outside}", "./load.ts"].map(loaded));
        if (!builtin.includes("null entry") || !file.includes("read access") || own !== "it is there") {
            throw new Error([builtin, file, own].join());
        }
        if ("process" in globalThis || "Deno" in globalThis) throw new Error("it has what the engine has");
        export default plugin({ commands: { async count() { return "in"; } } });
    `;
    // What `load.ts` does is refused when its code is read. Here it shows that it wouldn't get far either.
    const load =
        'export const load = (name: string) => import(name, name.endsWith(".json") ? { with: { type: "json" } } : {});\n';
    const { steps } = await found(t, {}, { "main.ts": main, "load.ts": load }, { only: ["start"] });
    assert.deepEqual(
        steps.map(({ name, faults }) => [name, faults]),
        [["start", []]],
    );
});

testInDeno("tests that fail are said with why and where", async (t) => {
    const begins = 'import assert from "node:assert/strict";\nimport { describe, test } from "node:test";\n';
    const tests = {
        "test/main.test.ts": `${begins}test("no", () => { throw new Error("it is broken"); });\ntest("yes", async () => {});\n`,
        "test/other.test.ts": `${begins}describe("sums", () => {\n    test("one", () => assert.equal(1 + 1, 3));\n});\n`,
    };
    const result = await found(t, {}, tests);
    const [no, one, ...others] = wrong(result).tests;
    assert.equal(no, "test/main.test.ts, line 3: no: Error: it is broken");
    assert.match(one, /^test\/other\.test\.ts, line 4: sums: one: Expected values to be strictly equal:\n\n2 !== 3/);
    assert.deepEqual([others, result.steps.at(-1).passed], [[], 1]);

    // One file that can't be loaded is enough for none of them to run.
    const broken = { ...tests, "test/main.test.ts": 'import "./gone.ts";\n' };
    assert.deepEqual(Object.keys(wrong(await found(t, {}, broken))), ["code"]);
    const thrown = wrong(await found(t, {}, { ...tests, "test/main.test.ts": 'throw new Error("not today");\n' }));
    assert.deepEqual(thrown.tests, ["test/main.test.ts, line 1: test/main.test.ts: Error: not today"]);
});

testInDeno("a later version says what is new in it", async (t) => {
    const only = ["manifest", "news"];
    const news = async (files) => wrong(await found(t, { version: "1.1.0" }, files, { only })).news;
    assert.deepEqual(await news({}), [
        'CHANGELOG.md: It says nothing of 1.1.0. Write what is new below the line "## 1.1.0"',
    ]);
    assert.equal(await news({ "CHANGELOG.md": "## 1.1.0\n\n- Counts letters\n" }), undefined);
});

testInDeno("what is missing is said, and what needs it is left out", async (t) => {
    const none = await found(t, {}, { "plugin.json": null, "test/main.test.ts": null });
    assert.deepEqual(wrong(none), { manifest: ["It has no plugin.json"] });
    assert.deepEqual(
        none.steps.map(({ name }) => name),
        ["files", "manifest", "code", "types"],
    );
    const without = wrong(await found(t, { main: "gone.ts" }, {}));
    assert.deepEqual(without, { manifest: ["plugin.json: `main` names gone.ts, which isn't there"] });
    const only = ["manifest", "card"];
    const twice = await found(t, { license: null, description: "Counts" }, { "pictures/1.png": null }, { only });
    assert.deepEqual(
        twice.steps.map(({ name, faults }) => [name, faults.length]),
        [
            ["manifest", 1],
            ["card", 2],
        ],
    );
});

testInDeno("Glint gets a line for each step", async (t) => {
    const own = { "tsconfig.json": "{}", ".glint/glint.d.ts": "broken" };
    const folder = await put(join(await scratch(t), "line-count"), pluginOf({}, own));
    const args = ["run", "-A", "--quiet", "--no-config", join(MODULE, "check", "main.js"), folder, "files,code,types"];
    const { stdout, stderr } = spawnSync(DENO, args, { encoding: "utf8", env: environment() });
    const steps = stdout
        .trim()
        .split("\n")
        .map((line) => JSON.parse(line));
    assert.deepEqual([steps, stderr], [["files", "code", "types"].map((name) => ({ name, faults: [] })), ""]);
});

testInDeno("a plugin's code gets none of the engine's modules", async () => {
    const list = 'console.log(JSON.stringify((await import("node:module")).builtinModules))';
    const { stdout } = spawnSync(DENO, ["eval", list], { encoding: "utf8", env: environment() });
    const names = JSON.parse(stdout).map((name) => (name.startsWith("node:") ? name : `node:${name}`));
    const read = async (path) => JSON.parse(await readFile(join(MODULE, path), "utf8"));
    const { imports, scopes } = await read("imports.json");
    const { glint, ...others } = imports;
    assert.equal(glint, "./glint.js");
    for (const name of ["glint/test", ...names]) assert.equal(others[name], null, name);
    // Tests have a module more, and two that are stand-ins.
    const forTests = await read("check/imports.json");
    const has = Object.entries(forTests.imports).filter(([, address]) => address !== null);
    assert.deepEqual(Object.keys(forTests.imports).sort(), Object.keys(imports).sort());
    assert.deepEqual(Object.fromEntries(has), {
        glint: "../glint.js",
        "glint/test": "../test.js",
        "node:assert": "./assert.js",
        "node:assert/strict": "./assert.js",
        "node:test": "./test.js",
    });
    // The module itself has a few of them.
    assert.deepEqual({ ...scopes["./"], "node:assert/strict": "node:assert/strict" }, forTests.scopes["../"]);
});

test("what stays with the maker is what Glint leaves out too", async () => {
    const { stays, goes } = JSON.parse(await readFile(new URL("./home.json", import.meta.url), "utf8"));
    for (const path of stays) assert.ok(isForMaker(path), path);
    for (const path of goes) assert.ok(!isForMaker(path), path);
});

test("a folder is called as Glint has it too", async () => {
    const { fine, refused } = JSON.parse(await readFile(new URL("./ids.json", import.meta.url), "utf8"));
    for (const id of fine) assert.deepEqual(idFaults(id), [], id);
    for (const id of refused) assert.equal(idFaults(id).length, 1, id);
});
