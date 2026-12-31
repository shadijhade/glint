// Whole posters of each theme, line by line: a tag, the place of the theme and the side, and for each picture how long it
// is and its number.

import { hashOf } from "studio/making/chance.ts";
import { drawnWindow, poster } from "studio/making/poster.ts";
import { seenOf } from "studio/test/seen.ts";
import { plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));

const WORDS = [
    { by: "by Ada", made: "Made in Glint" },
    { by: "", made: "" },
    { by: "  by somebody with a name that has to go on on a second line, and even on a third.  ", made: "<Glint>" },
    { by: "\u0628\u0648\u0627\u0633\u0637\u0629 \u0622\u062f\u0645", made: "\u5728 Glint \u4e2d\u5236\u4f5c" },
];
WORDS.forEach((words, at) => say("words", at, [words.by, words.made]));
const print = (text: string) => [text.length, hashOf(text)];
THEMES.forEach((theme, at) => {
    for (const isDark of [false, true]) {
        const seen = seenOf(theme, isDark);
        const words = WORDS[(at + Number(isDark)) % WORDS.length];
        say("poster", [at, isDark], [...print(poster(theme, seen, "wide", words)), ...print(poster(theme, seen, "tall", words)), ...print(drawnWindow(theme, seen))]);
    }
});
// These whole, so that one sees where another is different.
const SHOWN = [[3, true, "wide"], [10, false, "tall"], [44, true, "window"]] as const;
for (const [at, isDark, shape] of SHOWN) {
    const [theme, seen] = [THEMES[at], seenOf(THEMES[at], isDark)];
    say("shown", [at, isDark, shape], shape === "window" ? drawnWindow(theme, seen) : poster(theme, seen, shape, WORDS[0]));
}
