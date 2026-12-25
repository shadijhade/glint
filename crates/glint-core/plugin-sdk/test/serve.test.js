// The functions of a plugin run as Glint has them run, seen from a test of a plugin (`glint/test`).

import assert from "node:assert/strict";
import { setTimeout as sleep } from "node:timers/promises";
import { after, test } from "node:test";
import { app, fetch, folders, pictureOf, plugin, store, ui } from "../glint.js";
import { Served } from "../serve.js";
import { Talk } from "../talk.js";
import { startGlint } from "../test.js";

const FILE = "D:\\Work\\a.txt";

// Node 22 gives up on a test while nothing but a wait that holds nobody up is left, such as the one for a stopped function.
const awake = setInterval(() => {}, 1000);
after(() => clearInterval(awake));

/** Glint with a plugin whose one command is `run`, on `a.txt`. */
async function glintWith(run, more = {}) {
    const manifest = { commands: [{ label: "Run", call: "run" }], may: [{ read: "chosen", why: "Reads it" }] };
    return startGlint({ plugin: plugin({ commands: { run } }), manifest, files: { [FILE]: "Hello" }, ...more });
}

/** The page of that command once its function has ended. */
const pageOf = async (run, more) => (await glintWith(run, more)).run("Run", FILE);

test("a command gets the chosen items, and what it returns is shown", async () => {
    const page = await pageOf(({ items: [item] }) =>
        ui.page("One file", ui.facts({ Name: item.name, Type: item.type })),
    );
    assert.equal(page.title, "One file");
    assert.deepEqual(page.facts, { Name: "a.txt", Type: "txt" });
});

test("a command that shows nothing has no page", async () => {
    const page = await pageOf(({ notify }) => notify("Done"));
    assert.deepEqual([page.blocks, page.notices], [[], ["Done"]]);
});

test("a page is drawn again after each of its functions, from the variables as they are then", async () => {
    let count = 0;
    const page = await pageOf(({ show }) => {
        show(() => [`${count} times`, ui.button("More", () => void count++)]);
    });
    assert.deepEqual(page.texts, ["0 times"]);
    await page.press("More");
    await page.press("More");
    assert.deepEqual(page.texts, ["2 times"]);
});

test("the page is as the function left it, also when that failed", async () => {
    let state = "new";
    const glint = await glintWith(({ show }) => {
        show(() => [
            state,
            ui.button("Fail", () => {
                state = "half done";
                throw new Error("There is no table in it");
            }),
        ]);
    });
    const page = await glint.run("Run", FILE);
    await assert.rejects(page.press("Fail"), { name: "Error", message: "There is no table in it" });
    assert.deepEqual(page.texts, ["half done"]);
    assert.equal(glint.log.length, 1);
    assert.ok(page.isOpen);
});

test("a fault in the plugin tells where it is", async () => {
    const glint = await glintWith(function theFunction() {
        return missing.name;
    });
    await assert.rejects(glint.run("Run", FILE), (error) => {
        assert.equal(error.message, "ReferenceError: missing is not defined");
        return error.cause.stack.includes("theFunction");
    });
});

test("a plugin has only what it says it has", async () => {
    const manifest = {
        commands: [
            { label: "Run", call: "toString" },
            { label: "Walk", call: "walk" },
        ],
    };
    const glint = await startGlint({ plugin: plugin({ commands: {} }), manifest });
    await assert.rejects(glint.run("Run"), /The plugin has no function "toString" among its `commands`/);
    await assert.rejects(glint.run("walk"), /no function "walk"/);
    await assert.rejects(async () => glint.run("Fly"), /plugin\.json has no command "Fly"/);
    await assert.rejects(startGlint({ plugin: undefined, manifest }), /has no `export default plugin/);
});

test("a function gets what is filled in and ticked", async () => {
    const got = [];
    const rows = [{ name: "a" }, { name: "b" }, { name: "c" }];
    const page = await pageOf(() => [
        ui.choice("Size", 640, [640, 1280]),
        ui.number("Copies", 1, { min: 1, max: 9 }),
        ui.table([{ title: "Name", value: "name" }], rows, { pick: "many", open: (row) => got.push(row.name) }),
        ui.button("Go", ({ fields, picked }) => got.push(fields, picked)),
    ]);
    await page.fill("Size", 1280);
    await page.fill("Copies", 50);
    await page.tick(0, 2);
    await page.press("Go");
    await page.open(1);
    assert.deepEqual(got, [{ Size: 1280, Copies: 9 }, [rows[0], rows[2]], "b"]);
    await assert.rejects(page.fill("Size", 7), /"7" is none of the choices/);
    await assert.rejects(page.press("Stop"), /No button says "Stop": Go/);
});

test("what is ticked is told at once, and only that of the same table", async () => {
    let size = 0;
    const files = [
        { name: "a", size: 1 },
        { name: "b", size: 20 },
        { name: "c", size: 300 },
    ];
    const columns = [{ title: "Name", value: "name" }];
    const page = await pageOf(({ show }) => {
        const change = (picked, filled) => {
            assert.deepEqual(filled.picked, picked);
            size = picked.reduce((sum, file) => sum + file.size, 0);
        };
        show(() => [
            ui.table(columns, files, { pick: "many", picked: files.slice(0, 1), change }),
            ui.table(columns, files, { pick: "many" }),
            ui.button(`Free ${size} bytes`),
        ]);
    });
    await page.tick(2);
    assert.deepEqual(page.buttons, ["Free 301 bytes"]);
    assert.deepEqual(page.ticked, { table: [0, 2], "table 2": [] });
});

test("what was ticked is told once, and before the button that is pressed after it", async () => {
    const heard = [];
    const rows = ["a", "b", "c"].map((name) => [name]);
    const page = await pageOf(({ show }) => {
        const change = (picked) => heard.push(picked.join());
        show(() => [
            ui.table(["Name"], rows, { id: "names", pick: "many", picked: [rows[0]], change }),
            ui.button("Go", ({ picked }) => heard.push(`go ${picked.join()}`)),
        ]);
    });
    await page.press("Go");
    assert.deepEqual(heard.splice(0), ["go a"], "the plugin has ticked that itself");
    await page.list("names").tick(1, 2);
    await page.press("Go");
    assert.deepEqual(heard.splice(0), ["a,b,c", "go a,b,c"]);
    // The button is pressed before the plugin has heard of the tick.
    await Promise.all([page.untick(0), page.press("Go")]);
    assert.deepEqual(heard.splice(0), ["b,c", "go b,c"]);
    await assert.rejects(page.tick(3), /There is no number 3 in "names": it has 3/);
    assert.throws(() => page.list("files"), /No table and no tiles have the id "files": names/);
});

test("a tick goes with what it is on", async () => {
    let rows = ["a", "b", "c", "d"];
    let picked = ["b"];
    const page = await pageOf(({ show }) => {
        const table = () =>
            ui.table(
                [{ title: "Name", value: String }],
                rows.map((name) => name),
                { pick: "many", picked, group: (name) => ({ id: name, title: "Group" }) },
            );
        const says = (label, now, says = picked) => ui.button(label, () => void ([rows, picked] = [now, says]));
        show(() => [
            table(),
            says("New above", ["n", "a", "b", "c", "d"]),
            says("Picks it", ["m", "a", "b", "c", "d"], ["m", "b"]),
            says("Fewer", ["d", "b"]),
            says("Others", ["d", "b", "a"], ["a"]),
        ]);
    });
    await page.tick(3);
    assert.deepEqual([page.ticked, page.list("table").heads.length], [{ table: [1, 3] }, 4]);
    await page.press("New above");
    assert.deepEqual(page.ticked, { table: [2, 4] });
    await page.press("Picks it");
    assert.deepEqual(page.ticked, { table: [0, 2, 4] }, "what is new is ticked as the plugin says");
    await page.press("Fewer");
    assert.deepEqual(page.ticked, { table: [0, 1] });
    await page.press("Others");
    assert.deepEqual(page.ticked, { table: [2] }, "the plugin says something else than before");
});

test("the only one that is ticked is ticked again if the plugin says so", async () => {
    let on = "b";
    let again = 0;
    const names = ["a", "b", "c"];
    const page = await pageOf(({ show }) => {
        const change = ([name]) => {
            if (name) on = name;
            else again += 1;
        };
        show(() => ui.table([{ title: "Name", value: String }], names, { pick: "one", picked: [on], change }));
    });
    await page.untick(1);
    assert.deepEqual([again, page.ticked], [1, { table: [1] }]);
    await page.tick(2);
    await page.untick(2);
    assert.deepEqual([again, page.ticked], [2, { table: [2] }]);
});

test("a test chooses a command only for items that Glint offers it for", async () => {
    const commands = [
        { label: "Join", types: ["csv", "tsv"], atLeast: 2 },
        { label: "Open", types: ["csv"], kinds: "any" },
        { label: "Compare", kinds: "files", atMost: 2 },
        { label: "Tidy up", scope: "folders" },
        { label: "Count", scope: "items" },
        { label: "New", types: ["csv"], scope: "both" },
    ].map((command) => ({ ...command, call: "does" }));
    const manifest = { commands, previews: [{ label: "Table", call: "does", types: ["csv"] }] };
    const does = () => "Done";
    const files = { "C:\\a.csv": "", "C:\\B.TSV": "", "C:\\c.txt": "", "C:\\d": null };
    const glint = await startGlint({ plugin: plugin({ commands: { does }, previews: { does } }), manifest, files });
    const [csv, tsv, txt, folder] = Object.keys(files);
    for (const [command, ...paths] of [
        ["Join", csv, tsv],
        ["Open", csv, folder],
        ["Open"],
        ["Compare", csv, txt],
        ["Tidy up", folder],
        ["Count", folder, txt],
        ["New", folder],
    ]) {
        assert.deepEqual((await glint.run(command, ...paths)).texts, ["Done"]);
    }
    await glint.preview("Table", csv);
    const why = async (command, ...paths) => {
        const { message } = await glint.run(command, ...paths).catch((error) => error);
        return /for (.*), so Glint doesn't offer it here$/.exec(message)[1];
    };
    assert.deepEqual(
        [
            await why("Join", csv),
            await why("Join", csv, txt),
            await why("Join", csv, folder),
            await why("Compare", csv, tsv, txt),
            await why("Compare", folder, csv),
            await why("Compare", folder),
            await why("Tidy up", csv),
        ],
        [
            "2 or more items",
            "files that end in .csv, .tsv, and not for C:\\c.txt",
            "files alone",
            "2 items at most",
            "files alone",
            "files alone",
            "the empty space in a folder",
        ],
    );
    await assert.rejects(glint.preview("Table", txt), /files that end in \.csv, and not for C:\\c\.txt/);
});

test("what is in a picture is moved as the person drags, pans and zooms it", async () => {
    const pixels = { data: new Uint8Array(4), width: 1, height: 1 };
    const place = { x: 0, y: 0, times: 1, aside: "" };
    const page = await pageOf(({ show }) => {
        show(() => [
            ui.facts(place),
            ui.input("Name", "a"),
            ui.picture(pixels, "It stays as it is"),
            ui.picture(pixels, "A map", {
                drag(across, down, { fields }) {
                    place.x += across;
                    place.y += down;
                    place.name = fields.Name;
                },
                pan: (across, down, { fields }) => void (place.aside = `${across} ${down} ${fields.Name}`),
                zoom(times, { across, down, fields }) {
                    place.times *= times;
                    place.at = `${across} ${down} ${fields.Name}`;
                },
            }),
        ]);
    });
    await page.fill("Name", "b");
    await page.drag(0.25, -0.5);
    await page.drag(0.5);
    await page.pan(0.5);
    await page.zoom(1.5);
    const moved = { x: 0.75, y: -0.5, times: 1.5, aside: "0.5 0 b", name: "b", at: "0.5 0.5 b" };
    assert.deepEqual(page.facts, moved);
    await page.zoom(2, { across: 0.25 });
    assert.deepEqual(page.facts, { ...moved, times: 3, at: "0.25 0.5 b" });
    const still = await pageOf(() => ui.picture(pixels, "", { drag() {} }));
    await assert.rejects(still.pan(1), /There is no picture to pan on the page/);
    await assert.rejects(
        pageOf(() => ui.picture(pixels, "", { zoom: 2 })),
        /A function was expected, and not 2/,
    );
});

test("a picture that takes long to draw is told whether the person moves it just now", async () => {
    const pixels = { data: new Uint8Array(4), width: 1, height: 1 };
    const drawn = [];
    const view = () => ui.picture(({ isMoving }) => (drawn.push(isMoving), pixels), "", { drag() {}, zoom() {} });
    const page = await pageOf(({ show }) => show(() => [ui.button("Save", () => {}), view()]));
    assert.deepEqual(drawn.splice(0), [false, false]);
    await page.drag(1);
    assert.deepEqual(drawn.splice(0), [true, false], "in a test they rest at once");
    await page.zoom(2);
    assert.deepEqual(drawn.splice(0), [true, false]);
    await page.press("Save");
    assert.deepEqual(drawn.splice(0), [false]);
});

test("ticks go with the tiles that somebody moves", async () => {
    let pages = [1, 2, 3, 4];
    const page = await pageOf(({ items: [item], show }) => {
        show(() =>
            ui.tiles(pages, {
                picture: (page) => item.picture({ page }),
                title: (page) => `Page ${pages.indexOf(page) + 1}`,
                pick: "many",
                order: (things) => void (pages = things),
            }),
        );
    });
    await page.tick(0, 2);
    await page.order(3, 0, 1, 2);
    assert.deepEqual([pages, page.ticked], [[4, 1, 2, 3], { tiles: [1, 3] }]);
    assert.deepEqual(
        page.tiles.map(({ title }) => title),
        ["Page 1", "Page 2", "Page 3", "Page 4"],
    );
    await assert.rejects(page.order(0, 1), /Each of the 4 tiles has to have a place/);
    await assert.rejects(page.open(0), /There is nothing to open/);
});

test("somebody does with a row or a tile what the plugin has in its menu", async () => {
    let rows = [{ name: "a", isOld: true }, { name: "b" }, { name: "c" }];
    const heard = [];
    const page = await pageOf(({ items: [item], show }) => {
        show(() => [
            ui.input("Name", ""),
            ui.table([{ title: "Name", value: "name" }], rows, {
                pick: "many",
                item: ({ name }) => name === "b" && item,
                menu: [
                    { label: "Renew", when: ({ isOld }) => isOld, press: ({ name }) => heard.push(name) },
                    { label: "Forget", press: (row) => void (rows = rows.filter((other) => other !== row)) },
                    {
                        label: "Name",
                        press: ({ name }, { fields, picked }) => heard.push([name, fields.Name, picked.length]),
                    },
                ],
            }),
            ui.tiles([item], { picture: (item) => item, title: () => "It" }),
        ]);
    });
    assert.deepEqual(
        [page.menu(0), page.menu(1)],
        [
            ["Renew", "Forget", "Name"],
            ["Forget", "Name"],
        ],
    );
    assert.deepEqual(page.list("table").items, [undefined, FILE, undefined]);
    assert.deepEqual([page.list("tiles").items, page.list("tiles").menu(0)], [[FILE], []]);
    await page.choose("Renew", 0);
    await page.choose("Forget", 0);
    assert.deepEqual(
        [page.rows, page.list("table").items],
        [
            [["b"], ["c"]],
            [FILE, undefined],
        ],
    );
    await page.fill("Name", "new");
    await page.tick(0);
    await page.choose("Name", 1);
    assert.deepEqual(heard, ["a", ["c", "new", 1]]);
    await assert.rejects(page.choose("Renew", 0), /No entry for number 0 in "table" says "Renew": Forget, Name/);
    await assert.rejects(page.choose("Forget", 2), /There is no number 2 in "table": it has 2/);
    const bare = await pageOf(() => ui.table(["A"], [["a"]]));
    assert.throws(() => bare.menu(0), /There is nothing with a menu on the page/);
});

test("a page with a sign that isn't there fails", async () => {
    const shows = (block) => pageOf(() => block);
    const press = () => {};
    const none = /^Error: There is no sign "trash-can" at https:\/\/lucide\.dev\/icons\. Did you mean "trash"/;
    const menu = [{ label: "Away", icon: "trash-can", press }];
    for (const block of [
        ui.columns([ui.button("Away", press, { icon: "trash-can" })], []),
        ui.tabs("a", [{ value: "a", label: "Away", icon: "trash-can" }], press),
        ui.table(["Name"], [["a"]], { menu }),
        ui.tiles(["a"], { title: String, menu }),
    ]) {
        await assert.rejects(shows(block), none);
    }
    // One that was called something else once is there.
    let icon = "trash-2";
    const page = await shows(() => ui.button("Go", () => void (icon = "trash-can"), { icon }));
    assert.deepEqual(page.buttons, ["Go"]);
    await assert.rejects(page.press("Go"), none);
});

test("a change is told once, and before the button that is pressed after it", async () => {
    const heard = [];
    let name = "old";
    const page = await pageOf(({ show }) => {
        show(() => [
            ui.input("Name", name, { change: (value) => heard.push((name = value)) }),
            ui.input("Other", "", { change: (value) => heard.push(value) }),
            ui.button("Go", ({ fields }) => heard.push(`go ${fields.Name}`)),
        ]);
    });
    await page.fill("Name", "new");
    assert.deepEqual(heard, ["new"]);
    await page.press("Go");
    assert.deepEqual(heard, ["new", "go new"]);
    assert.deepEqual(page.fields, { Name: "new", Other: "" });
});

test("a press is no change of what the person left as it was", async () => {
    const heard = [];
    let isOther = false;
    const page = await pageOf(({ show }) => {
        const draws = () => [
            ui.input("Name", isOther ? "other" : "one", { change: (name) => heard.push(name) }),
            ui.table(["Row"], [["a"], ["b"]], {
                id: "rows",
                pick: "one",
                picked: [isOther ? 1 : 0],
                change: (rows) => heard.push(rows),
            }),
            ui.button("Other", async () => {
                isOther = true;
                show(draws);
                await sleep(20);
            }),
            ui.button("Go", () => heard.push("go")),
        ];
        show(draws);
    });
    // The person presses the second button on the page as it was, while the first one has the plugin say something else.
    const other = page.press("Other");
    const go = page.press("Go");
    await Promise.all([other, go]);
    assert.deepEqual(heard, ["go"]);
});

test("a field takes what the plugin makes of what was typed", async () => {
    let code = "";
    const page = await pageOf(({ show }) => {
        show(() => ui.input("Code", code, { change: (value) => void (code = value.toUpperCase()) }));
    });
    await page.fill("Code", "ab");
    assert.deepEqual(page.fields, { Code: "AB" });
});

test("while a change waits, all that the person hasn't changed is as the plugin says", async () => {
    const [begun, over] = [Promise.withResolvers(), Promise.withResolvers()];
    const rows = [["a"], ["b"]];
    let [accent, radius, row] = ["blue", 4, rows[0]];
    const page = await pageOf(({ show }) => {
        const draws = () => [
            ui.input("Accent", accent, { change: (value) => void (accent = value) }),
            ui.slider("Radius", radius, { min: 0, max: 20, change: (value) => void (radius = value) }),
            ui.table(["Row"], rows, {
                id: "rows",
                pick: "one",
                picked: [row],
                change: ([one]) => void (row = one),
            }),
            ui.button("Ask", async () => {
                await begun.promise;
                // As a tool does that an agent uses meanwhile.
                [accent, radius, row] = ["red", 9, rows[1]];
                show(draws);
                await over.promise;
            }),
        ];
        show(draws);
    });
    const all = [page.press("Ask"), page.fill("Radius", 12), page.fill("Radius", 14)];
    begun.resolve();
    await page.until(({ fields }) => fields.Accent === "red");
    assert.deepEqual([page.fields, page.ticked], [{ Accent: "red", Radius: 14 }, { rows: [1] }]);
    over.resolve();
    await Promise.all(all);
    assert.deepEqual([accent, radius, row], ["red", 14, rows[1]]);
    assert.deepEqual([page.fields, page.ticked], [{ Accent: "red", Radius: 14 }, { rows: [1] }]);
});

test("the person stops what they have pressed, also when a change waits behind it", async () => {
    let name = "old";
    const page = await pageOf(({ show }) => {
        show(() => [
            ui.input("Name", name, { change: (value) => void (name = value) }),
            ui.button("Wait", ({ signal }) => sleep(60_000, undefined, { signal })),
        ]);
    });
    const all = [page.press("Wait"), page.fill("Name", "new")];
    await sleep(1);
    page.stop();
    await Promise.all(all);
    assert.equal(name, "new");
});

test("a press means what was on the page that the person saw", async () => {
    let rows = ["a", "b"];
    const opened = [];
    let more;
    const page = await pageOf(async ({ show }) => {
        show(() =>
            ui.table(
                ["Name"],
                rows.map((name) => [name]),
                { open: ([name]) => opened.push(name) },
            ),
        );
        more = () => {
            rows = ["new", ...rows];
            show(() =>
                ui.table(
                    ["Name"],
                    rows.map((name) => [name]),
                    { open: ([name]) => opened.push(name) },
                ),
            );
        };
    });
    // The person opens the first row while a new one is on its way there.
    const press = page.open(0);
    more();
    await press;
    assert.deepEqual(opened, ["a"]);
    await page.open(0);
    assert.deepEqual(opened, ["a", "new"]);
});

test("nothing is sent when the page stays as it is", async () => {
    let shows = 0;
    const page = await pageOf(({ show }) => {
        show(() => {
            shows += 1;
            return ["The same", ui.button("Go", () => {})];
        });
    });
    const { blocks } = page;
    shows = 0;
    await page.press("Go");
    assert.equal(shows, 1);
    assert.equal(page.blocks, blocks);
});

test("the functions of a page wait for each other", async () => {
    const order = [];
    const slow = async (name) => {
        order.push(`${name} begins`);
        await sleep(5);
        order.push(`${name} ends`);
    };
    const page = await pageOf(() => [ui.button("A", () => slow("A")), ui.button("B", () => slow("B"))]);
    await Promise.all([page.press("A"), page.press("B")]);
    assert.deepEqual(order, ["A begins", "A ends", "B begins", "B ends"]);
});

test("a function that is stopped ends at its next word to Glint, and has no fault", async () => {
    let last;
    const glint = await glintWith(({ show, progress }) => {
        show(() => [
            `Until ${last}`,
            ui.button("Count", async () => {
                for (last = 0; last < 1_000_000; last += 1) await progress(last, 1_000_000);
            }),
        ]);
    });
    const page = await glint.run("Run", FILE);
    const press = page.press("Count");
    await sleep(1);
    page.stop();
    await press;
    assert.ok(last < 1_000_000);
    assert.deepEqual([page.texts, glint.log], [[`Until ${last}`], []]);

    // Once it has got to a certain point.
    page.stop(({ done }) => done === 3);
    await page.press("Count");
    assert.equal(last, 3);
});

test("a page goes on after a function that never ends", async () => {
    const hangs = () => new Promise(() => {});
    const page = await pageOf(({ show }) => {
        let state = "new";
        show(() => [
            state,
            ui.button("Hang", () => {
                state = "hung";
                return hangs();
            }),
            ui.button("Go", () => void (state = "done")),
        ]);
    });
    const press = page.press("Hang");
    await sleep(1);
    page.stop();
    await press;
    assert.deepEqual(page.texts, ["hung"]);
    await page.press("Go");
    assert.deepEqual(page.texts, ["done"]);
});

test("what a stopped function still did is to be seen", async () => {
    let state = "new";
    const page = await pageOf(({ show }) => {
        show(() => [
            state,
            ui.button("Wait", async ({ signal }) => {
                state = "waits";
                try {
                    await sleep(60_000, undefined, { signal });
                } finally {
                    await sleep(5);
                    state = "tidied up";
                }
            }),
        ]);
    });
    const press = page.press("Wait");
    await sleep(1);
    page.stop();
    await press;
    assert.deepEqual(page.texts, ["tidied up"]);
});

test("a server that never answers is given up with the function that asks it", async () => {
    const never = () => new Promise(() => {});
    const manifest = { commands: [{ label: "Run", call: "run" }], may: [{ reach: ["a.example"], why: "Asks it" }] };
    const page = await pageOf(({ show }) => show(ui.button("Ask", () => fetch("https://a.example"))), {
        manifest,
        network: never,
    });
    const press = page.press("Ask");
    await sleep(1);
    page.stop();
    await press;
    assert.ok(page.isOpen);
});

test("a test waits for what a page says while a function runs", async () => {
    const page = (
        await glintWith(async ({ show }) => {
            for (let count = 1; count < 4; count += 1) {
                await sleep(1);
                show(`${count} found`);
            }
        })
    ).begin("Run", FILE);
    await page.until(({ texts }) => texts[0] === "2 found");
    assert.deepEqual(page.texts, ["2 found"]);
    await assert.rejects(
        page.until(() => page.texts[0] === "9 found"),
        /no function of the page runs/,
    );
    assert.deepEqual(page.texts, ["3 found"]);
});

test("a page that changes all the time is drawn now and then", async () => {
    const shown = [];
    const glint = new Talk((pieces) => pieces.forEach((piece) => served.hear(piece)), {
        told: (method, params) => shown.push(params.shown?.blocks[0].text ?? `${method} ${params.done}`),
    });
    const run = async ({ show, progress }) => {
        let count = 0;
        show(() => `${count}`);
        for (; count < 500; count += 1) {
            show();
            progress(count, 500);
        }
        await sleep(100);
        count = 1_000;
        await progress(1, 1);
    };
    const served = new Served(
        (pieces) => pieces.forEach((piece) => glint.hear(piece)),
        async () => ({ default: { commands: { run } } }),
        assert.fail,
        { stays: 20 },
    );
    await glint.ask("start", {});
    await glint.ask("command", { name: "run", items: [] });
    assert.deepEqual(shown, ["0", "progress 0", "500", "progress 499", "progress 1", "1000"]);
});

test("a closed page stops all that runs for it", async () => {
    const ended = [];
    const until = (signal) => new Promise((done) => signal.addEventListener("abort", done, { once: true }));
    const page = await pageOf(({ show, signal }) => {
        until(signal).then(() => ended.push("command"));
        show(() => ui.button("Wait", ({ signal }) => until(signal).then(() => ended.push("button"))));
    });
    const press = page.press("Wait");
    await sleep(1);
    await page.close();
    await press;
    assert.deepEqual(ended.sort(), ["button", "command"]);
    await assert.rejects(page.press("Wait"), /The page is closed/);
});

test("a page that is closed while the plugin still loads shows nothing", async () => {
    const { promise: loaded, resolve } = Promise.withResolvers();
    const glint = new Talk((pieces) => pieces.forEach((piece) => served.hear(piece)), { told: assert.fail });
    const served = new Served(
        (pieces) => pieces.forEach((piece) => glint.hear(piece)),
        () => loaded,
        assert.fail,
    );
    const start = glint.ask("start", {});
    const id = glint.number();
    const command = glint.ask("command", { name: "run", items: [] }, { id });
    glint.tell("cancel", { id });
    await glint.ask("closed", { page: id });
    resolve({ default: { commands: { run: assert.fail } } });
    await start;
    await assert.rejects(command, { name: "AbortError" });
});

test("a command closes its own page, and nothing is shown after that", async () => {
    const page = await pageOf(async ({ show, close }) => {
        show("Only for a moment");
        close();
        await sleep(1);
        show("Too late");
    });
    assert.equal(page.isOpen, false);
    assert.deepEqual(page.texts, ["Only for a moment"]);
});

test("what a command opens and copies is told to Glint", async () => {
    const glint = await glintWith(async ({ items: [item], open, copy }) => {
        await open(item);
        await copy(item.name);
    });
    await glint.run("Run", FILE);
    assert.deepEqual([glint.opened, glint.copied], [[FILE], ["a.txt"]]);
});

test("what is kept is there the next time", async () => {
    const count = async () => {
        const times = ((await store.get("times")) ?? 0) + 1;
        await store.set("times", times);
        return `${times} times`;
    };
    const glint = await glintWith(count, { stored: { times: 4 } });
    await glint.run("Run", FILE);
    assert.deepEqual((await glint.run("Run", FILE)).texts, ["6 times"]);
    assert.deepEqual([...glint.stored], [["times", 6]]);
});

test("a plugin knows the language it speaks", async () => {
    await pageOf(() => {}, { language: "ar", region: "ar-SA", hourCycle: "h23" });
    assert.deepEqual([app.language, app.region, app.isRightToLeft, app.version], ["ar", "ar-SA", true, "0.0.0"]);
    assert.equal(app.locale, "ar-SA-u-hc-h23-nu-latn");
    await pageOf(() => {});
    assert.deepEqual([app.language, app.locale, app.isRightToLeft], ["en", "en-US-u-nu-latn", false]);
});

test("a preview shows a file, and a place a page of the plugin's own", async () => {
    const may = [{ read: "chosen", why: "Shows it" }];
    const written = [{ label: "Show", call: "show" }];
    const glint = await startGlint({
        plugin: plugin({
            previews: { show: async ({ item }) => ui.page(item.name, await item.text()) },
            places: {
                show({ show, close }) {
                    show(ui.button("Close", close));
                },
            },
        }),
        manifest: { previews: written, places: written, may },
        files: { [FILE]: "Hello" },
    });
    const preview = await glint.preview("Show", FILE);
    assert.deepEqual([preview.title, ...preview.texts], ["a.txt", "Hello"]);
    const place = await glint.place("Show");
    await place.press("Close");
    assert.equal(place.isOpen, false);
});

test("a column has a value for each item, and none where its function fails", async () => {
    const glint = await startGlint({
        plugin: plugin({
            columns: {
                lines: async (item) => (await item.text()).split("\n").length,
                changed: ({ modified }) => modified,
                first: async (item) => ({ chip: JSON.parse(await item.text())[0], tone: "good" }),
            },
        }),
        manifest: {
            columns: [
                { label: "Lines", call: "lines", types: ["txt"] },
                { label: "Changed", call: "changed" },
                { label: "First", call: "first" },
            ],
            may: [{ read: "shown", why: "Counts" }],
        },
        files: { [FILE]: "Hello\nthere", "D:\\Work\\b.json": '["x"]' },
    });
    const changed = { date: Date.UTC(2026, 0, 1) };
    assert.deepEqual(await glint.columns(FILE), { Lines: 2, Changed: changed, First: null });
    assert.deepEqual(await glint.columns("D:\\Work\\b.json"), { Changed: changed, First: { chip: "x", tone: "good" } });
    assert.deepEqual(
        glint.log.map(({ name }) => name),
        ["SyntaxError"],
    );
});

test("a column that takes too long for an item has nothing there", async () => {
    const [log, ended] = [[], []];
    const glint = new Talk((pieces) => pieces.forEach((piece) => served.hear(piece)), { told: assert.fail });
    const length = ({ name }, { signal }) => {
        if (name.length < 4) return name.length;
        signal.addEventListener("abort", () => ended.push(name));
        // One that hears of it, and one that waits for what never comes.
        return name === "heeds" ? sleep(60_000, 0, { signal }) : new Promise(() => {});
    };
    const served = new Served(
        (pieces) => pieces.forEach((piece) => glint.hear(piece)),
        async () => ({ default: { columns: { length } } }),
        ({ name, message }) => log.push(`${name}: ${message}`),
        { takes: 20 },
    );
    await glint.ask("start", {});
    const items = ["a", "heeds", "waits", "abc"].map((name) => ({ path: `D:\\${name}`, name }));
    const { answer } = await glint.ask("columns", { names: ["length"], items });
    assert.deepEqual(answer, [[1], [null], [null], [3]]);
    assert.deepEqual(ended, ["heeds", "waits"]);
    assert.deepEqual(log, [
        'TimeoutError: A column had nothing for "D:\\heeds" in time',
        'TimeoutError: A column had nothing for "D:\\waits" in time',
    ]);
});

test("marks are told by the names in the folder", async () => {
    const glint = await startGlint({
        plugin: plugin({
            marks: {
                async read(folder) {
                    const items = await folder.list();
                    const marks = items.map(({ name, size }) => [name, size === 0 && "empty"]);
                    const text = `${items.length} files, and nobody has looked at one of them`;
                    return { ...Object.fromEntries(marks), "b.txt": "half finished", ".": { text, tone: "info" } };
                },
            },
        }),
        manifest: { marks: [{ call: "read" }], may: [{ read: "shown", why: "Looks" }] },
        files: { [FILE]: "", "D:\\Work\\b.txt": "b" },
    });
    assert.deepEqual(await glint.marks("D:\\Work"), {
        "a.txt": { text: "empty" },
        // As short as Glint makes them.
        "b.txt": { text: "half fi…shed" },
        ".": { text: "2 files, and nobody has…at one of them", tone: "info" },
    });
});

test("a thumbnail is what the plugin draws, or shows of the file", async () => {
    const red = new Uint8Array([255, 0, 0, 255]);
    const glint = await startGlint({
        plugin: plugin({
            thumbnails: {
                async drawn(item, { size, signal }) {
                    const text = await item.text();
                    if (text === "" || signal.aborted) return;
                    if (text === "wrong") return { data: red, width: size, height: 1 };
                    const square = pictureOf({ data: red, width: 1, height: 1 });
                    return square.resize(size, size).put({ data: red, width: 1, height: 1 }, 0, 0);
                },
                page: (item) => item.picture({ page: 1 }),
                whole: (item) => item,
            },
        }),
        manifest: {
            thumbnails: [
                { call: "drawn", types: ["txt"] },
                { call: "page", types: ["pdf"] },
                { call: "whole", types: ["txt", "log"] },
            ],
            may: [{ read: "shown", why: "Draws them" }],
        },
        files: { [FILE]: "red", "D:\\e.txt": "", "D:\\w.txt": "wrong", "D:\\a.PDF": "", "D:\\a.log": "" },
    });
    // The first that is for a file has the word. Each of the two pictures in it has its bytes.
    const { data, steps, ...drawn } = await glint.thumbnail(FILE, { size: 500 });
    assert.deepEqual(drawn, { width: 1, height: 1 });
    assert.deepEqual([...data], [...red]);
    assert.deepEqual(steps, [{ resize: [500, 500] }, { put: [{ bytes: [0, 4], width: 1, height: 1 }, 0, 0, 100] }]);
    assert.equal(await glint.thumbnail("D:\\e.txt"), undefined);
    const { file, page } = await glint.thumbnail("D:\\a.PDF");
    assert.deepEqual([file, page], ["D:\\a.PDF", 1]);
    assert.equal((await glint.thumbnail("D:\\a.log")).file, "D:\\a.log");
    await assert.rejects(glint.thumbnail("D:\\w.txt"), /4 bytes for 256 × 1 pixels/);
    await assert.rejects(glint.thumbnail("D:\\a.jpg"), /no thumbnails for D:\\a.jpg/);
});

test("what a plugin finds for a text is a list of what can be opened", async () => {
    const glint = await startGlint({
        plugin: plugin({
            search: {
                named: async (text) =>
                    (await folders.all())
                        .filter(({ name }) => name.toLowerCase().includes(text))
                        .map((folder) => ({ title: folder.name, detail: folder.parent, open: folder })),
            },
        }),
        manifest: { search: [{ call: "named" }], may: [{ read: "picked", why: "Finds them" }] },
        files: { [FILE]: "" },
        picked: ["D:\\Work"],
    });
    assert.deepEqual(await glint.search("wor"), [{ title: "Work", detail: "D:\\", open: "D:\\Work" }]);
    assert.deepEqual(await glint.search("x"), []);
    const [found] = await glint.search("wor");
    await glint.choose(found);
    assert.deepEqual(glint.opened, ["D:\\Work"]);
});

test("what a plugin finds can show a page", async () => {
    const things = ["one", "two"];
    const glint = await startGlint({
        plugin: plugin({
            search: {
                things: (text) =>
                    things
                        .filter((thing) => thing.startsWith(text))
                        .map((title) => ({ title, run: ({ copy }) => copy(title).then(() => ui.page(title)) })),
            },
        }),
        manifest: { search: [{ call: "things", keyword: "t" }] },
    });
    assert.deepEqual(await glint.search("two"), [], "it has another keyword");
    const [found] = await glint.search("t two");
    assert.deepEqual(found, { title: "two", runs: true });
    assert.equal((await glint.choose(found)).title, "two");
    assert.deepEqual(glint.copied, ["two"]);
    // Of the searches before the last ones nothing is there any more.
    for (let count = 0; count < 16; count += 1) await glint.search("t o");
    await assert.rejects(glint.choose(found), /What was found there has no function/);
});
