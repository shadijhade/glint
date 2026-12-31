// What eyes.ts sees, line by line: a tag, a tab, and what was seen. An "eyes" line has all eyes, a "through" line colors
// and what an eye sees in their place, a "theme" line sets the theme that the lines after it are about, a "seen" line
// has it whole as an eye sees it, a "print" line a fingerprint of that and its length, an "alike" line the colors that
// each eye mixes up on a side of it, a "mixed" line the same for colors that stand in the line itself, and a "paint"
// line a text of a style and what becomes of it.

import { dice, hashOf } from "studio/making/chance.ts";
import { colorOf } from "studio/making/color.ts";
import { alike, EYES, seenThrough, through } from "studio/making/eyes.ts";
import {
    plain,
    type Seen,
    SIGNS,
    styleOf,
    type Theme,
    withColors,
    withStyle,
} from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";

/** As JSON in the letters of English alone, so that no editor takes a sign in it for the end of a line. */
const plainly = (value: unknown) =>
    JSON.stringify(value).replace(/[^\x20-\x7e]/g, (sign) => `\\u${sign.charCodeAt(0).toString(16).padStart(4, "0")}`);

const say = (...parts: string[]) => console.log(parts.join("\t"));

say("eyes", plainly(EYES));

/** The eyes, and two that are none: one sees what is there. */
const ALL = [...EYES.map(({ id }) => id), "", "none"];

const throws = dice(7);
const COLORS = [
    "#ff0000", "#00ff00", "#0000ff", "#ffffff", "#000000", "#777777", "#ff7700", "#101820", "#302018", "#FF0000", "#AbCdEf",
    "#010101", "#020202", "#030303", "#0a0a0a", "#0b0b0b", "#fefefe", "#fdfdfd", "#808080", "#7f7f7f", "#c0392b", "#5d7a1f",
    "#ffff00", "#00ffff", "#ff00ff", "#123456", "#654321", "#fedcba", "#0f0f0f", "#f0f0f0", "#800000", "#008000", "#000080",
    // What is no color is still seen as something.
    "red", "#f00", "#ff", "#12345", "#1234567", "#ggg", "ff0000", "#FF00", "#1e3", "#", "white", "#ff00zz",
    ...Array.from({ length: 60 }, () => colorOf({ l: throws.between(0, 1), c: throws.between(0, 0.3), h: throws.between(0, 360) })),
];
for (const eye of ALL) say(`through ${eye}`, COLORS.join(" "), COLORS.map((color) => through(eye, color)).join(" "));

const SVG = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'>";
const MASK = "<mask id='fade'><path fill='#ffffff' d='M0 0h40v20z'/></mask>";
const SEA = "<path fill='#b9d9e6' d='M0 9h40v9z'/>";
const CLOUD = "<path fill='#fff' d='M3 3h4v4z'/>";
const BOAT = "<path fill='@accent' stroke=\"Black\" d='M9 9h3v3z'/>";
const SCENE = `${SVG}${MASK}<g mask='url(#fade)' style='stop-color: #F80; fill:white'>${SEA}${CLOUD}${BOAT}</g></svg>`;
const DRAWING =
    "<svg viewBox='0 0 9 9'><g id='aabbcc' fill='#ff0000'><path stroke='white' d='M1 1h3'/><use href='#aabbcc'/></g></svg>";

const LAMP = withStyle(withColors(plain("Lamp"), true, { window: "#ff0000 to #000000 at 45", sheet: "#101010" }), {
    corners: "round",
    stickers: [{ draw: "cat", color: "#ff0000" }],
    drawings: { a: DRAWING },
});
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
const HARBOR: Theme = {
    ...plain("Harbor"),
    author: "Ada",
    about: "A harbor: fill='#ff0000', and at night.",
    tags: ["calm", "#00ff00"],
    style: {
        light: {
            window: "#dbe7f1 to #f7e6d6 at 120",
            sidebar: "#12283a to #1d1a33",
            title: "",
            text: "#14202c",
            accent: "#0b6aa8 to #8a3f9c at 90",
            selection: "#0b6aa8",
            scene: "sea",
        },
        dark: {
            window: "#0d1822 to #2a1c2e at 120",
            sheet: "#121e2a",
            text: "#9aa3ad",
            toolbar: "#1f6f9f",
            head: "#1f6f9f to #0d1822",
            glow: "#ff8a5c",
            scene: "city",
            weatherColor: "#aaccee",
            green: "#5d7a1f",
            red: "#c0392b",
        },
        weather: "rain",
        head: "large",
        stickers: [
            { draw: "anchor", color: "#0b6aa8", size: 2, on: true, note: null, more: ["#00FF00", "fill:#00f", 5, ["#123456"]] },
            { draw: "<svg><path fill='#f00' stroke=\"#00ff00\"/></svg>", color: "white" },
        ],
        emblem: "<svg><circle fill = '#abc'/></svg>",
        tint: "#C0FFEE",
        shade: "#c0ffee ",
        level: 0.5,
        flag: false,
        nothing: null,
    },
};
const NIGHT: Theme = {
    ...plain("Night"),
    mode: "dark",
    style: {
        dark: { window: "#0b1020 to #1a1033 at 160", sheet: "#101528", text: "#e8ecff", accent: "#7aa2ff", preview: "#1a1033" },
        scene: "own",
        weather: "stars",
        drawings: { scene: `${SVG}<path fill='#0b1020' d='M0 0h40v20z'/><path STROKE='#FDF6C8' d='M5 5h1v1z'/></svg>` },
    },
};
const MUD: Theme = {
    ...plain("Mud"),
    style: {
        light: { window: "#777777 to #888888", sheet: "#808080", text: "#7a7a7a", folder: "#828282", red: "#808080", pink: "#c0392b" },
        dark: { window: "#000000", sheet: "#050505", text: "#0a0a0a", accent: "#00a000", folder: "#a05000", orange: "#a06000" },
    },
};

/** The themes, and the eyes that each is written whole for. The others have a fingerprint. */
const THEMES: [Theme, string[]][] = [
    [plain(), ["no-red", "sun"]],
    [LAMP, ["no-red", "no-color"]],
    [BAY, ["no-green", "blur"]],
    [HARBOR, ["no-blue", "", "sun"]],
    [NIGHT, ["no-color"]],
    [MUD, ["none"]],
];
for (const [theme, whole] of THEMES) {
    say("theme", plainly(theme));
    const seen = { light: seenOf(theme, false), dark: seenOf(theme, true) };
    for (const eye of ALL) {
        const made = JSON.stringify(seenThrough(theme, eye, seen));
        if (whole.includes(eye)) say(`seen ${eye}`, plainly(JSON.parse(made)));
        else say(`print ${eye}`, `${hashOf(made)} ${made.length}`);
    }
    for (const isDark of [false, true]) {
        const side = isDark ? seen.dark : seen.light;
        say(`alike ${isDark}`, ALL.map((eye) => `${eye}:${alike(side, eye).map((pair) => pair.join("-")).join(",")}`).join(" | "));
    }
}

/** Colors for the signs, the accent and the folders that are often near to each other, and some that are two. */
const KEYS = [...SIGNS, "accent", "folder"];
for (let seed = 1; seed <= 60; seed += 1) {
    const { between, does } = dice(seed);
    const [light, strong] = [between(0.3, 0.8), between(0.04, 0.2)];
    const color = () => colorOf({ l: light + between(-0.12, 0.12), c: strong + between(-0.03, 0.08), h: between(0, 360) });
    const colors = KEYS.map(() => (does(0.15) ? `${color()} to ${color()}` : color()));
    const seen: Seen = Object.fromEntries(KEYS.map((key, at) => [key, colors[at]]));
    const found = ALL.map((eye) => `${eye}:${alike(seen, eye).map((pair) => pair.join("-")).join(",")}`);
    say("mixed", colors.join(","), found.join(" | "));
}

const PAINTS = [
    "", "#ff0000", "#FF0000", "#f00", " #ff0000", "#ff0000\n", "#ff00000", "fill", "fill=", 'fill="', "fill= ", "stroke:",
    'fill="#ff0000"', "fill='#F00'", 'FILL = "#Ff0000"', "stroke:#abc;", "stop-color: white", "Stop-Color:BLACK",
    'fill="whitesmoke"', 'fill="#ff00000"', 'fill="#ff00"', 'fill="#ff000"', 'fill="#ff"', 'xfill="#f00"', '_fill="#f00"',
    '-fill="#f00"', '\u00e9fill="#f00"', '9fill="#f00"', 'fill\u00a0=\u00a0"#f00"', "fill\n=\n'#f00'", "fill\u2028:\u3000#f00",
    "fill\ufeff=#f00", "fill\u0085=#f00", "fill\u200b=#f00", "fill\u180e=#f00", "fill\u2029=\u1680#f00", "fill\t\r\n\f\v =#f00",
    'fill=""#f00"', 'fill=" #f00"', "fill= ' white'", "fill=#f00fill=#0f0", "fill=#f00 fill=#0f0", "fill=fill=#f00",
    "stop-colors=#f00", "stop-color-fill=#f00", "stop-color=fill", "fill:#f00;stroke:#0f0;stop-color:#00f", "fill=#FFF",
    "fill=white;", "fill=White", "fill=WHITE!", "fill=whitex", "fill=white_", "fill=white-", "fill=blackboard", "fill=#abcdefg",
    "fill=#abcdef0", "fill=#abc-", "fill=#abc\u00e9", "fill=#abcdef\u00e9", "fill=#abcg", "fill=#abcd", "fill=#abcde",
    "\u017ftroke=#f00", "fill=blac\u212a", "\ufb01ll=#f00", "\ud83d\ude00fill=#f00\ud83d\ude00", "fill = \"#f00\" stroke = '#0F0'",
    "fill==#f00", "fill:=#f00", "fill='\"#f00", "fill=' \"#f00", 'fill="\t#f00"', "Fill:#aBcDeF", "fill=#ff0000ff", "fill:#ggg",
    "fill=##f00", "fill=# f00", "fill=#", "fill=w", "fill=whit", "fill=black", "FILL=BLACK", "fill=blackwhite", "fill=black white",
    "stroke=white stroke=black stroke=#fff stroke=#000", "stopcolor=#f00", "stop-color=#f00", "stop -color=#f00", "stop- color=#f00",
    "stop\u2010color=#f00", "sTOP-cOLOR=#F00", "fill.stroke=#f00", "fill stroke=#f00", "fillstroke=#f00", "strokefill=#f00",
    "a fill=#f00 b", ".fill=#f00.", "@fill=#f00", "fill=@accent", "fill='@accent' stroke='#f00'", "fill=#f00#0f0", "fill=#f00,#0f0",
    "fill=#ff0000#00ff00", "fill=#f0f0f0f", "fill=#f0f0f0 f", "fill:white;fill:black;", "fill=whiteblack", "\u00e9", "\u00e9fill",
    "fill\u00e9=#f00", "fill=\u00e9#f00", DRAWING, SCENE,
];
const OWN = withColors(plain("Own"), false, { accent: "#aa3300" });
const SEEN = { light: seenOf(OWN, false), dark: seenOf(OWN, true) };
for (const text of PAINTS) {
    const made = ["no-red", "blur"].map((eye) => styleOf(seenThrough(withStyle(OWN, { note: text }), eye, SEEN)).note);
    say("paint", plainly([text]), plainly(made));
}
