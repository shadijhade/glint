// What can be in the folder of a plugin: its files, their names, the icon, its page and what is new in it.

import assert from "node:assert/strict";
import { symlink } from "node:fs/promises";
import { join } from "node:path";
import { test } from "node:test";
import { crc32, deflateSync } from "node:zlib";
import { filesIn, folderFaults, isPacked, newsOf, pageOf } from "../check/folder.js";
import { iconFaults } from "../check/icon.js";
import { linesOf, readJson, said } from "../check/text.js";
import { asRead, pluginOf, put, scratch } from "./made.js";

/** What is wrong with a whole plugin once it has these `files`, each as a line for people. */
const faultsWith = (files) => folderFaults({ files: asRead(pluginOf({}, files)), others: [] }).map(said);

/** A picture of `width` × `height` black pixels. */
function png(width, height) {
    const chunk = (kind, bytes) => {
        const inside = Buffer.concat([Buffer.from(kind, "latin1"), bytes]);
        const [length, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
        length.writeUInt32BE(bytes.length);
        sum.writeUInt32BE(crc32(inside));
        return Buffer.concat([length, inside, sum]);
    };
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header.set([8, 0], 8);
    const pixels = deflateSync(Buffer.alloc((width + 1) * height));
    const begins = Buffer.from("\x89PNG\r\n\x1A\n", "latin1");
    return Buffer.concat([begins, chunk("IHDR", header), chunk("IDAT", pixels), chunk("IEND", Buffer.alloc(0))]);
}

test("a plugin that is as it should be has no fault", () => assert.deepEqual(faultsWith({}), []));

test("a character that nobody sees is refused with its line", () => {
    assert.deepEqual(faultsWith({ "a.ts": "let a;\nlet \u200bb;\n" }), [
        "a.ts, line 2: There is a character that nobody sees: U+200B. In code, write it as an escape",
    ]);
    assert.match(faultsWith({ "a.json": '{"a": "\u202e"}' })[0], /^a\.json, line 1: .* U\+202E/);
    // Persian, French and emoji need some of them.
    const page =
        "Un plugin qui fait beaucoup de choses\u00a0: می\u200cخواهم 👨\u200d👩\u200d👧 ❤\ufe0f, et d'autres encore, bien sûr.";
    assert.deepEqual(faultsWith({ "README.md": page }), []);
    assert.match(faultsWith({ "README.md": `${page}\u202e` })[0], /U\+202E/);
});

test("programs, and code that nobody could read, are refused", () => {
    for (const name of ["tool.exe", "run.ps1", "a.dll", "a"]) {
        assert.match(faultsWith({ [name]: "MZ" })[0], /This kind of file isn't known here/, name);
    }
    assert.match(
        faultsWith({ "a.js": `// a\nlet a = "${"a".repeat(400)}";\n` })[0],
        /^a\.js, line 2: This is too long to be read/,
    );
    assert.match(faultsWith({ "a.png": "MZ" })[0], /^a\.png: It is no PNG/);
    assert.match(faultsWith({ "a.ts": Buffer.from([0xff, 0xfe, 0x61]) })[0], /^a\.ts: It isn't UTF-8/);
    assert.match(faultsWith({ "a.json": '{\n"a": 1,\n}' })[0], /^a\.json, line 3: It isn't JSON/);
});

test("the program that plugin.json names as its code is the one program there can be", () => {
    const files = asRead(pluginOf({}, { "studio.exe": "MZ", "other.exe": "MZ" }));
    const faults = folderFaults({ files, others: [] }, "studio.exe").map(said);
    assert.equal(faults.length, 1);
    assert.match(faults[0], /^other\.exe: This kind of file isn't known here/);
    // It is larger than all that somebody writes, and still has to fit with the rest.
    const large = (megabytes) => asRead(pluginOf({}, { "studio.exe": Buffer.alloc(megabytes * 1024 * 1024) }));
    assert.deepEqual(folderFaults({ files: large(6), others: [] }, "studio.exe"), []);
    assert.match(said(folderFaults({ files: large(6), others: [] })[0]), /This kind of file isn't known here/);
    assert.match(said(folderFaults({ files: large(21), others: [] }, "studio.exe")[0]), /^It has 21\.\d MB/);
});

test("names are those that every PC can have", () => {
    for (const path of ["con.ts", "a/nul", "a:b.ts", "ä.ts", "a./b.ts", "a /b.ts", "a/.hidden.ts"]) {
        assert.match(faultsWith({ [path]: "" })[0], /Not every PC can have a file called so/, path);
    }
    assert.deepEqual(faultsWith({ "Table.ts": "", "table.ts": "" }), [
        "table.ts: This and Table.ts are one file to Windows",
    ]);
    assert.deepEqual(faultsWith({ LICENSE: "MIT" }), []);
});

test("what leads out of the folder is seen, and not followed", async (t) => {
    const folder = await put(await scratch(t), { "a.txt": "yes", "deep/b.txt": "yes" });
    const elsewhere = await put(await scratch(t), { "secret.txt": "no" });
    await symlink(elsewhere, join(folder, "deep", "out"), "junction");
    const { files, others } = filesIn(folder);
    assert.deepEqual([...files.keys()], ["a.txt", "deep/b.txt"]);
    assert.deepEqual(others, ["deep/out"]);
});

test("what is only there for the plugin's maker stays at home", async (t) => {
    const own = [
        ".gitignore",
        ".glint/glint.d.ts",
        ".vscode/settings.json",
        "AGENTS.md",
        "node_modules/a/b.js",
        "tsconfig.json",
    ];
    const folder = await put(await scratch(t), { ...pluginOf(), ...Object.fromEntries(own.map((path) => [path, ""])) });
    assert.deepEqual([...filesIn(folder, { isHome: true }).files.keys()].sort(), Object.keys(pluginOf()).sort());
    const faults = folderFaults(filesIn(folder)).map(said);
    assert.deepEqual(
        faults,
        own.map((path) => `${path}: It is no part of the plugin, and stays with whoever makes it`),
    );
});

test("a plugin has an icon and a page", () => {
    assert.match(faultsWith({ "icon.svg": null })[0], /^It has no icon/);
    assert.deepEqual(faultsWith({ "icon.svg": null, "icon.png": png(256, 256) }), []);
    assert.match(faultsWith({ "icon.svg": null, "icon.png": png(128, 128) })[0], /^icon\.png: .*128 × 128/);
    assert.match(faultsWith({ "icon.png": png(256, 256) })[0], /^It has two icons/);
    assert.match(faultsWith({ "README.md": null })[0], /^It has no README\.md/);
    assert.match(faultsWith({ "README.md": "# Short\n" })[0], /^README\.md: Say in a few sentences/);
    const page = pluginOf()["README.md"];
    assert.match(faultsWith({ "README.md": `${page}\n<img src="https://a.example">` })[0], /^README\.md: It has HTML/);
    assert.deepEqual(faultsWith({ "README.md": `${page}\nWrite \`<b>\` for bold.\n` }), []);
});

test("an icon can only draw", () => {
    const icon = (inside, box = "0 0 24 24") =>
        `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${box}">${inside}</svg>`;
    const faults = (text) => iconFaults("icon.svg", Buffer.from(text));
    assert.deepEqual(faults(icon('<path d="M0 0h24"/>')), []);
    const filled =
        '<linearGradient id="a"><stop offset="0"/></linearGradient><g fill="url(#a)"><path d="M0 0h24"/></g>';
    assert.deepEqual(faults(icon(filled)), []);
    const refused = [
        [icon("", "0 0 24 12"), /isn't square/],
        [icon("<script>alert(1)</script>"), /<script>/],
        [icon('<image href="https://a.example/a.png"/>'), /<image>/],
        [icon('<path onload="a()" d="M0 0"/>'), /onload/],
        [icon('<path style="fill:red" d="M0 0"/>'), /style/],
        [icon('<path fill="url(https://a.example/#a)" d="M0 0"/>'), /loads "https:/],
        [icon('<path fill="url(#b)" d="M0 0"/>'), /"#b", which isn't there/],
        [icon("<text>Glint</text>"), /<text>/],
        [icon("<g>"), /can't be read/],
        [`<!DOCTYPE svg [<!ENTITY a "b">]>${icon("&a;")}`, /document type/],
        ["not a picture", /can't be read/],
        [icon(`<path d="${"M0 0".repeat(10_000)}"/>`), /there is room for/],
    ];
    for (const [text, why] of refused) assert.match(faults(text)[0], why);
});

test("the marketplace's page has the text without its pictures", () => {
    const readme =
        "# A\n\n![A](pictures/a.png)\n\n[![B](b.png)](https://b.example)\n\nText with [a link](https://a.example).\n";
    assert.equal(pageOf(readme), "# A\n\nText with [a link](https://a.example).\n");
});

test("what is new is the section of the version, in a line", () => {
    const changes =
        "# Changes\n\n## 1.10.0\n\n- Reads `xlsx` too\n- **Faster**\n\n## v1.1.0 (2026-12-01)\n\nOne thing.\n\n## 1.0.0";
    assert.equal(newsOf(changes, "1.10.0"), "Reads xlsx too. Faster");
    assert.equal(newsOf(changes, "1.1.0"), "One thing");
    assert.equal(newsOf(changes, "1.0.0"), undefined);
    // An item that goes on in the next line is one sentence.
    const wrapped = "## 2.0.0\n\n- Reads `xlsx`\n  too. And\n  `csv`\n- Faster\n\nIt is\nnew.\n";
    assert.equal(newsOf(wrapped, "2.0.0"), "Reads xlsx too. And csv. Faster. It is new");
    assert.equal(newsOf(changes, "1.1"), undefined);
    assert.equal(newsOf(`## 1.0.0\n\n${"word ".repeat(200)}`, "1.0.0").length, 500);
});

test("tests and pictures stay out of the package", () => {
    const paths = ["main.ts", "test/main.test.ts", "pictures/1.png", "CHANGELOG.md", "README.md", "src/test/a.ts"];
    assert.deepEqual(paths.filter(isPacked), ["main.ts", "README.md", "src/test/a.ts"]);
});

test("each value of a JSON has its line", () => {
    const text = '{\n  "a": [\n    1,\n    { "b": "x: [y]" }\n  ],\n  "c": {\n    "d e": null\n  }\n}';
    assert.deepEqual(
        [...linesOf(text)],
        [
            ["", 1],
            ["a", 2],
            ["a[0]", 3],
            ["a[1]", 4],
            ["a[1].b", 4],
            ["c", 6],
            ["c.d e", 7],
        ],
    );
    assert.deepEqual(readJson("\ufeff[1]"), { value: [1] });
    for (const [broken, line] of [
        ['{\n"a": 1,\n}', 3],
        ['{\n"a": 1\n', 3],
        ["[1,\n2 3]", 2],
        ["", 1],
    ]) {
        assert.equal(readJson(broken).fault.line, line, broken);
    }
});
