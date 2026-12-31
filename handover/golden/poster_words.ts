// What words.ts makes, line by line: a tag, what was asked for as JSON, and what came of it as JSON. The texts come
// first, each on a line of its own, and what is asked for has the place of a text in them.

import { dice, hashOf } from "studio/making/chance.ts";
import {
    airBefore,
    fitted,
    isFromRight,
    say as written,
    wideOf,
    wrapped,
} from "studio/making/poster/words.ts";
import { NAMES, plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));

const FONTS = [
    "Book Antiqua", "Comic Sans MS", "Franklin Gothic", "Ink Free", "Lucida Sans", "Palatino Linotype", "Segoe Print", "Segoe Script",
    "Segoe UI Variable", "Segoe UI", "Times New Roman", "Trebuchet MS", "Arial", "Bahnschrift", "Calibri", "Cambria", "Candara", "Cascadia",
    "Consolas", "Constantia", "Corbel", "Gabriola", "Georgia", "Impact", "Sitka", "Tahoma", "Verdana",
    // Those that go on after one of these, and others.
    "Segoe UI Black", "Segoe UI Variable Display", "Segoe UIx", "Arial Black", "Arialist", "Sitka Banner", "Franklin Gothic Medium",
    "Cascadia Mono", "JetBrainsMonoNL Nerd Font", "FIRA CODE", "courier new", "Ubuntu Console", "Roboto", "Roboto Black", "Brush Script MT",
    "MV Boli", "Lucida Handwriting", " Arial", "", "Two  Blanks", "Tab\tBetween it", "Ends ", "O'Br\"ien\\ <b> & Co", "\u6e38\u30b4\u30b7\u30c3\u30af Bold",
];
const LETTERS =
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 .,:;'!|()-_/\\\"&<>#@\u00c4\u00e4\u00df\u0130\u0131\u01c5\u0416\u0436\u0394\u03b4" +
    "\u05d0\u0627\u0647\u0905\u0e01\u3042\u30a2\u4e00\uac00\uf900\ufb1d\ufdfd\ufe70\uff21\u00a0\u2003\u2014\u2026\u20ac\u2122\u00a9\u2764\u2600\u0301\u200d\u200b\u00ad\ufe0f" +
    "\u{1f335}\u{1f468}\u{1f1e9}\u{1f3fd}\u{1d400}\u{20000}\t\n\u0007\u0085\u2028";
const ABOUTS = [...new Set(THEMES.map(({ about }) => about ?? "").filter(Boolean))];
const TEXTS = [
    ...NAMES, LETTERS, "Tide", "I", "  ", "gym", "GYM", "Gym", "acem", "m\u00fc", "\u00dc", "\u01b7\u030c", "\u5b57 ", "a\u5b57b", "\u0627b",
    " a", "a ", "a  b", "wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww w", "Zo\u00eb & <Co> \"x\"", "\u05d0\u4e00", "a\tb\nc\u0085\u007f",
    "\u6f22 \u0627", ...ABOUTS,
];
TEXTS.forEach((text, at) => say("text", at, text));
say("letters", null, LETTERS);

say("fonts", null, FONTS);
for (const font of FONTS) {
    const all = [300, 400, 500, 599.5, 600, 700, 799, 800, 900].map((weight) => TEXTS.map((text) => wideOf(text, font, weight)).join(" "));
    say("wide", font, all.map((one) => [one.length, hashOf(one)]));
    say("air", font, [...LETTERS].map((letter) => airBefore(letter, font)));
}
for (const font of ["Segoe UI", "Consolas", "Georgia"]) say("each", font, [...LETTERS].map((letter) => wideOf(letter, font, 600)));
say("usual", null, TEXTS.map((text) => [wideOf(text), airBefore(text), isFromRight(text)]));
say("right", null, [...LETTERS].filter(isFromRight));

const FRAMES = [
    { wide: 1427.84, high: 246, most: 320, lines: 2 },
    { wide: 931.2, high: 430, most: 330, lines: 3 },
    { wide: 200, high: 90, most: 40, lines: 4 },
    { wide: 300, high: 2000, most: 500, lines: 1 },
];
const NAMED = TEXTS.length - ABOUTS.length;
for (let text = 0; text < NAMED; text += 1) {
    for (const [font, weight] of [[undefined, undefined], ["Georgia", 900], ["Gabriola", 300], ["Consolas", 600]] as const) {
        const all = FRAMES.map((frame) => fitted(TEXTS[text], { ...frame, font, weight }));
        say("fitted", [text, font ?? null, weight ?? null], all.map(({ lines, size, rise, step, drop }) => [lines, size, rise, step, drop]));
    }
}
for (let text = 0; text < TEXTS.length; text += 1) {
    for (const font of [undefined, "Cascadia Mono"]) {
        const all = [[20, 332], [27, 332], [33, 960], [40, 60], [10, 5]].map(([size, wide]) => wrapped(TEXTS[text], size, wide, font));
        // The last two are long: so many letters to a line, and one letter on each.
        say("wrapped", [text, font ?? null], [...all.slice(0, 3), ...all.slice(3).map((lines) => [lines.length, hashOf(lines.join("\n"))])]);
    }
}

const SAID = ["Tide", "Zo\u00eb & <Co> \"x\"", "\u0642\u0635\u0631 \u0627\u0644\u0646\u0647\u0627\u0631", "\u58a8\u97f5", "\u6771\u4eac\u306e\u591c\u666f\u3068\u96e8", "\uc11c\uc6b8\uc758 \ubc24", "\u{1f335} Mesa", "\u05d0\u4e00", "a\tb\nc\u0085\u007f", "", "\u6f22 \u0627"]
    .map((text) => TEXTS.indexOf(text));
if (SAID.includes(-1)) throw new Error("a text that isn't there");
for (const font of FONTS) for (const text of [SAID[0], SAID[1], SAID[4]]) say("say", [text, font], written(TEXTS[text], 1.005, -2, { size: 61, color: "#123456", font }));
for (const text of SAID) {
    for (const weight of [100, 400, 650, 700, 900]) {
        const all = (["left", "middle", "right"] as const).map((at) => written(TEXTS[text], 3, 4, { size: 60, color: "#123456", weight, at }));
        say("said", [text, weight], all);
    }
    say("paint", text, [
        written(TEXTS[text], 0, 0, { size: 60.01, paint: 'fill="url(#a)"', color: "#123456" }),
        written(TEXTS[text], 0, 0, { size: 60.01, paint: "", font: "Segoe UI" }),
        written(TEXTS[text], 0, 0, { size: 1000 / 3, color: "#000000", font: "Segoe UI Black", weight: 300 }),
    ]);
}

// Texts that chance puts together of all kinds of letters, so many for each seed: all that is made of them as one number.
const PIECES = [
    ..."abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789", ..."        ", ".", ",", "-", "&", "<", '"', "\t", "\n", "\u00a0", "\u3000",
    "\u0301", "\u030c", "\u200d", "\ufe0f", "\u00c9", "\u00e9", "\u0416", "\u03a9", "\u6771", "\u3042", "\uac00", "\u05d0", "\u0627", "\u{1f335}", "\u{1f3fd}",
    "the", "of", " and ", " a ", "Harbor", "\u5b57\u5b57", "\u0627\u0628", "acem", "WWW",
];
say("bits", null, PIECES);
for (let seed = 1; seed <= Number(Deno.args[0] ?? 150); seed += 1) {
    const { between, one, whole } = dice(seed);
    const all = Array.from({ length: 12 }, () => {
        const text = Array.from({ length: whole(1, one([4, 12, 40])) }, () => one(PIECES)).join("");
        const [font, weight] = [one([undefined, ...FONTS]), one([300, 400, 600, 900])];
        const frame = { wide: between(50, 1500), high: between(20, 500), most: between(10, 400), lines: whole(1, 3), font, weight };
        const { lines, size, rise, step, drop } = fitted(text, frame);
        const [small, wide] = [between(5, 60), between(20, 900)];
        const words = { size, color: "#123456", font, weight, at: one(["left", "middle", "right"] as const) };
        return [
            wideOf(text, font, weight), airBefore(text, font), isFromRight(text), lines.join("/"), size, rise, step, drop,
            wrapped(text, small, wide, font).join("/"), written(text, small, wide, words),
        ].join("|");
    }).join("\n");
    say("any", seed, [all.length, hashOf(all)]);
}
