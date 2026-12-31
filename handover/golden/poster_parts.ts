// Each part of a poster alone, for one side of each theme, line by line: a tag, the place of the theme and the side, and
// for each part how long it is with all that it is called by its name for, and its number.

import { hashOf } from "studio/making/chance.ts";
import { plain, SIGNS, withStyle } from "studio/making/theme.ts";
import { barFillOf, filesOf, toolbarOf } from "studio/making/poster/files.ts";
import { folder, fullFolder, toned } from "studio/making/poster/folders.ts";
import { groundOf, sceneOf } from "studio/making/poster/ground.ts";
import { cased, headOf, weightOf } from "studio/making/poster/head.ts";
import { emblem, page, place } from "studio/making/poster/icons.ts";
import { type Look, lookOf } from "studio/making/poster/look.ts";
import {
    bar,
    marked,
    markInk,
    named,
    tabBeside,
    tabIn,
    windowRound,
} from "studio/making/poster/parts.ts";
import { sidebarOf } from "studio/making/poster/sidebar.ts";
import { type Sign, sign, STROKES } from "studio/making/poster/signs.ts";
import { clearIn, outOfHead, stickersOn } from "studio/making/poster/stickers.ts";
import { stripOf } from "studio/making/poster/strip.ts";
import { shapesOf, type Stage } from "studio/making/poster/tunes.ts";
import { windowOf } from "studio/making/poster/window.ts";
import { seenOf } from "studio/test/seen.ts";
import { NAMES, plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));

for (const name of Object.keys(STROKES) as Sign[]) {
    say("sign", name, [STROKES[name], sign(name, 10.005, 20, 15, "#123456"), sign(name, 0, 0, 24, "#123456", 0.5, 3)]);
}
say("bar", null, [bar(1, 2, 3, "#123456"), bar(-1, 20.5, 60, "#123456", 0.42)]);

const SIDE = { x: 0, y: 46, wide: 206, high: 380.5 };
const FAR = { x: 494, y: 142, wide: 206, high: 210 };
const SHEET = { x: 206, y: 79, wide: 480.25, high: 400 };
const LOW = { x: 8, y: 175, wide: 420, high: 170 };
const WIDE: Stage = {
    wide: 1600, high: 900, top: 340.5, foot: 812, words: { right: 700.25, foot: 560 }, said: { x: 64, y: 330, wide: 300, high: 100 },
};
const TALL: Stage = {
    wide: 1080, high: 1350, top: 600, foot: 1210, words: { right: 1080, foot: 664 }, said: { x: 60, y: 500, wide: 0, high: 0 },
};

const KINDS = [["image", "blue", "image"], ["code", "teal", "code"], ["pdf", "red", "text"], ["", "nobody", "least"]] as const;
const PARTS: Readonly<Record<string, (look: Look) => string>> = {
    folder: (look) => folder(look, 1, 2, 20),
    folderLarge: (look) => folder(look, 1.005, 2, 150) + folder(look, 1, 2, 48),
    fullFolder: (look) => fullFolder(look, 14, 500, 330),
    page: (look) => KINDS.map(([kind, key, mark]) => page(look, 3, 4, 20, kind, key === "nobody" ? "accent" : key, mark)).join(""),
    place: (look) =>
        place(look, 1, 2, 17, ["home", "orange", "home"], look.seen.sidebar) +
        place(look, 1, 2, 17, ["settings", "accent", "gear"], look.seen.sheet) +
        place(look, 1, 2, 24, ["", "red", "up"], look.seen.window),
    emblem: (look) => emblem(look, 15, 12, 22) + emblem(look, 0, 0, 96),
    named: (look) => named(look, 5, 6, "#123456"),
    tabs: (look) => tabIn(look, 8, 30, 172, "#123456") + tabBeside(look, 8, 30, look.seen.sidebar),
    marked: (look) => ["sheet", "sidebar", "window"].map((key) => marked(look, SHEET, look.seen[key], 6) + markInk(look, look.seen[key])).join(""),
    window: (look) => stickersOn(look, "window", { x: 0, y: 0, wide: 700, high: 400 }, look.seen.window),
    stuck: (look) => stickersOn(look, "files", SHEET, look.seen.sheet) + stickersOn(look, "top", SHEET, look.seen.sheet, 0.5),
    beside: (look) => stickersOn(look, "sidebar", SIDE, look.seen.sidebar) + JSON.stringify([clearIn(look, SIDE), clearIn(look, FAR)]),
    out: (look) => stickersOn(look, "head", LOW, look.seen.head, 0.82) + outOfHead(look, LOW, look.seen.head, 0.82),
    head: (look) => {
        const [one, other] = [headOf(look, SHEET, [10, 0, 0, 0]), headOf(look, LOW, [0, 0, 0, 0])];
        return `${one.drawn}${one.foot}${other.drawn}${other.foot}`;
    },
    files: (look) => filesOf(look, SHEET, [10, 9, 8, 7]),
    few: (look) => filesOf(look, LOW, [0, 0, 0, 0]),
    toolbar: (look) => barFillOf(look) + toolbarOf(look, { ...SHEET, high: 54 }, [0, 0, 5, 6]),
    sidebar: (look) => sidebarOf(look, SIDE, 418.5),
    sidebarFar: (look) => sidebarOf(look, FAR, 300),
    glass: (look) => windowOf(look, { wide: 1026.3, high: 410, free: 350, isClear: true }),
    small: (look) => windowOf(look, { wide: 640, high: 300, free: 292, isClear: false }),
    shapes: (look) => shapesOf(look, WIDE) + shapesOf(look, TALL),
    ground: (look) => `${sceneOf(look)?.length}${groundOf(look, WIDE)}`,
    groundTall: (look) => groundOf(look, TALL),
    strip: (look) => stripOf(look, { x: 0, y: 812, wide: 1600, high: 88 }, "Made in Glint"),
    stripTall: (look) => stripOf(look, { x: 0, y: 1210, wide: 1080, high: 140 }, ""),
};
say("names", null, Object.keys(PARTS));
for (const headCase of ["plain", "upper", "lower"]) {
    const theme = withStyle(plain("Tide"), { headCase });
    say("cased", headCase, NAMES.map((name) => cased(lookOf(theme, seenOf(theme, false)), name)));
}
say("called", null, NAMES);
THEMES.forEach((theme, at) => {
    const isDark = at % 2 === 1;
    const first = lookOf(theme, seenOf(theme, isDark));
    say("tones", [at, isDark], [weightOf(first), cased(first, "Zo\u00eb Stra\u00dfe \u01c5"), windowRound(first), ...SIGNS.map((key) => toned(first, key))]);
    say("parts", [at, isDark], Object.values(PARTS).flatMap((part) => {
        const look = { ...first, defs: new Map() };
        const text = part(look) + [...look.defs.values()].join("");
        return [text.length, hashOf(text)];
    }));
});
