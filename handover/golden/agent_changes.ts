// What an agent wants to have otherwise, taken apart: what is done of it, what is refused, and the theme that comes of it.

import { drawingsIn, taken, withDrawing } from "studio/making/agent/changes.ts";
import { type Dice, dice, hashOf } from "studio/making/chance.ts";
import { OPTIONS } from "studio/making/options.ts";
import { plain, type Theme, withColors, withStyle } from "studio/making/theme.ts";
import { plainly } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown): void =>
    console.log([tag, plainly(asked), plainly(made)].join("\t"));

const MOON = "<svg viewBox='0 0 48 48'><circle cx='24' cy='24' r='20' fill='@accent'/></svg>";
const WRONG = "<svg viewBox='0 0 48 48'><text>Hi</text></svg>";

/** The themes that something is changed in. The other side of the test knows them by their places. */
const BASES: readonly Theme[] = [
    plain(),
    withStyle(plain("Harbor"), { corners: "round", drawings: { moon: MOON, "lamp-dark": MOON }, emblem: "own:moon" }),
    {
        ...withColors(withColors(plain("Both"), false, { window: "#ffffff", folder: "#aa3355" }), true, {
            window: "#101820 to #203040 at 45",
            scene: "own",
        }),
        font: "Georgia",
        stripes: true,
        backdrop: "solid",
    },
];
for (const base of BASES) say("base", [], base);

const CHANGES: Record<string, unknown>[] = [
    {},
    { corners: "round" },
    { corners: "Rounded", glowStrength: 140, light: { window: "#abc" } },
    { corners: "spiky", colour: "#102030", window: "#102030", accent: "red" },
    { corners: null, font: null, stripes: null, emblem: null, seeThrough: null },
    { corners: "square", depth: "none", motion: "calm", font: "Georgia, serif", stripes: "true", backdrop: "Mica" },
    { head: "huge", sidebar: "hidden", light: { head: "#102030 to #405060", sidebar: "#fff" } },
    { head: "#102030", sidebar: "#ffffff" },
    { head: "nothing", tabs: 3, lines: [], glass: {} },
    { name: "Mine", about: "x", tags: [], author: "Me", mode: "dark", glint: "theme", version: 1 },
    { name: null, light: null, dark: null },
    { light: "#ffffff", dark: ["#000000"] },
    { light: {}, dark: {} },
    { dark: { window: "rgb(16, 32, 48)", acent: "#ffaa00", sheet: "midnight", text: "#fff to #000 at 10" } },
    { dark: { window: null, folder: null, nothing: null, corners: "round", font: "Georgia", scene: "own" } },
    { light: { scene: "dunes", pattern: "dots", weather: "snow", glowStrength: 10, head: "huge" } },
    { light: { scene: null, pattern: "nothing", weather: 3 }, dark: { scene: "" } },
    { style: { corners: "round", light: { window: "#123456" } }, lines: "bold", light: { window: "#654321" } },
    { style: { corners: "round" }, corners: "square" },
    { style: "round", corners: "round" },
    { style: ["round"] },
    { style: null, corners: "soft" },
    { style: { style: { corners: "round" } } },
    { style: { drawings: { moon: MOON } }, drawings: { sun: MOON } },
    { style: { drawings: null }, drawings: { sun: MOON } },
    { drawings: { sun: MOON }, emblem: "own:sun", folderSign: "sun" },
    { emblem: "own:sun", drawings: { sun: MOON } },
    { drawings: { sun: WRONG, "Bad Name": MOON, "9": MOON, "folder-music": MOON, unread: MOON, big: `${MOON} ` } },
    { drawings: { moon: null, sun: null }, emblem: "own:moon" },
    { drawings: null, emblem: "moon" },
    { drawings: "moon" },
    { drawings: [MOON] },
    { drawings: {} },
    { drawings: { "ship-light": MOON, "ship-dark": MOON }, emblem: "own:ship", folderSign: "own:ship-dark" },
    { drawings: { sun: 3, moon: true, lamp: {} } },
    { drawings: { sun: `Here:\n${MOON}\nThere` } },
    { stickers: null },
    { stickers: [] },
    { stickers: {} },
    { stickers: "own:moon" },
    { stickers: [{ draw: "own:moon" }, { draw: "own:lamp", at: "top" }, { draw: "star", size: 40.4 }] },
    { stickers: [{ draw: "own:moon" }, { at: "top" }, 3, { draw: "own:mon", moves: "float" }] },
    { stickers: Array.from({ length: 26 }, (_, x) => ({ draw: "star", x })) },
    { stickers: [{ draw: "own:sun" }], drawings: { sun: MOON } },
    { barHides: ["new", "disk"], barHide: ["new"], barhides: "new" },
    { barHides: "new, dsk" },
    { "place-home": MOON, "folder-music": 3, folder: "#102030", scene: "own", "scene-dark": "x", stiker: 1 },
    { folderSign: "words:Hello", emblem: "🦊", codeFont: "", headFont: 12, textWeight: "heavy" },
    { "": 1, " ": 2, "light.window": "#102030", Light: { window: "#102030" } },
    { constructor: 1, toString: 2 },
];
/** What Glint has read of the drawings: all but one, each with something that shows that it was read. */
const readOf = (changes: Record<string, unknown>) =>
    Object.fromEntries(
        Object.entries(drawingsIn(changes))
            .filter(([name]) => name !== "unread")
            .map(([name, svg]) => [name, `${svg}<!-- read -->`]),
    );
const seen = (base: Theme, changes: Record<string, unknown>) => {
    const { done, refused, notes, into } = taken(changes, base, readOf(changes));
    const other = into(BASES[2]);
    return [Object.keys(drawingsIn(changes)), done, refused, notes, into(base), hashOf(JSON.stringify(other))];
};
for (const [nth, base] of BASES.entries()) {
    // The names of all objects are none of a theme, but the script finds something under them.
    for (const changes of CHANGES.slice(0, -1)) say("changes", [nth, changes], seen(base, changes));
}

/** Changes that chance makes: some that are right, some that are nearly so. */
function thrown(chance: Dice): Record<string, unknown> {
    const one = <T>(all: readonly T[]): T => all[Math.floor(chance.next() * all.length)];
    const colors = ["#102030", "#abc", "red", "#102030 to #405060 at 30", null, "rgb(9, 8, 7)", 7];
    const names = ["window", "accent", "text", "windw", "folder", "sidebar", "scene", "corners"];
    const all: Record<string, unknown> = {};
    for (let left = 1 + Math.floor(chance.next() * 6); left > 0; left -= 1) {
        const key = one(Object.keys(OPTIONS));
        const { of, usual } = OPTIONS[key];
        all[key] = one([usual, of ? one(of) : chance.next() < 0.5, Math.round(chance.next() * 120), null, "own:moon"]);
        if (chance.next() < 0.3) all[one(["light", "dark"])] = { [one(names)]: one(colors), [one(names)]: one(colors) };
    }
    return all;
}
const chance = dice("changes");
for (let nth = 0; nth < 300; nth += 1) {
    const [at, changes] = [nth % BASES.length, thrown(chance)];
    say("thrown", [at, changes], seen(BASES[at], changes));
}

for (const [nth, base] of BASES.entries()) {
    for (const [name, svg] of [["moon", undefined], ["moon", WRONG], ["new", MOON], ["new", undefined]] as const) {
        say("with", [nth, name, svg ?? null], withDrawing(base, name, svg));
    }
}
