// What a plugin shows, as Glint reads it. The page with one block of each kind goes to a file, which
// `glint_model::plugins::page` reads in a test of its own: so both sides mean the same.

import assert from "node:assert/strict";
import { readFile, writeFile } from "node:fs/promises";
import { test } from "node:test";
import { Item } from "../files.js";
import { looks } from "../looks.js";
import { app } from "../now.js";
import { Shown, ui } from "../page.js";
import { pictureOf } from "../picture.js";

const read = (view) => JSON.parse(new Shown(view).json);
const blocks = (...view) => read(view).blocks;
const nothing = () => {};
const THEME = { glint: "theme", version: 1, name: "Dusk", mode: "dark", style: {} };

const EACH_BLOCK = new URL("each-block.json", import.meta.url);

const item = new Item({ path: "C:\\cat.jpg", name: "cat.jpg", isFolder: false, isLink: false, size: 1, modified: 0 });
const GROUPED = [
    [item, { chip: "new", tone: "good" }],
    ["b.txt", { chip: "left" }],
    ["c.txt", null],
];

test("a field says what Glint has in it where the plugin's value can't be", () => {
    const [{ form }] = blocks(
        ui.slider("Light", 100, { min: 5, max: 97 }),
        ui.number("Width", 0, { min: 1 }),
        ui.choice("Kind", "none", ["a", "b"]),
        ui.choice("Size", 2, [1, 2]),
        ui.number("Height", undefined, { min: 1 }),
    );
    assert.deepEqual(
        form.map(({ value }) => value),
        [97, 1, "a", "2", null],
    );
});

test("a page with each block is as Glint reads it", async () => {
    const shown = new Shown(
        ui.page(
            "Each block",
            ui.text`**Two** files in ${"C:\\my_[files]"}`,
            ui.note("Nothing was changed", "good"),
            ui.facts({
                Name: "a.txt",
                Size: { size: 1536 },
                Changed: new Date(1_700_000_000_000),
                Long: { duration: 90 },
                "Made by": { code: "make  -B" },
            }),
            ui.table(["Name", { title: "Size", kind: "size" }], [["a.txt", 10], ["b"]]),
            ui.table(
                [
                    { title: "Name", value: "name" },
                    { title: "Size", kind: "size", value: (row) => row.bytes },
                    { title: "Changed", kind: "date", value: "changed" },
                    { title: "Hidden", kind: "yesno", value: "isHidden" },
                ],
                [
                    { name: "a.txt", bytes: 10, changed: new Date(1_700_000_000_000), isHidden: false },
                    { name: "b", isHidden: true },
                ],
                { id: "files", pick: "many", open: nothing, total: 20_000 },
            ),
            ui.table(["File", "State"], GROUPED, {
                pick: "one",
                picked: [GROUPED[1]],
                change: nothing,
                group: ([, state]) => (state ? "Changed" : "As it was"),
                menu: [
                    { label: "Compare", icon: "git-compare", press: nothing, when: ([, state]) => state },
                    { label: "Forget", danger: true, press: nothing },
                ],
                item: ([file]) => (file === "b.txt" ? "C:\\b.txt" : file.path),
            }),
            ui.tiles([1, 2], {
                picture: (page) => item.picture({ page }).fit(200, 300),
                title: (page) => `Page ${page}`,
                detail: (page) => (page === 2 ? "Turned" : ""),
                pick: true,
                order: nothing,
                item: () => item,
                menu: [{ label: "Turn", press: nothing }],
            }),
            ui.bars([
                ["Pictures", { size: 3000 }],
                ["Music", { size: 1500 }],
            ]),
            ui.input("Name", "New", { hint: "Of the file", placeholder: "a.txt", lines: 3, code: true }),
            ui.secret("Password", "", { placeholder: "Of the server", wrong: "Nobody is called that" }),
            ui.number("Width", 640, { min: 1, max: 10_000, unit: "px" }),
            ui.slider("Quality", 80, { step: 1, change: nothing }),
            ui.choice("Kind", 2, [1, { value: 2, label: "Two" }], { id: "kind" }),
            ui.switch("Smaller only", true, { off: true }),
            ui.picture({ data: new Uint8Array(8), width: 2, height: 1 }, "Two pixels"),
            ui.picture(new TextEncoder().encode("<svg/>"), "", {
                id: "map",
                drag: nothing,
                pan: nothing,
                zoom: nothing,
            }),
            ui.compare(
                item,
                item
                    .picture()
                    .fit(800)
                    .put(pictureOf(new Uint8Array(3)), 10, 20, 50),
                "A cat",
            ),
            ui.progress(1, 3, "a.txt"),
            ui.columns([ui.text("Left")], [ui.text("Right"), ui.note("Mind this", "warn")]),
            ui.tabs(
                "text",
                [
                    { value: "colors", label: "Colors", icon: "palette" },
                    { value: "text", label: "Text" },
                ],
                nothing,
            ),
            ui.color("Accent", "#F80", { change: nothing }),
            ui.picture(looks.picture(THEME, { isDark: true, shows: "tiles" }), "Dusk", {
                id: "wheel",
                handles: [{ across: 0.5, down: 0.25, label: "Accent", color: "#1d4ed8" }],
                move: nothing,
                draw: nothing,
            }),
            ui.tiles(["art:lighthouse"], {
                id: "signs",
                picture: (sign) => looks.sign(sign),
                size: "small",
                ratio: 1,
            }),
            looks.rows(["glow", "radius"]),
            looks.section("weather"),
            looks.wheel([{ across: 0.75, down: 0.5, light: 0.7, label: "Accent", sets: ["accent"] }], {
                turns: [0],
                move: nothing,
                relight: nothing,
            }),
            looks.fill("window"),
            looks.readings(),
            looks.blocks(),
            looks.specks(),
            looks.day(),
            looks.places(),
            looks.handles(),
            looks.pad("scene"),
            looks.changed(nothing),
            ui.dropped("Read it", nothing, { types: ["json", "Yaml"] }),
            ui.button("Undo", nothing, { icon: "undo-2", small: true, keys: "Ctrl+Z" }),
            ui.button("Go", nothing, { main: true, closes: true, icon: "check" }),
            ui.button("Delete", nothing, { danger: true, off: true }),
            ui.button("Close"),
        ),
    );
    const json = JSON.parse(shown.json);
    // For when a page has something new: `node test/page.test.js --write`, and then the test in Rust.
    if (process.argv.includes("--write")) await writeFile(EACH_BLOCK, `${JSON.stringify(json, null, 2)}\n`);
    assert.deepEqual(json, JSON.parse(await readFile(EACH_BLOCK, "utf8")));
    assert.deepEqual(
        shown.pictures.map(({ length }) => length),
        [8, 6, 3],
    );
});

test("a page can be a text, a block, a list, or what a function makes of these", () => {
    const text = [{ id: "text", text: "Done" }];
    for (const view of [
        "Done",
        ui.text("Done"),
        ["Done"],
        () => "Done",
        () => [[ui.text("Done")]],
        ui.page("", "Done"),
    ]) {
        assert.deepEqual(read(view).blocks, text);
    }
    assert.equal(read(ui.page("Two files", "Done")).title, "Two files");
    assert.deepEqual(read(undefined).blocks, []);
});

test("what isn't there just now is left out", () => {
    const shown = blocks(
        false,
        null,
        undefined,
        "",
        true,
        [],
        [[false]],
        ui.facts([
            ["Width", null],
            ["Height", 0],
        ]),
        ui.facts({ Artist: undefined, Album: null }),
        "Done",
    );
    assert.deepEqual(shown, [
        { id: "facts", facts: [["Height", 0]] },
        { id: "text", text: "Done" },
    ]);
    assert.deepEqual(blocks(ui.facts({})), []);
});

test("a column without anything in it takes no room", () => {
    const [{ columns }] = blocks(ui.columns(false, ui.note("a"), [null, ui.facts({})]));
    assert.deepEqual(columns, [[{ id: "note", note: "a" }]]);
    assert.deepEqual(blocks(ui.columns(null, [])), []);
});

test("a value in a text is no Markdown", () => {
    const text = (...what) => blocks(ui.text(...what))[0].text;
    assert.equal(text`${"*.txt"} and ${"[a](b)"}`, "\\*\\.txt and \\[a\\]\\(b\\)");
    assert.equal(text`# ${"two\n# lines"}`, "# two \\# lines");
    assert.equal(text("**bold**"), "**bold**");
    assert.equal(text`${"a.b"}, \`${"a.b\n*`"}\`, ${"a.b"}`, "a\\.b, `a.b *\u02cb`, a\\.b", "in code all is as it is");
    assert.equal(text`\`\`\`json\n${'{\n  "`": 1\n}'}\n\`\`\`\n${"*"}`, '```json\n{\n  "\u02cb": 1\n}\n```\n\\*');
    assert.equal(text`${3} files\n`, "3 files\n");
    app.isRightToLeft = true;
    assert.equal(text`${"a.txt"}`, "\u202aa\\.txt\u202c");
    app.isRightToLeft = false;
});

test("code stands as it is, whatever is in it", () => {
    const textOf = (...code) => JSON.parse(new Shown(ui.code(...code)).json).blocks[0].text;
    assert.equal(textOf("a *b*\n", "diff"), "```diff\na *b*\n```");
    assert.equal(textOf("```js\n```"), "````\n```js\n```\n````");
    const long = textOf("0123456789\n".repeat(10_000)).split("\n");
    assert.deepEqual(long.slice(-3), ["0123456789", "…", "```"]);
    assert.ok(long.length < 6_000);
});

test("fields one after another are one form, and buttons one line", () => {
    const shown = blocks(
        ui.input("A", ""),
        ui.input("B", "", { wrong: false }),
        "Between",
        ui.input("C", ""),
        ui.button("1"),
        ui.button("2"),
    );
    assert.deepEqual(
        shown.map(({ id, form, buttons }) => [id, form?.length ?? buttons?.length]),
        [
            ["form", 2],
            ["text", undefined],
            ["form 2", 1],
            ["buttons", 2],
        ],
    );
});

test("everything on a page has its own name", () => {
    const view = [ui.input("Name", ""), ui.input("Name", ""), ui.table(["A"], []), ui.table(["A"], [])];
    const [form, ...tables] = blocks(view);
    assert.deepEqual(
        form.form.map(({ id }) => id),
        ["Name", "Name 2"],
    );
    assert.deepEqual(
        tables.map(({ id }) => id),
        ["table", "table 2"],
    );
    const twice = /Two things on one page have the id "x"/;
    assert.throws(() => blocks(ui.table(["A"], [], { id: "x" }), ui.table(["A"], [], { id: "x" })), twice);
    assert.throws(() => blocks(ui.input("A", "", { id: "x" }), ui.input("B", "", { id: "x" })), twice);
});

test("rows can be lists or anything else, and those that are too many are counted", () => {
    const shown = blocks(
        ui.table(
            ["N"],
            Array.from({ length: 6_000 }, (_, n) => [n]),
        ),
    )[0].table;
    assert.deepEqual([shown.rows.length, shown.total], [5_000, 6_000]);
    const map = new Map([
        ["a", 1],
        ["b", 2],
    ]);
    assert.deepEqual(blocks(ui.table(["Key", "Value"], map))[0].table.rows, [
        ["a", 1],
        ["b", 2],
    ]);
    assert.throws(() => blocks(ui.table(["Name"], [{ Name: "a" }])), /The column "Name" needs a `value`/);
});

test("a row or a tile stands for the item that is there", () => {
    const folder = new Item({ ...item, path: "C:\\Cats", name: "Cats", isFolder: true });
    const itemsOf = (block) => {
        const { table, tiles } = blocks(block)[0];
        return (table ?? tiles).items;
    };
    const place = { path: "C:\\cat.jpg" };
    assert.equal(itemsOf(ui.table(["File"], [[item], ["b"]])), undefined, "it is in its cell");
    assert.deepEqual(itemsOf(ui.table([{ title: "Name", value: "name" }], [folder, item])), [
        { path: "C:\\Cats", isFolder: true },
        place,
    ]);
    const about = { item: ({ of }) => of };
    const name = [{ title: "Name", value: "name" }];
    assert.deepEqual(itemsOf(ui.table(name, [{ name: "a" }, { name: "b", of: "C:\\cat.jpg" }], about)), [null, place]);
    assert.equal(itemsOf(ui.table(name, [{ name: "a" }], about)), undefined);
    const picture = (thing) => thing.of ?? null;
    assert.deepEqual(itemsOf(ui.tiles([{ of: item }, {}], { picture })), [place, null], "a picture is a file too");
    assert.deepEqual(itemsOf(ui.tiles([item], { picture: () => folder })), [place]);
    assert.equal(itemsOf(ui.tiles([{ of: item }], { picture, item: () => null })), undefined, "the plugin says so");
    assert.throws(
        () => blocks(ui.table(name, [{ name: "a", of: "cat.jpg" }], about)),
        /An item or its whole path was expected, and not "cat.jpg"/,
    );
});

test("a name can say where its file is", () => {
    const [{ facts }] = blocks(
        ui.facts([
            ["Item", item],
            ["Name", { file: "cats\\cat.jpg", path: item.path }],
            ["Folder", { folder: "Cats", path: "\\\\server\\Cats" }],
            ["New", { file: "new.jpg" }],
        ]),
    );
    assert.deepEqual(
        facts.map(([, value]) => value),
        [
            { file: "cat.jpg", isFolder: false, path: "C:\\cat.jpg" },
            { file: "cats\\cat.jpg", path: "C:\\cat.jpg" },
            { file: "Cats", isFolder: true, path: "\\\\server\\Cats" },
            { file: "new.jpg" },
        ],
    );
    assert.throws(() => blocks(ui.facts({ A: { file: "a", path: "a" } })), /whole path was expected, and not "a"/);
});

test("an entry in the menu of a row is there for those that it is for", () => {
    const called = [];
    const rows = [{ name: "a", isOld: true }, { name: "b" }];
    const press = ({ name }, { picked }) => called.push([name, picked]);
    const menu = [
        { label: "Renew", when: ({ isOld }) => isOld, press },
        false,
        { label: "Forget", danger: true, press },
    ];
    const shown = new Shown(ui.table([{ title: "Name", value: "name" }], rows, { pick: "many", menu }));
    const [{ table }] = JSON.parse(shown.json).blocks;
    assert.deepEqual(table.menu, [
        { label: "Renew", press: "menu 0 table", without: [1] },
        { label: "Forget", danger: true, press: "menu 1 table" },
    ]);
    shown.functions.get("menu 1 table")({ picked: [rows[0]] }, { row: 1 });
    assert.deepEqual(called, [["b", [rows[0]]]]);
    const many = (count) => Array.from({ length: count }, () => ({ label: "a", press }));
    assert.throws(() => blocks(ui.table(["N"], [], { menu: many(21) })), {
        name: "RangeError",
        message: "21 entries of a menu: there can be 20",
    });
    assert.throws(() => blocks(ui.table(["N"], [], { menu: [{ label: "a" }] })), /A function was expected/);
});

test("a page that Glint wouldn't take isn't shown", () => {
    const many = (count, make) => Array.from({ length: count }, (_, at) => make(at));
    const fails = (view, why) => assert.throws(() => blocks(view), { name: "RangeError", message: why });
    fails(
        many(201, () => ui.note("a")),
        "201 blocks on a page: there can be 200",
    );
    assert.equal(blocks(many(200, () => ui.note("a"))).length, 200);
    fails(ui.plain("ä".repeat(140_000)), "280000 bytes of text on a page: there can be 262144");
    fails(ui.table(many(101, String), []), "101 columns of a table: there can be 100");
    fails(ui.bars(many(1_001, (at) => [`${at}`, at])), "1001 bars: there can be 1000");
    fails(ui.facts(many(5_001, (at) => [`${at}`, at])), "5001 facts: there can be 5000");
    fails(ui.columns("a", "b", "c", "d"), "4 columns side by side: there can be 3");
    fails(ui.columns("a", ["b", ui.columns("c")]), "Columns can't be in others");
    fails(ui.choice("Size", 1, many(1_001, Number)), "1001 choices: there can be 1000");
    fails(ui.choice("Size", 1, []), 'There is nothing to choose from in "Size"');
    fails(
        many(101, (at) => ui.input(`${at}`)),
        "101 fields one after another: there can be 100",
    );
});

test("a number that is too long to be exact is a text", () => {
    const [{ facts }] = blocks(ui.facts({ Small: 12n, Large: 2n ** 53n + 1n, Below: -(2n ** 60n) }));
    assert.deepEqual(facts, [
        ["Small", 12],
        ["Large", "9007199254740993"],
        ["Below", "-1152921504606846976"],
    ]);
});

test("mistakes are told where they are made", () => {
    assert.throws(() => blocks({ lable: "Go" }), /This is no block of a page: \{"lable":"Go"\}/);
    assert.throws(() => blocks(ui.button("Go", "go")), /A function was expected, and not go/);
    assert.throws(() => blocks(ui.input("A", "", { change: true })), /A function was expected/);
    assert.throws(() => blocks(ui.facts({ A: { b: 1 } })), /Neither a text nor a number: \{"b":1\}/);
    assert.throws(() => read(async () => "Done"), /What is shown can't wait/);
});

test("a picture is as it was when it was shown", () => {
    const pixels = new Uint8Array(4);
    const shown = new Shown(ui.picture({ data: pixels, width: 1, height: 1 }));
    pixels.fill(255);
    assert.deepEqual([...shown.pictures[0]], [0, 0, 0, 0]);
    assert.ok(!new Shown(ui.picture({ data: pixels, width: 1, height: 1 })).isLike(shown));
    pixels.fill(0);
    assert.ok(new Shown(ui.picture({ data: pixels, width: 1, height: 1 })).isLike(shown));
});

test("what is filled in comes back as the plugin has it", () => {
    const rows = [{ name: "a" }, { name: "b" }];
    const shown = new Shown([
        ui.choice("Width", 640, [640, 1280]),
        ui.input("Name", ""),
        ui.table([{ title: "Name", value: "name" }], rows, { pick: "many" }),
    ]);
    const held = { fields: { Width: "1280", Name: "new", Gone: "x" }, picked: { table: [1, 7], gone: [0] } };
    const { fields, picked } = shown.filled(held);
    assert.deepEqual(fields, { Width: 1280, Name: "new" });
    assert.equal(picked[0], rows[1]);
    assert.equal(picked.length, 1);
});
