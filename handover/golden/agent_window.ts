// The picture of a window by which an agent judges its work: the colors of its parts, each view of it, the same without
// its words, a few on one sheet, and each drawing by itself.

import { namedBy, NAMES, isName } from "studio/making/agent/names.ts";
import { drawingIn, movedOn, sheetOf, shownIn, unsaidIn, type View } from "studio/making/agent/window/index.ts";
import { hashOf } from "studio/making/chance.ts";
import { seenOf } from "studio/test/seen.ts";
import { asRead, plainly, THEMES as ALL } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown): void =>
    console.log([tag, plainly(asked), plainly(made)].join("\t"));

const printOf = (text: string) => [text.length, hashOf(text)];

const THEMES = ALL.map(asRead);

say("names", [], [NAMES.length, hashOf(NAMES.join())]);
for (
    const name of [
        "scene",
        "scene-dark",
        "scene-light",
        "scene-",
        "scene-night",
        "head",
        "head-dark",
        "pattern-light",
        "folder",
        "folder-music",
        "folder-music-dark",
        "folder-cats",
        "folder-dark",
        "file",
        "file-code",
        "file-code-light",
        "file-image-dark-light",
        "place-pc",
        "place-constructor",
        "place",
        "light",
        "-light",
        "dark-",
        "frame-card",
        "a",
        "",
        "A",
        "9a",
        "a9-",
        "a_b",
        "a".repeat(40),
        "a".repeat(41),
    ]
) {
    const { use, base, side, kind } = namedBy(name);
    say("named", name, [use, base, side ?? null, kind ?? null, isName(name)]);
}

const VIEWS: readonly View[] = ["window", "tiles", "head", "narrow", "icons"];

THEMES.forEach((theme, at) => {
    for (const isDark of [false, true]) {
        const seen = seenOf(theme, isDark);
        say("moved", [at, isDark], movedOn(theme, isDark, seen));
        for (const view of VIEWS) {
            const { svg, wide, high, hinted } = shownIn(theme, isDark, seen, view);
            say("view", [at, isDark, view], [...printOf(svg), wide, high, hinted]);
        }
        for (const isNarrow of [false, true]) {
            const { svg, wide, high, words, head } = unsaidIn(theme, isDark, seen, isNarrow);
            const said = words.map(({ text, part, room, color, size, weight, isQuiet }) =>
                [text, part, room.x, room.y, room.wide, room.high, color, size, weight, isQuiet].join("|")
            );
            const all = [...printOf(svg), wide, high, words.length, hashOf(said.join("\n"))];
            say("unsaid", [at, isDark, isNarrow], [...all, head.x, head.y, head.wide, head.high]);
        }
    }
    const sides = { light: seenOf(theme, false), dark: seenOf(theme, true) };
    for (const name of Object.keys(theme.style?.drawings ?? {})) {
        const { svg, wide, high, hinted } = drawingIn(theme, sides, name, namedBy(name));
        say("drawing", [at, name], [...printOf(svg), wide, high, hinted]);
    }
});

for (const all of [[0], [1, 2], [3, 4, 5], [40, 41, 42, 43], [80, 81, 82, 83, 84, 85]]) {
    const looks = all.map((at) => {
        const isDark = at % 2 === 1;
        return { theme: THEMES[at], isDark, seen: seenOf(THEMES[at], isDark) };
    });
    const { svg, wide, high, hinted } = sheetOf(looks);
    say("sheet", all, [...printOf(svg), wide, high, hinted]);
}

// All of two of them, so that one sees where another goes wrong.
say("whole", [0, false], shownIn(THEMES[0], false, seenOf(THEMES[0], false), "window").svg);
say("whole", [30, true], shownIn(THEMES[30], true, seenOf(THEMES[30], true), "head").svg);
