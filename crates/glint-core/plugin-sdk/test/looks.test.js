// What a plugin has to do with the look of Glint, as it runs there: with Glint and the person stood in for.

import assert from "node:assert/strict";
import { test } from "node:test";
import { looks, plugin, ui } from "../glint.js";
import { Shown } from "../page.js";
import { startGlint } from "../test.js";

const MAY = [{ looks: true, why: "To change it" }];
const dusk = { glint: "theme", version: 1, name: "Dusk", mode: "dark", style: { dark: { accent: "#ff8800" } } };
const dawn = { ...dusk, name: "Dawn", mode: "light" };

/** The page that `show` makes in a plugin that `may` have to do with the look. */
async function shown(show, { may = MAY, ...more } = {}) {
    const manifest = { places: [{ label: "Studio", call: "studio" }], may };
    const glint = await startGlint({ plugin: plugin({ places: { studio: show } }), manifest, ...more });
    return { glint, page: await glint.place("Studio") };
}

test("a look is put on, saved, written and offered", async () => {
    const { glint, page } = await shown(async () => {
        const { theme, isDark } = await looks.now();
        const wears = () => looks.wear(dusk, { isDark: true });
        const saves = async () => {
            const names = [await looks.save(dusk), await looks.save(dusk), await looks.save(dusk, { over: true })];
            return names.join();
        };
        let names = "";
        return () => [
            `${theme.name || "none"} ${isDark}`,
            names,
            ui.button("Wear", wears),
            ui.button("Save", async () => void (names = await saves())),
            ui.button("Forget", () => looks.forget("Dusk 2")),
            ui.button("Export", () => looks.export(dusk)),
            ui.button("Share", () => looks.share(dawn)),
        ];
    });
    assert.deepEqual(page.texts, ["none false"]);
    await page.press("Wear");
    assert.deepEqual([glint.look.theme, glint.look.isDark], [dusk, true]);
    await page.press("Save");
    assert.equal(page.texts[1], "Dusk,Dusk 2,Dusk");
    assert.deepEqual(glint.look.saved.map(({ name }) => name).sort(), ["Dusk", "Dusk 2"]);
    await page.press("Forget");
    await page.press("Export");
    await page.press("Share");
    assert.deepEqual([glint.look.saved, glint.look.exported, glint.look.offered], [[dusk], [dusk], [dawn]]);
});

test("a look is seen on the side that it is for, or on that of Windows", async () => {
    let isDark;
    const { page } = await shown(() => {
        const wears = (label, theme, options) =>
            ui.button(label, async () => {
                await looks.wear(theme, options);
                ({ isDark } = await looks.now());
            });
        return () => [
            wears("Dusk", dusk),
            wears("Dusk in the light", dusk, { isDark: false }),
            wears("Dawn", dawn),
            wears("Dusk as Windows", { ...dusk, mode: "system" }),
        ];
    });
    const sides = [];
    for (const label of ["Dusk", "Dusk in the light", "Dusk", "Dusk as Windows", "Dusk", "Dawn"]) {
        await page.press(label);
        sides.push(isDark);
    }
    assert.deepEqual(sides, [true, false, true, false, true, false]);
});

test("a look is read, and Glint has colors and ideas", async () => {
    let read;
    const why = ({ message }) => message;
    await shown(
        async () => {
            const text = await looks.write(dusk);
            read = {
                again: await looks.read(text),
                fails: await looks.read("{}").catch(why),
                unnamed: await looks.read(await looks.write({ ...dusk, name: "" }), "Dusk").catch(why),
                colors: await looks.colors(dusk, true),
                ideas: await looks.ideas({ count: 3, seed: 4, words: "sea", isDark: true }),
                wallpaper: await looks.wallpaper(),
                shared: await looks.shared(),
                saved: await looks.saved(),
                options: await looks.options(),
            };
        },
        { look: { wallpaper: ["#1d4ed8"], shared: [dawn], saved: [dusk] } },
    );
    assert.deepEqual([read.again, read.fails, read.unnamed], [dusk, "That is no theme", "The theme has no name"]);
    assert.deepEqual([read.colors.accent, read.colors.glow], ["#ff8800", "#ff8800"]);
    assert.deepEqual(
        read.ideas.map(({ name, mode }) => `${name} ${mode}`),
        ["Idea 4 dark", "Idea 5 dark", "Idea 6 dark"],
    );
    assert.deepEqual([read.wallpaper, read.shared, read.saved, read.options], [["#1d4ed8"], [dawn], [dusk], []]);
});

test("what a look is made with by hand says what the person did with it", async () => {
    let [moved, light] = ["", 0];
    const { page } = await shown(() => () => [
        looks.wheel([{ across: 0.75, down: 0.5, light: 0.7, label: "Accent", sets: ["accent"] }], {
            turns: [0],
            move: (...where) => void (moved = where.slice(0, 3).join(" ")),
            relight: (now) => void (light = now),
        }),
        looks.fill("window"),
        looks.readings(),
        `${moved} ${light}`,
    ]);
    await page.turn(0, 0.25, 0.5);
    await page.relight(0.4);
    assert.deepEqual(page.texts, ["0 0.25 0.5 0.4"]);
    const made = () => new Shown([looks.wheel(Array.from({ length: 9 }, () => ({ across: 0, down: 0 })))]).json;
    assert.throws(made, /9 handles on a wheel: there can be 8/);
});

test("the scenery of a look is made with blocks that Glint draws", () => {
    const { json } = new Shown([
        looks.blocks(),
        looks.specks(),
        looks.day(),
        looks.places(),
        looks.handles(),
        looks.handles("light"),
        looks.pad("scene"),
    ]);
    const kinds = ["blocks", "specks", "day", "places", "handles"].map((kind) => ({ kind }));
    assert.deepEqual(
        JSON.parse(json).blocks.map(({ surface }) => surface),
        [...kinds, { kind: "handles", of: "light" }, { kind: "pad", of: "scene" }],
    );
});

test("a page has tabs, a wheel with handles, a pad to draw on, and hears of another look", async () => {
    let [tab, wheel, line, changes] = ["colors", "", "", 0];
    const { glint, page } = await shown(() => () => [
        ui.tabs(
            tab,
            [
                { value: "colors", label: "Colors" },
                { value: "draw", label: "Draw" },
            ],
            (value) => void (tab = value),
        ),
        tab === "colors"
            ? ui.picture(looks.picture(dusk), "Dusk", {
                  handles: [{ across: 0, down: 0, label: "Accent" }],
                  move: (...where) => void (wheel = where.slice(0, 3).join(" ")),
              })
            : ui.picture({ data: new Uint8Array(4), width: 1, height: 1 }, "Pad", {
                  draw: (places, { begins, ends }) => void (line = `${places.join(" ")} ${begins} ${ends}`),
              }),
        wheel,
        line,
        looks.changed(() => void (changes += 1)),
        ui.note(`${changes}`),
    ]);
    assert.deepEqual([page.tabs, page.openTab], [["Colors", "Draw"], "Colors"]);
    await page.move(0, 0.25, 0.5);
    assert.deepEqual(page.texts, ["0 0.25 0.5", "0"]);
    await page.tab("Draw");
    await page.draw([
        [0, 0],
        [0.5, 1],
    ]);
    assert.equal(page.openTab, "Draw");
    assert.deepEqual(page.texts, ["0 0.25 0.5", "0,0 0.5,1 true true", "0"]);
    await glint.wear(dawn);
    assert.equal(page.texts.at(-1), "1");
});

test("the person points at a part of the window, or doesn't want to", async () => {
    let pointed;
    const { page } = await shown(() => ui.button("Point", async () => void (pointed = await looks.point())), {
        look: { points: [{ label: "Toolbar", options: ["toolbar"] }, null] },
    });
    await page.press("Point");
    assert.deepEqual(pointed, { label: "Toolbar", options: ["toolbar"] });
    await page.press("Point");
    assert.equal(pointed, null);
});

test("a plugin that doesn't ask for the look can't change it", async () => {
    await assert.rejects(
        shown(() => looks.wear(dusk), { may: [] }),
        /nothing in "may" lets the plugin have to do with the `looks` of Glint/,
    );
});
