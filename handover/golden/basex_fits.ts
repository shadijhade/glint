// What fits.ts and taste.ts say of a look, line by line: a tag, a tab, the theme, a tab, and what was found of it: its
// tags on the light and on the dark, what it is like on each, and the side that it is made for. A "whole" line has all
// of that, a "look" line the tags that something speaks for and a fingerprint of what it is like.

import { dice, hashOf } from "studio/making/chance.ts";
import { colorOf } from "studio/making/color.ts";
import { madeFor, MOST_TAGS, TAGS, tagsFor } from "studio/making/fits.ts";
import { OPTIONS } from "studio/making/options.ts";
import { traitsOf } from "studio/making/taste.ts";
import {
    FILLS,
    plain,
    SIGNS,
    type Theme,
    withColors,
    withStyle,
} from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";

/** As JSON in the letters of English alone, so that no editor takes a sign in it for the end of a line. */
const plainly = (value: unknown) =>
    JSON.stringify(value).replace(/[^\x20-\x7e]/g, (sign) => `\\u${sign.charCodeAt(0).toString(16).padStart(4, "0")}`);

/** The side that a theme is made for, or that the script can't tell: it takes what is no list for a list of stickers. */
function made(theme: Theme): string {
    try {
        return `${madeFor(theme, { light: seenOf(theme, false), dark: seenOf(theme, true) })}`;
    } catch {
        return "throws";
    }
}

/** What is found of a look. A number has twelve digits after the point: the last ones of a cosine differ by machine. */
function found(theme: Theme, isWhole: boolean): string {
    const sides = [false, true].flatMap((isDark) => {
        const seen = seenOf(theme, isDark);
        const tags = tagsFor(theme, isDark, seen)
            .filter(({ points }) => isWhole || points > 0)
            .map(({ tag, points, fits }) => `${tag}=${points}${fits ? "!" : ""}`);
        const traits = Object.entries(traitsOf(theme, isDark, seen)).map(([name, much]) => `${name}=${much.toFixed(12)}`);
        return [tags.join(" "), isWhole ? traits.join(" ") : `${hashOf(traits.join(" "))}`];
    });
    return [...sides, made(theme)].join(" ## ");
}

const say = (theme: Theme) => console.log(["look", plainly(theme), found(theme, false)].join("\t"));

console.log(`all\t${MOST_TAGS} ${TAGS.join(" ")}`);

const SVG = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'>";
const SCENE = `${SVG}<path fill='#b9d9e6' d='M0 9h40v9z'/><path fill='@accent' d='M9 9h3v3z'/></svg>`;

const WARM = withColors(plain("Warm"), false, { window: "#f6e7d3", sheet: "#fffaf0", accent: "#c2410c" });
const COLD: Theme = { ...withColors(plain("Cold"), true, { window: "#0d1b2a", sheet: "#12263a", accent: "#38bdf8" }), mode: "dark" };
const PINK = withColors(plain("Pink"), false, { window: "#fdf2f8", accent: "#f472b6" });
const GRAY = withColors(withColors(plain("Gray"), false, { window: "#eeeeee", accent: "#777777" }), true, {
    window: "#202020",
    accent: "#999999",
});
const LOUD = withColors(plain("Loud"), true, { window: "#3b0764 to #be185d at 45", accent: "#a3e635 to #22d3ee" });
const BAY: Theme = {
    ...plain("Bay"),
    mode: "light",
    style: {
        light: { window: "#d7e8ef to #f6efe2 at 120", sheet: "#fbfdff", text: "#17293b", accent: "#1f6fa8", weather: "petals" },
        scene: "own",
        corners: "round",
        drawings: { scene: SCENE },
    },
};
const HARBOR: Theme = {
    ...plain("Harbor"),
    author: "Ada",
    about: "A harbor in the morning, and at night.",
    tags: ["calm", "sea"],
    style: {
        light: { window: "#dbe7f1 to #f7e6d6 at 120", sidebar: "#12283a to #1d1a33", text: "#14202c", accent: "#0b6aa8 to #8a3f9c at 90" },
        dark: { window: "#0d1822 to #2a1c2e at 120", sheet: "#121e2a", text: "#9aa3ad", toolbar: "#1f6f9f", scene: "city" },
        scene: "sea",
        weather: "rain",
        head: "large",
    },
};
const MUD: Theme = {
    ...plain("Mud"),
    style: {
        light: { window: "#777777 to #888888", sheet: "#808080", text: "#7a7a7a", folder: "#828282", red: "#808080" },
        dark: { window: "#000000", sheet: "#050505", text: "#0a0a0a", accent: "#000000", folder: "#020202" },
        rows: "cards",
    },
};
const DIM = withColors(withColors(plain("Dim"), false, { sheet: "#ffffff", text: "#fefefe" }), true, { sheet: "#101010" });
const HID = withColors(withColors(plain("Hid"), true, { sheet: "#101010", folder: "#111111" }), false, { sheet: "#fafafa" });

const BASES = [plain(), plain("Plain"), WARM, COLD, PINK, GRAY, LOUD, BAY, HARBOR, MUD, DIM, HID];
for (const base of BASES) {
    console.log(["whole", plainly(base), found(base, true)].join("\t"));
    say({ ...base, mode: base.mode === "dark" ? "light" : "dark" });
}

const STYLES: Record<string, unknown>[] = [
    { motion: "slow" }, { motion: "quick" }, { names: "kinds" }, { corners: "round" }, { corners: "full" },
    { corners: "square" }, { corners: "slight" }, { corners: "nope" }, { corners: null }, { corners: 3 },
    { tones: "pastel" }, { stickers: [{ art: "moon" }] }, { stickers: [] }, { stickers: "x" }, { stickers: "" },
    { stickers: { length: 2 } }, { stickers: { length: "0" } }, { stickers: { length: "3" } }, { stickers: { length: true } },
    { stickers: { length: [4] } }, { stickers: { length: {} } }, { stickers: { size: 2 } }, { stickers: 5 }, { stickers: true },
    { stickers: null }, { scene: "none", pattern: "none", weather: "none" }, { scene: "peaks" }, { scene: "dunes" },
    { scene: "blossom" }, { lines: "none" }, { icons: "line" }, { icons: "pixel" }, { icons: "block" }, { film: "scan" },
    { scene: "sunset" }, { scene: "rays" }, { scene: "shapes" }, { weather: "code" }, { weather: "snow" },
    { weather: "fireflies" }, { scene: "city" }, { scene: "rooftops" }, { weather: "stars" }, { icons: "neon" },
    { icons: "sketch" }, { film: "grain" }, { pattern: "lines" }, { pattern: "grid" }, { pattern: "dots" },
    { scene: "planets" }, { scene: "planets", weather: "stars", icons: "neon" }, { scene: null }, { icons: 5 },
    { icons: ["neon"] }, { icons: "" }, { scene: "own" }, { icons: "pixel block" }, { icons: " pixel" },
    { light: { scene: "peaks" }, scene: "none" }, { dark: { weather: "stars", scene: "none" }, scene: "planets" },
    { light: { icons: "neon", corners: "full", head: "poster" } }, { dark: { stickers: [1] } }, { light: { stickers: [] }, stickers: [1] },
    { head: "hidden" }, { head: "small" }, { head: "regular" }, { head: "large" }, { head: "huge" }, { head: "poster" },
    { head: "Poster" }, { head: 2 }, { head: null }, { motion: "slow", lines: "none", icons: "line", names: "kinds" },
    { icons: "pixel", film: "scan", scene: "sunset", weather: "code" }, { tones: "pastel", corners: "full", stickers: [{}] },
];
for (const [at, style] of STYLES.entries()) say(withStyle(at % 2 > 0 ? COLD : WARM, style));

const FONTS: Record<string, unknown>[] = [
    { font: "Georgia" }, { headFont: "Times New Roman" }, { font: "SITKA Text" }, { font: "Segoe UI" },
    { font: "\u212aambria" }, { font: "Cambria Math", headFont: "Inter" }, { font: null }, { font: 5 },
    { headFont: ["Palatino"] }, { font: "garamond-pro" }, { font: "Antiquarian" }, { font: "Con\u017ftantia" },
    { font: "con\u0073tantia" }, { font: "TIME\u017f" }, { font: "georgi", headFont: "a" }, { headFont: { name: "Georgia" } },
];
for (const fonts of FONTS) say({ ...WARM, ...fonts });

/** A theme of any colors at all on one side or on both, with some of what a style can say. */
function anyTheme(seed: number): Theme {
    const { between, does, whole } = dice(seed);
    const color = () => colorOf({ l: between(0, 1), c: between(0, 0.25), h: between(0, 360) });
    const keys = [...FILLS, "sheet", "panel", "card", "text", "quiet", "folder", ...SIGNS];
    let theme = plain(`Any ${seed}`);
    for (const isDark of [false, true]) {
        if (!does(0.7)) continue;
        const colors = keys.filter(() => does(0.4)).map((key) => [key, color()]);
        theme = withColors(theme, isDark, Object.fromEntries(colors));
    }
    const said = ["scene", "weather", "pattern", "icons", "film", "corners", "head", "tones", "names", "lines", "motion"]
        .filter(() => does(0.35))
        .map((key) => {
            const all = OPTIONS[key].of ?? [];
            return [key, all[whole(0, all.length - 1)]];
        });
    const mode = ["light", "dark", "system", undefined][whole(0, 3)];
    return { ...withStyle(theme, Object.fromEntries(said)), mode };
}
for (let seed = 1; seed <= 40; seed += 1) say(anyTheme(seed));
