// What look.ts makes, line by line: a tag, what was asked for as JSON, and what came of it as JSON. Where something is
// drawn, its shape comes first and then all that it is called by its name for.

import { hashOf } from "studio/making/chance.ts";
import {
    box,
    card,
    clipped,
    cornered,
    disc,
    edgeOf,
    filled,
    FLOATS,
    hasRows,
    inkOf,
    isBarInRows,
    isOnCards,
    lined,
    type Look,
    lookOf,
    lookOfTabs,
    moved,
    n,
    nameFill,
    painted,
    path,
    RESTS,
    roundOf,
    selectionOf,
    shaded,
    shadow,
    STANDS,
    stroked,
} from "studio/making/poster/look.ts";
import { plain } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";
import { plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));

const NUMBERS = [
    0, -0, 0.004, 0.005, 1.005, -1.005, -0.001, -0.005, 12.345, 99.995, 0.1 + 0.2, 1 / 3, 1234567.891, 1e21, 2.5e-7, 7,
];
for (const value of NUMBERS) {
    say("n", value, n(value));
    say("line", value, [stroked("#102030", value), lined("#102030", 2, value), filled("#102030", value)]);
}
for (const much of [1, 0.9995, 0.9994, 0.5, 0.12345, 0, -1, 2]) {
    say("clear", much, [filled("#ff8800", much), stroked("#ff8800", 1.234, much), lined("#ff8800", 1, much)]);
}
say("usual", null, [filled("#a"), stroked("#a"), lined("#a"), path("M0 0h4", "")]);
for (const round of [0, -1, 0.004, 4, 7.5, 100]) {
    for (const [wide, high] of [[20, 10], [10, 33.333], [0, 5], [-4, 9]]) {
        say("box", [1.234, -5, wide, high, round], box(1.234, -5, wide, high, round, 'fill="x"'));
    }
    say("disc", [3, 4.567, round], disc(3, 4.567, round, 'fill="x"'));
}
for (const corners of [[0, 0, 0, 0], [4, 0, 0, 0], [0, 5, 0, 0], [0, 0, 6, 0], [0, 0, 0, 7], [1.5, 2.25, 3.125, 4.0625], [-1, 2, -3, 4]]) {
    say("cornered", corners, cornered({ x: -2.5, y: 3, wide: 100.126, high: 50 }, corners as unknown as [number, number, number, number]));
}
for (const scale of [1, 1.5, 0.99999, 1.23456789, 0]) {
    for (const turn of [0, 9, -12.345, 360]) say("moved", [scale, turn], moved(4, 5.678, scale, "<g/>", turn));
}
say("moved", [2, 0], moved(4, 5.678, 2, "<g/>"));

const bare = (): Look => lookOf(plain("Tide"), seenOf(plain("Tide"), false));
/** What something draws, and all that it is called by its name for. */
const drawn = (look: Look, draw: (look: Look) => string) => [draw(look), [...look.defs]];
const FILLS = [
    "#112233",
    "#112233 to #445566",
    "#112233 to #445566 at 90",
    "#112233 to #445566 at 0",
    "#112233 to #445566 at 45",
    "#112233 to #445566 at -30.5",
    "#112233 to #445566 at 361",
    "#112233 to #445566 at 200",
    "#112233 to #112233 at 90",
    "#112233 to nothing",
    "#112233 to #445566 at x",
    "",
];
for (const fill of FILLS) for (const much of [1, 0.72, 0]) say("painted", [fill, much], drawn(bare(), (look) => painted(look, fill, much)));
for (const at of [180, 90, 33.333]) {
    say("shaded", at, drawn(bare(), (look) => shaded(look, [[0, "#112233", 0.3], [0.705, "#445566", 0.2], [1, "#778899", 0]], at)));
}
say("shaded", null, drawn(bare(), (look) => shaded(look, [])));
say("clipped", null, drawn(bare(), (look) => clipped(look, "a", "M0 0", "<g/>") + clipped(look, "b", "M1 1", "") + clipped(look, "a", "M2 2", "<g/>")));

const KEYS = ["window", "sheet", "title", "sidebar", "head", "toolbar", "panel", "card", "accent", "selection", "folder"];
const SMALL = { x: 3, y: 4.5, wide: 30, high: 12 };
const LARGE = { x: -60, y: 10, wide: 700, high: 420.25 };
THEMES.forEach((theme, at) => {
    for (const isDark of [false, true]) {
        const seen = seenOf(theme, isDark);
        const look = lookOf(theme, seen);
        const style = JSON.stringify(look.style);
        const asked = [at, isDark];
        say("look", asked, [look.isDark, style.length, hashOf(style)]);
        if (at < 4) say("style", asked, look.style);
        say("is", asked, [isOnCards(look), hasRows(look), isBarInRows(look), lookOfTabs(look).style.marks]);
        say("colors", asked, [nameFill(look), selectionOf(look), selectionOf(lookOfTabs(look)), ...KEYS.map((key) => inkOf(look, seen[key]))]);
        const parts = ["Sheet", "Rows", "Tabs", "Controls", "Bar"];
        say("round", asked, parts.flatMap((part) => [roundOf(look, part, 10), roundOf(look, part, 9, 12)]));
        const shown = [RESTS, FLOATS, STANDS].flatMap((over) => [SMALL, LARGE].flatMap((room, nth) => {
            const one = { ...look, defs: new Map() };
            const text = card(one, room, nth * 7 + 3, 'fill="x"', over) + shadow(one, room, 0, over) + [...one.defs.values()].join("");
            return [text.length, hashOf(text)];
        }));
        say("card", asked, [edgeOf(look), edgeOf(look, 2.5), card(look, SMALL, 4, "") === card(look, SMALL, 4, "", RESTS), ...shown]);
    }
});
