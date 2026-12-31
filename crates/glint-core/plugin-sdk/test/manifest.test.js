// What a plugin.json can say, for the marketplace. The cases in `manifests.json` are also tried on Glint's own reader.

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { CATEGORIES, COLUMN_KINDS, LANGUAGES, LICENSES, PART_KEYS } from "../check/manifest.js";
import { compareVersions, grantsOf, isId, readManifest } from "../check/manifest.js";
import { said } from "../check/text.js";

const read = async (name) => JSON.parse(await readFile(new URL(name, import.meta.url), "utf8"));
const { base, cases } = await read("manifests.json");

/** What is wrong with the least manifest there can be, once it has the keys of `set`. */
function faultsWith(set) {
    const keys = Object.entries({ ...base, ...set }).filter(([, value]) => value !== null);
    return readManifest(JSON.stringify(Object.fromEntries(keys), undefined, 2)).faults;
}

test("a manifest is taken or refused as the cases have it", () => {
    for (const { name, market, set } of cases) {
        const faults = faultsWith(set).map(said);
        assert.equal(faults.length === 0, market, `${name}: ${faults.join(" ")}`);
    }
});

test("all that is wrong is said at once, with where it is", () => {
    const faults = faultsWith({
        license: "Mine",
        may: [{ read: "all", why: "" }],
        commands: [{ label: "Look", call: "a b" }],
    });
    const expected = [
        [6, /^`license` is one of 0BSD, .*, and not "Mine"/],
        [19, /^`may\[0\]\.read` is "chosen", or "beside", or "shown", or "picked", or a list of places/],
        [20, /^`may\[0\]\.why` is missing/],
        [14, /^`commands\[0\]\.call` is the name of a function/],
    ];
    assert.deepEqual(
        faults.map(({ file, line }) => [file, line]),
        expected.map(([line]) => ["plugin.json", line]),
    );
    expected.forEach(([, words], at) => assert.match(faults[at].text, words));
    // What is missing stands for what it is missing in.
    assert.deepEqual(faultsWith({ version: null })[0], {
        text: "`version` is missing. Begin with 1.0.0",
        file: "plugin.json",
        line: 1,
    });
});

test("a text that is no JSON is refused with its line", () => {
    const { manifest, faults } = readManifest('{\n  "name": "A",\n}');
    assert.equal(manifest, undefined);
    assert.match(said(faults[0]), /^plugin\.json, line 3: It isn't JSON/);
    assert.deepEqual(readManifest("[]").faults.map(said), ["plugin.json, line 1: It has to be an object: { … }"]);
});

test("a line of a program is refused with what to do instead", () => {
    const [fault, ...others] = faultsWith({ commands: [{ label: "Log", run: "git log" }] });
    assert.match(fault.text, /names the programs that needs: "may": \[\{ "run": \["git"\]/);
    assert.deepEqual(others, []);
});

test("a right that is asked for twice is one too many", () => {
    const may = ["One", "Two"].map((why) => ({ read: "chosen", why }));
    assert.deepEqual(
        faultsWith({ may }).map(({ text }) => text),
        ['Two entries of `may` have the same right: "read:chosen"'],
    );
});

test("a sign that isn't there is said with those that were perhaps meant", () => {
    const saysOf = (icon) => faultsWith({ places: [{ label: "All", call: "all", icon }] }).map(({ text }) => text);
    const isnt = (icon) => `\`places[0].icon\` is the name of a sign at https://lucide.dev/icons, and not ${icon}`;
    assert.deepEqual(saysOf("file-text"), []);
    for (const icon of ["FileText", "file_text", "file-txt"]) {
        assert.deepEqual(saysOf(icon), [`${isnt(`"${icon}"`)}. Did you mean "file-text"?`]);
    }
    // These are words for what it shows.
    assert.match(saysOf("garbage")[0], /and not "garbage"\. Did you mean "trash"/);
    assert.match(saysOf("magnifying-glass")[0], /and not "magnifying-glass"\. Did you mean "search"/);
    for (const icon of ["", "zzz", 5, null, ["file-text"], "a".repeat(1_000_000)]) {
        assert.deepEqual(saysOf(icon), [isnt(JSON.stringify(icon))]);
    }
});

test("versions stand in the order of their numbers", () => {
    const versions = ["1.10.0", "1.2.0", "0.9.12", "2.0.0", "1.2.10"];
    assert.deepEqual(versions.sort(compareVersions), ["0.9.12", "1.2.0", "1.2.10", "1.10.0", "2.0.0"]);
    assert.equal(compareVersions("1.0.0", "1.0.0"), 0);
});

test("a folder has a plain name", () => {
    for (const id of ["ab", "data-peek", "mp3-to-ogg", "a1", "3d-models"]) assert.ok(isId(id), id);
    for (const id of ["a", "-a", "a-", "a--b", "Data", "a_b", "a.b", "é", "a".repeat(41)]) assert.ok(!isId(id), id);
});

test("an entry of `may` is as many rights as it has names", () => {
    assert.deepEqual(grantsOf({ reach: ["a.example", "b.example"], why: "" }), ["reach:a.example", "reach:b.example"]);
    assert.deepEqual(grantsOf({ plan: true, why: "" }), ["plan"]);
    assert.deepEqual(grantsOf({ why: "" }), []);
});

test("the schema knows the same categories, licenses, rights and things to add", async () => {
    const schema = await read("../plugin.schema.json");
    const { properties, $defs } = schema;
    assert.deepEqual(properties.categories.items.enum, CATEGORIES);
    assert.deepEqual(properties.license.enum, LICENSES);
    assert.deepEqual(
        $defs.right.oneOf.map(({ required }) => required[0]),
        ["read", "write", "plan", "reach", "run", "looks", "agents"],
    );
    assert.deepEqual(schema.required, ["name", "version", "description", "author", "license", "categories"]);
    // Its code is a file that Deno runs, or a program of its own.
    assert.deepEqual(
        schema.allOf[0].anyOf.map(({ required }) => required[0]),
        ["main", "native"],
    );
    assert.deepEqual(Object.keys(properties.native.properties), ["exe", "sig"]);
    const adds = Object.keys(PART_KEYS);
    assert.deepEqual(
        schema.anyOf.map(({ required }) => required[0]),
        adds,
    );
    for (const key of adds) {
        const { items } = properties[key];
        const { properties: known } = items.$ref ? $defs.command : items;
        // A command's `run` is only there to be refused.
        assert.deepEqual(Object.keys(known).sort(), PART_KEYS[key].filter((name) => name !== "run").sort(), key);
    }
    assert.deepEqual(properties.columns.items.properties.kind.enum, COLUMN_KINDS);
    assert.deepEqual(properties.words.propertyNames.enum, LANGUAGES);
});
