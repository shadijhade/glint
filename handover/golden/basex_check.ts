// What check.ts finds and how it mends, line by line: a tag, a tab, and what was found. A "theme" line sets the theme
// that the lines after it are about. A line of three parts has what was asked about in the middle.

import { dice, hashOf } from "studio/making/chance.ts";
import { faults, inkOn, mended, type Pair, pairs, readOn, ready } from "studio/making/check.ts";
import { colorOf } from "studio/making/color.ts";
import { underFiles } from "studio/making/modes.ts";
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

const say = (tag: string, ...parts: unknown[]) => {
    const made = parts.pop();
    console.log([tag, ...parts.map(plainly), typeof made === "string" ? made : plainly(made)].join("\t"));
};
// A ratio has nine digits after the point here: the last ones of a power are not the same on every machine.
const rows = (all: Pair[]) =>
    all.map(({ id, text, on, ratio, least }) => `${id} ${text} on ${on} ${ratio.toFixed(9)} of ${least}`);

const SVG = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'>";
const MASK = "<mask id='fade'><path fill='#ffffff' d='M0 0h40v20z'/></mask>";
const SCENE = `${SVG}${MASK}<g mask='url(#fade)'><path fill='#b9d9e6' d='M0 9h40v9z'/><path fill='@accent' d='M9 9h3v3z'/></g></svg>`;

const BAY: Theme = {
    ...plain("Bay"),
    mode: "light",
    style: {
        light: {
            window: "#d7e8ef to #f6efe2 at 120",
            sheet: "#fbfdff",
            text: "#17293b",
            quiet: "#4f6273",
            accent: "#1f6fa8",
            folder: "#d98e2b",
            red: "#c2352b",
            weather: "petals",
        },
        scene: "own",
        corners: "round",
        drawings: { scene: SCENE },
    },
};
const EMBER: Theme = {
    ...plain("Ember"),
    mode: "dark",
    style: { dark: { window: "#1d1116", sheet: "#26171c", text: "#f7e9e4", accent: "#ff5c7a to #ffb347 at 90" } },
};
const DEN: Theme = {
    ...plain("Den"),
    mode: "light",
    style: { light: { window: "#241a12", sheet: "#f6eddc", text: "#2a1f16", accent: "#2f6b4a", card: "#5a3d28" } },
};
const HARBOR: Theme = {
    ...plain("Harbor"),
    author: "Ada",
    about: "A harbor in the morning, and at night.",
    tags: ["calm", "sea"],
    style: {
        light: {
            window: "#dbe7f1 to #f7e6d6 at 120",
            sidebar: "#12283a to #1d1a33",
            text: "#14202c",
            accent: "#0b6aa8 to #8a3f9c at 90",
            selection: "#cfe3f3",
        },
        dark: { window: "#0d1822 to #2a1c2e at 120", sheet: "#121e2a", text: "#9aa3ad", toolbar: "#1f6f9f" },
        barFill: "accent",
    },
};
const NIGHT: Theme = {
    ...plain("Night"),
    mode: "dark",
    font: "Georgia",
    style: {
        dark: {
            window: "#0b1026 to #1c1436 at 45",
            sheet: "#141a33",
            panel: "#1b2342",
            title: "#0b1026",
            sidebar: "#10162e to #1c1436",
            preview: "#141a33",
            head: "#27306a to #5a2d82 at 90",
            toolbar: "#1b2342",
            card: "#1d2547",
            text: "#e7ecff",
            quiet: "#9aa6cf",
            line: "#2a3566",
            accent: "#ffb454 to #ff6f91 at 90",
            folder: "#ffd27a",
            red: "#ff6b6b",
            orange: "#ff9f5a",
            yellow: "#ffe27a",
            green: "#7ee0a1",
            teal: "#5fd6d0",
            blue: "#7aa8ff",
            purple: "#b79aff",
            pink: "#ff8ad1",
            selection: "#33407a",
            glow: "#7aa8ff",
            patternColor: "#3a4a8f",
            weatherColor: "#c9d4ff",
            scene: "own",
            pattern: "stars",
            weather: "snow",
        },
        rows: "cards",
        corners: "soft",
        drawings: { scene: SCENE, "folder-music": `${SVG}<path fill='#ff8ad1' d='M1 1h2'/></svg>` },
    },
};
const MUD: Theme = {
    ...plain("Mud"),
    style: {
        light: {
            window: "#777777 to #888888",
            sheet: "#808080",
            text: "#7a7a7a",
            quiet: "#858585",
            accent: "#808890 to #908880 at 10",
            folder: "#828282",
            panel: "#3a3a3a",
            title: "#f0f0f0 to #101010 at 90",
            sidebar: "#808080",
            head: "#ffff00",
            toolbar: "#0000ff to #ff0000",
            preview: "#7f7f7f",
            card: "#818181",
            red: "#808080",
            yellow: "#7f8080",
        },
        dark: {
            window: "#000000",
            sheet: "#050505",
            text: "#0a0a0a",
            quiet: "#111111",
            accent: "#000000",
            folder: "#020202",
            sidebar: "#ffffff to #eeeeee",
            card: "#f8f8f8",
        },
        rows: "cards",
        barFill: "accent",
    },
};
const OPEN: Theme = {
    ...plain("Open"),
    mode: "dark",
    style: {
        dark: { window: "#182030 to #302018 at 60", text: "#607080", quiet: "#405060", folder: "#283848", blue: "#203040" },
        sheet: "open",
        barFill: "accent",
    },
};
const PALE = withColors(plain("Pale"), false, { sheet: "#ffffff", text: "#222222", quiet: "#c0c0c0", red: "#ffaaaa" });
const FINE = withColors(plain("Fine"), true, { window: "#101418", text: "#f0f0f0", title: "#ffffff to #dddddd" });
const LOUD = withColors(plain("Loud"), false, { sheet: "#ffe100", card: "#ffffff", yellow: "#d9a400" });
const ON_CARDS = withStyle(LOUD, { rows: "cards" });
const LAMP: Theme = {
    ...withColors(plain("Lamp"), true, { window: "#101820", accent: "#ffb45a", folder: "#e89a3c" }),
    author: "Ada",
    about: "A warm light.",
    tags: ["dark"],
};
const ODD: Theme = {
    ...plain("  glint\u00a0"),
    mode: "system",
    backdrop: "mica",
    style: {
        light: { window: "", sheet: "#fafafa", text: "", panel: "#fafafa", title: "#fafafa", weather: 0 },
        dark: { window: "#202020 to #303030", accent: "#808080 to #909090 at 30", scene: null, pattern: "" },
    },
};

const LOOKS = [plain(), plain("Plain"), BAY, EMBER, DEN, HARBOR, NIGHT, MUD, OPEN, PALE, FINE, LOUD, ON_CARDS, LAMP, { ...LAMP, mode: "dark" }, ODD];
const TAKEN = [" bay ", "LAMP", "Night\u2003"];

const sidesOf = (theme: Theme) => ({ light: seenOf(theme, false), dark: seenOf(theme, true) });
const undone = (theme: Theme, taken: string[] = []) =>
    ready(theme, sidesOf(theme), taken).flatMap(({ id, isDone }) => (isDone ? [] : [id]));

say("taken", TAKEN);
for (const [at, theme] of LOOKS.entries()) {
    say("theme", theme);
    const [under] = underFiles(theme);
    for (const isDark of [false, true]) {
        const seen = seenOf(theme, isDark);
        say(`pairs ${isDark}`, rows(pairs(seen, under)));
        say(`faults ${isDark}`, rows(faults(seen, under)));
        if (at < 3 || under === "card") say(`labels ${isDark}`, pairs(seen, under).map(({ id, label }) => `${id}: ${label}`));
        say(`plain ${isDark}`, [pairs(seen).map(({ id, on, text }) => `${id} ${text} on ${on}`), faults(seen).map(({ id }) => id)]);
        say(`mended ${isDark}`, mended(theme, isDark, seen));
        say(`read ${isDark}`, readOn(theme, isDark));
        say(`ink ${isDark}`, ["#000000", "#ffffff", "#808080", "#101010 to #f0f0f0", seen.sidebar, seen.window].map((ground) => inkOn(seen, ground)));
    }
    if (at < 3) say("ready", ready(theme, sidesOf(theme), TAKEN));
    say("undone", [undone(theme), undone(theme, TAKEN)]);
}

// What a theme lacks that is as it should be, but for one thing.
const GOOD: Theme = { ...LAMP, mode: "dark" };
const SEEN = sidesOf(GOOD);
say("good", GOOD);
const lacks = (theme: Theme) =>
    ready(theme, SEEN)
        .flatMap(({ id, isDone }) => (isDone ? [] : [id]))
        .join(" ");

const WORDS = [
    "http://x", "HTTP://X", "see http://x.y", "xhttp://a", "a http:// b", "www.a", "awww.a", "www. a", "mailto:x",
    "mailto: x", "_www.x", "-www.x", "\u00e9 www.x", "\u00e9www.x", "\u017f://x", "\u212a://x", "a+b.c-d://e",
    "1http://x", "+http://x", "www.://", "http://", "h://", "h:// x", "h://\u00a0x", "wWw.X", "MAILTO:X", "\u017fww.x",
    "\u212awww.x", "\u017fwww.x", "swww.x", "1://x", "a1://x", "://x", "mailto:\u{1f600}", "www.\u{1f600}", "www.\ufeffx",
    "example.com", "a.co", "a.community", "A.COM", "a.Com", "a.cOm", "1.io", "\u00e9.de", ".com", " .com", "x.com1",
    "x.com\u00e9", "x.com.", "x.com_", "x.in fo", "x.info", "x.infos", "x.tvto", "\u65e5.jp", "x.COM\u00e9", "x.COm",
    "\u0663.com", "x.com\u0663", "\u2177.com", "\u00aa.com", "e\u0301.com", "x.IN", "x.Eu", "x.eu!", "x..com", "x. com",
    "\u{1d400}.com", "x.com\u{1d400}", "x.com\u{1f600}", "a.b.xyz", "A warm light.", "Dr.No", "v1.0", "node.js", "a.sh",
    "",
];
for (const text of WORDS) {
    const all = [{ ...GOOD, name: text }, { ...GOOD, author: text }, { ...GOOD, about: text }, { ...GOOD, tags: [text] }];
    say("words", text, all.map(lacks).join("|"));
}
const face = "\u{1f600}";
const LONG: Theme[] = [
    { ...GOOD, name: face.repeat(40) },
    { ...GOOD, name: face.repeat(41) },
    { ...GOOD, author: "a".repeat(40) },
    { ...GOOD, author: "a".repeat(41) },
    { ...GOOD, about: "\u00e9".repeat(160) },
    { ...GOOD, about: "\u00e9".repeat(161) },
    { ...GOOD, tags: ["a", "b", "c", "d", "e"] },
    { ...GOOD, tags: ["a", "b", "c", "d", "e", "f"] },
    { ...GOOD, tags: ["a".repeat(16)] },
    { ...GOOD, tags: ["a".repeat(17)] },
    { ...GOOD, tags: [] },
    { ...GOOD, author: " \t\ufeff" },
    { ...GOOD, about: "\u0085" },
    { ...GOOD, name: "GLINT" },
    { ...GOOD, name: "\ufeffGlint\u3000" },
    { ...GOOD, name: "\u0130stanbul" },
    { ...GOOD, mode: "light" },
    { ...GOOD, mode: "system" },
    { ...GOOD, backdrop: "mica" },
    { ...GOOD, font: "Inter" },
];
for (const theme of LONG) say("lacks", theme, lacks(theme));

const DRAWN = [
    "<svg viewBox='0 0 9 9'><circle cx='4' cy='4' r='3' fill='@accent'/></svg>",
    "<svg><text>Moon</text></svg>",
    "<svg><use href='https://example.com/a.svg'/></svg>",
    "<svg><use href='#a'/></svg>",
    "<svg><use xlink:href=\"#a\"/></svg>",
    "<svg><use href = \"  #a\"/></svg>",
    "<svg><use href=a/></svg>",
    "<svg><use href=''/></svg>",
    "<svg><use HREF=\"x\"/></svg>",
    "<svg><use href\n=\n'\nx'/></svg>",
    "<svg><path onclick=\"x\"/></svg>",
    "<svg><path\tonload = 'x'/></svg>",
    "<svg><path on=\"x\"/></svg>",
    "<svg><path only-x=\"1\"/></svg>",
    "<svg><path data-on=\"x\"/></svg>",
    "<svg><path ONx=1/></svg>",
    "<svg><path on\u00e9=1/></svg>",
    "<svg\u00a0onx=1></svg>",
    "<svg><path fill=\"url(#g)\"/></svg>",
    "<svg><path fill=\"url(x)\"/></svg>",
    "<svg><path fill=\"URL( 'x')\"/></svg>",
    "<svg><path fill=\"url( '#x')\"/></svg>",
    "<svg><path style=\"fill:url()\"/></svg>",
    "<svg><path fill='url(\"\")'/></svg>",
    "<svg><path fill='url('/></svg>",
    "",
    "no tags",
    "<svg",
    "< svg>",
    "<SVG></SVG>",
    "<svg><Path/></svg>",
    "<svg><g-x/></svg>",
    "<svg><g_x/></svg>",
    "<svg><g1/></svg>",
    "<svg><linearGradient id='a'/><line/><polyline/><title>x</title><desc/><metadata/><symbol/><clipPath/></svg>",
    "<svg><radialGradient/><stop/><mask/><defs/><use/><polygon/><ellipse/><rect/><circle/></svg>",
    "<svg><!-- c --><path/></svg>",
    "<svg>a > b</svg>",
    "<svg><path d='M0 0' <path/></svg>",
    "<svg></svgs>",
    "</svg>",
    "<svg/><\u00e9>",
    "<svg><a/></svg>",
    "<svg><image/></svg>",
    "<svg><script>x</script></svg>",
    "<svg><style/></svg>",
    "<svg><foreignObject/></svg>",
];
for (const drawing of DRAWN) say("drawn", drawing, lacks(withStyle(GOOD, { drawings: { moon: drawing } })));

const STYLES: Record<string, unknown>[] = [
    { corners: "roundish" }, { corners: "round" }, { corners: ["round"] }, { corners: "soft" }, { corners: null },
    { glowStrength: 50 }, { glowStrength: 50.5 }, { glowStrength: 101 }, { glowStrength: -1 }, { glowStrength: "50" },
    { glowStrength: 0 }, { glowStrength: 100 }, { desktop: 18 }, { desktop: 19 },
    { headPicture: true }, { headPicture: false }, { headPicture: "true" }, { headPicture: 1 },
    { cornerRows: "" }, { cornerRows: "round" }, { cornerRows: "x" }, { tabMarks: "" }, { folderSign: 5 },
    { folderSign: "star" }, { barHides: { a: 1 } }, { barHides: "search" }, { emblem: "moon" },
    { emblem: "<svg><script/></svg>" }, { emblem: "<svg><path/></svg>" }, { folderSign: "  <svg><path/></svg>" },
    { folderSign: "\u00a0<svg><image/></svg>" }, { folderSign: "x<svg><image/></svg>" },
    { stickers: [{ draw: "<svg><image/></svg>" }] }, { stickers: [{ art: "moon" }, { draw: "<svg><g/></svg>" }] },
    { stickers: [{ draw: "star" }] }, { stickers: [] },
    { light: { window: "#aaaaaa to #BBBBBB AT 9" } }, { light: { window: "#aaaaaa to #bbbbbb at 1000" } },
    { light: { window: "#aaaaaa to #bbbbbb at 100" } }, { light: { window: "#aaaaaa to #bbbbbb at" } },
    { light: { window: "#aaaaaa  to #bbbbbb" } }, { light: { window: "#aaaaaa to #bbbbbb " } },
    { light: { sheet: "#aaaaaa to #bbbbbb" } }, { light: { window: ["#aaaaaa to #bbbbbb"] } },
    { light: { window: ["#aaaaaa"] } }, { light: { sheet: "#AAAAAA" } }, { light: { sheet: "#aaa" } },
    { light: { sheet: "#aaaaaa\n" } }, { light: { window: null } }, { light: { window: 5 } },
    { light: { scene: "own" } }, { light: { scene: "nope" } }, { light: { pattern: "dots" } },
    { light: { weather: "snow" } }, { light: { corners: "round" } }, { light: { unknown: 1 } },
    { dark: { glow: "#101010 TO #202020" } }, { dark: { glow: "#10101g" } },
    { light: "abc" }, { light: "" }, { light: 5 }, { light: [] }, { light: ["x"] }, { light: null }, { light: {} },
    { zzz: 1 }, { rows: "cards" }, { sheet: "open" }, { drawings: {} }, { drawings: { a: "<svg/>" } },
    { glowStrength: 1e2 }, { glassTint: 30 }, { glassTint: 30.000001 }, { bar: "bottom" }, { bar: "top" },
];
for (const style of STYLES) say("style", style, lacks(withStyle(GOOD, style)));

/** A theme of any colors at all, some of its grounds of two, whose files lie on cards or on the sheet. */
function anyTheme(seed: number): Theme {
    const { between, does } = dice(seed);
    const color = () => colorOf({ l: between(0, 1), c: between(0, 0.25), h: between(0, 360) });
    const keys = [...FILLS, "sheet", "panel", "card", "text", "quiet", "folder", ...SIGNS].filter(() => does(0.6));
    const fillOf = (key: string) =>
        (FILLS as readonly string[]).includes(key) && does(0.4) ? `${color()} to ${color()}` : color();
    const any = withColors(plain("Any"), seed % 2 > 0, Object.fromEntries(keys.map((key) => [key, fillOf(key)])));
    return withStyle(any, { rows: does(0.4) ? "cards" : undefined });
}

const print = (made: unknown) => `${hashOf(JSON.stringify(made))}`;
for (let seed = 1; seed <= 300; seed += 1) {
    const isDark = seed % 2 > 0;
    const theme = anyTheme(seed);
    const seen = seenOf(theme, isDark);
    const [under] = underFiles(theme);
    const found = [rows(pairs(seen, under)), rows(faults(seen, under))];
    const all = [theme, ...found, mended(theme, isDark, seen), readOn(theme, isDark), readOn(theme, !isDark)];
    say(`seed ${seed}`, `${all.map(print).join(" ")} ${undone(theme).join(",")}`);
}
