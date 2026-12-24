// The process that Glint runs a plugin's code in, over real pipes and with the engine itself.

import assert from "node:assert/strict";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { builtinModules } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after } from "node:test";
import { ShutIn } from "../check/deno.js";
import { Talk } from "../talk.js";
import { DENO, testInDeno } from "./made.js";

const scratch = await mkdtemp(join(tmpdir(), "glint-plugin-"));
// The folder can have a name that a list on the command line would come apart at.
const folder = join(scratch, "of Ada, (new) ä");
await mkdir(join(folder, "deep"), { recursive: true });
const engine = new ShutIn(folder, DENO);
const children = [];
after(async () => {
    children.forEach((child) => child.kill());
    await engine.ends();
    await rm(scratch, { recursive: true, force: true });
});

/** Starts the plugin whose `main` says `code`, in a file with this `name`. */
async function starts(name, code) {
    await writeFile(join(folder, name), code);
    const child = await engine.start("start.js", [engine.address(), engine.address(name)]);
    children.push(child);
    const plugin = { shown: [], log: "", greeting: "" };
    child.stderr.setEncoding("utf8").on("data", (text) => (plugin.log += text));
    const talk = new Talk((pieces) => pieces.forEach((piece) => child.stdin.write(piece)), {
        asked: (method, params) => ({ answer: method === "store.get" ? `kept as ${params.key}` : null }),
        told: (method, params) => plugin.shown.push(params.shown ?? params),
    });
    let greeting = true;
    child.stdout.on("data", (chunk) => {
        // It comes before all messages, and may come with the first of them.
        const end = greeting ? chunk.indexOf("\n") + 1 : 0;
        plugin.greeting += chunk.toString("utf8", 0, end);
        greeting = false;
        if (end < chunk.length) talk.hear(chunk.subarray(end));
    });
    plugin.ended = new Promise((resolve) => child.on("exit", resolve));
    plugin.ask = (method, params, more) => talk.ask(method, params, more);
    plugin.ends = () => {
        child.stdin.end();
        return plugin.ended;
    };
    const numbers = { region: "de-DE", decimal: ",", group: "." };
    // Not awaited: Glint has its first command follow at once.
    plugin.started = plugin.ask("start", { protocol: 1, glint: "1.0.0", language: "de", ...numbers });
    return plugin;
}

testInDeno("a plugin runs in a process of its own until Glint is gone", async () => {
    const plugin = await starts(
        "main.ts",
        `import { app, format, plugin, store } from "glint";
        const said: string = format.number(1234.5);
        export default plugin({
            commands: {
                async show({ items }) {
                    console.log("printed", items.length);
                    return \`\${app.language} \${said} \${await store.get("a")}\`;
                },
                fails: () => (undefined as any).x,
            },
        });`,
    );
    await plugin.ask("command", { name: "show", items: [] }, { id: 7 });
    assert.equal(plugin.greeting, "glint-plugin\n");
    assert.deepEqual(plugin.shown, [{ blocks: [{ text: "de 1.234,5 kept as a", id: "text" }] }]);
    await assert.rejects(plugin.ask("command", { name: "fails", items: [] }), TypeError);
    assert.equal(await plugin.ends(), 0);
    // What a plugin prints is in its log, and so is where it went wrong, in the lines of the file as it was written.
    assert.match(plugin.log, /printed 0/);
    assert.match(plugin.log, /main\.ts:9:\d+/);
});

testInDeno("a plugin has nothing of the engine's", async () => {
    const plugin = await starts(
        "bare.js",
        `import { plugin } from "glint";
        import { fetch as glints } from "glint";
        const load = (name) => import(name).then(() => [name], () => []);
        export default plugin({
            commands: {
                has: () => Object.getOwnPropertyNames(globalThis).join(" "),
                fetches: () => globalThis.fetch === glints ? "through Glint" : "by itself",
                async loads() {
                    const loaded = await Promise.all(JSON.parse('${JSON.stringify(builtinModules)}').map(load));
                    return "Loaded: " + loaded.flat().join();
                },
                async packs() {
                    const packed = new Blob(["as in "]).stream().pipeThrough(new CompressionStream("gzip"));
                    const text = await new Response(packed.pipeThrough(new DecompressionStream("gzip"))).text();
                    return text + "a browser";
                },
            },
        });`,
    );
    for (const name of ["has", "fetches", "loads", "packs"]) await plugin.ask("command", { name, items: [] });
    const [has, ...said] = plugin.shown.flatMap(({ blocks }) => blocks.map(({ text }) => text));
    assert.deepEqual(said, ["through Glint", "Loaded: ", "as in a browser"]);
    const names = new Set(has.split(" "));
    for (const name of ["Array", "Temporal", "WebAssembly", "Response", "crypto", "fetch", "structuredClone"]) {
        assert.ok(names.has(name), `${name} is there`);
    }
    for (const name of ["Deno", "process", "Buffer", "require", "Worker", "WebSocket", "caches", "alert", "self"]) {
        assert.ok(!names.has(name), `${name} isn't there`);
    }
    await plugin.ends();
});

testInDeno("what can't be loaded is said with its place, in words that help", async () => {
    await writeFile(join(folder, "deep", "broken.ts"), "export const a = 1;\nexport const b = ;\n");
    await writeFile(join(folder, "deep", "throws.ts"), "\n\nthrow new Error('not today');\n");
    await writeFile(join(scratch, "outside.ts"), "export const a = 1;\n");
    const canUse = "The code can use the module `glint`, and the files in the plugin's folder";
    const packages = "A package of npm comes along in the plugin's folder `lib`, and is imported from there";
    const cases = [
        ['import "node:fs";', `"node:fs" isn't there. ${canUse} (load.ts, line 2)`],
        ['import "fs";', `"fs" isn't there. ${canUse} (load.ts, line 2)`],
        ['import "lodash";', `"lodash" isn't there. ${canUse} (load.ts, line 2)`],
        ['import "npm:lodash";', `${packages} (load.ts, line 2)`],
        ['import "glint/test";', `"glint/test" isn't there. ${canUse} (load.ts, line 2)`],
        ['import "https://a.example/a.js";', `Nothing is loaded from a.example. ${canUse} (load.ts, line 2)`],
        [
            'import "./gone";',
            'There is no "gone". An import has the whole name of the file: "./tables.ts" (load.ts, line 2)',
        ],
        [
            'import "../outside.ts";',
            `"${join(scratch, "outside.ts")}" isn't in the plugin's folder. ${canUse} (load.ts, line 2)`,
        ],
        [
            'import { a } from "glint"; a;',
            "SyntaxError: The requested module 'glint' does not provide an export named 'a' (load.ts, line 2)",
        ],
        ['import "./deep/broken.ts";', "SyntaxError: Expression expected (deep/broken.ts, line 2)"],
        ['import "./deep/throws.ts";', "not today"],
        [
            "const a: string = undefined!;\na.b.c;",
            "TypeError: Cannot read properties of undefined (reading 'b') (load.ts, line 3)",
        ],
        ["export const plugin = 1;", "TypeError: The file that `main` names has no `export default plugin({ … })`"],
    ];
    const said = [];
    for (const [code] of cases) {
        const plugin = await starts("load.ts", `\n${code}\n`);
        said.push(await plugin.started.catch(({ message }) => message));
        await plugin.ends();
    }
    assert.deepEqual(
        said,
        cases.map(([, words]) => words),
    );
});

testInDeno("what goes wrong with nobody waiting for it doesn't end the plugin", async () => {
    const plugin = await starts(
        "lost.js",
        `import { plugin } from "glint";
        export default plugin({
            commands: {
                loses() {
                    Promise.reject(new Error("lost"));
                    setTimeout(() => { throw new Error("late"); });
                },
                still: () => "Still here",
            },
        });`,
    );
    await plugin.ask("command", { name: "loses", items: [] });
    await new Promise((resolve) => setTimeout(resolve, 50));
    await plugin.ask("command", { name: "still", items: [] });
    assert.equal(plugin.shown[0].blocks[0].text, "Still here");
    await plugin.ends();
    // On a busy computer the later one can be told of first.
    for (const error of [/Error: lost/, /Error: late/]) assert.match(plugin.log, error);
});

testInDeno("a plugin that can't be loaded says why, once", async () => {
    const plugin = await starts("broken.js", `import { nothing } from "glint";`);
    const command = plugin.ask("command", { name: "show", items: [] });
    const why = /does not provide an export named 'nothing'/;
    await Promise.all([plugin.started, command].map((asked) => assert.rejects(asked, why)));
    await plugin.ends();
    assert.equal(plugin.log.match(/SyntaxError/g).length, 1);
});
