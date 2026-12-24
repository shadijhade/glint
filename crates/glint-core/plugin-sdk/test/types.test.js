// What `glint.d.ts` and `test.d.ts` say there is, held against what there is. That it is of these types too, the
// compiler sees in the plugins of the repository `glint-plugins`.

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import * as glint from "../glint.js";
import * as glintTest from "../test.js";

const { plugin, ui } = glint;
const typesOf = (name) => readFile(new URL(`../${name}.d.ts`, import.meta.url), "utf8");
const glintTypes = await typesOf("glint");
const testTypes = await typesOf("test");

/** The first group of all that `pattern` finds in `text`, each once. */
const found = (text, pattern) => [...new Set([...text.matchAll(pattern)].map(([, name]) => name))].sort();

/** The names of what is in `what`, an interface, a class or a constant, as `types` has it. */
function membersOf(types, what) {
    const [, body] = types.split(new RegExp(`^export ${what}\\b.*\\{\r?$`, "m"));
    assert.ok(body, what);
    return found(body.split(/^\}/m)[0], /^    (?:readonly )?(\w+)[?(<:]/gm);
}

test("the types name what the modules export", () => {
    const exported = /^export (?:const|function|class) (\w+)/gm;
    assert.deepEqual(found(glintTypes, exported), Object.keys(glint).sort());
    assert.deepEqual(found(testTypes, exported), Object.keys(glintTest).sort());
    for (const name of ["agents", "app", "files", "folders", "format", "looks", "secrets", "servers", "store", "ui"]) {
        assert.deepEqual(membersOf(glintTypes, `const ${name}`), Object.keys(glint[name]).sort(), name);
    }
});

test("the types name nothing that isn't there", async () => {
    const given = {};
    let filled;
    const shows = (name) => (what) => {
        given[name] = what;
        return ui.button("Go", (given) => void (filled = given));
    };
    const written = [{ label: "Show", call: "show" }];
    const started = await glintTest.startGlint({
        plugin: plugin({
            commands: { show: shows("Call"), list: () => ui.table(["Name"], [["a"]]) },
            previews: { show: shows("Look") },
            places: { show: shows("Stay") },
        }),
        manifest: {
            commands: [...written, { label: "List", call: "list" }],
            previews: written,
            places: written,
        },
        files: { "C:\\a.txt": "" },
    });
    const page = await started.run("Show", "C:\\a.txt");
    await page.press("Go");
    await started.preview("Show", "C:\\a.txt");
    await started.place("Show");
    const [item] = given.Call.items;
    const there = {
        ...given,
        Filled: filled,
        Item: item,
        Place: item.beside("b.txt"),
        Picture: item.picture(),
        Running: glint.run("git"),
    };
    const exited = new glint.Exited("git", 1, "", "");
    assert.deepEqual(
        membersOf(glintTypes, "class Exited").filter((member) => !(member in exited)),
        [],
    );
    for (const about of Object.values(given)) {
        const missing = membersOf(glintTypes, "interface Showing").filter((member) => !(member in about));
        assert.deepEqual(missing, []);
    }
    for (const [name, object] of Object.entries(there)) {
        const missing = membersOf(glintTypes, `interface ${name}`).filter((member) => !(member in object));
        assert.deepEqual(missing, [], name);
    }
    const list = (await started.run("List")).list("table");
    for (const [name, object] of Object.entries({ Glint: started, Page: page, List: list })) {
        const missing = membersOf(testTypes, `interface ${name}`).filter((member) => !(member in object));
        assert.deepEqual(missing, [], name);
    }
});
