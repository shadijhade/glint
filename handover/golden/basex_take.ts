// What take.ts writes for other programs, line by line: a tag, a tab, and what was written. A "theme" line sets the
// theme that the lines after it are about. A text that is long is there as its fingerprint and its length.

import { dice, hashOf } from "studio/making/chance.ts";
import { colorOf } from "studio/making/color.ts";
import { FORMS } from "studio/making/take.ts";
import {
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

const SVG = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'>";
const SCENE = `${SVG}<path fill='#b9d9e6' d='M0 9h40v9z'/><path fill='@accent' d='M9 9h3v3z'/></svg>`;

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
            selection: "#33407a to #5a2d82 at 10",
            glow: "#7aa8ff",
            patternColor: "#3a4a8f",
            weatherColor: "#c9d4ff",
            scene: "own",
            pattern: "stars",
            weather: "snow",
        },
        rows: "cards",
        corners: "soft",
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
            selection: "#7a7a7a",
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
            glow: "#ff00ff to #00ffff at 270",
        },
        rows: "cards",
        barFill: "accent",
    },
};
const TIDE = withColors(withColors(plain("Tide"), false, { window: "#d0e8f0 to #ffffff" }), true, { window: "#04141f" });
const WAYS: Theme = {
    ...plain("Ways"),
    style: {
        light: { window: "#d0e8f0 to #ffffff at 0", title: "#aaccee to #eeccaa at x", head: "#abcdef TO #fedcba AT 1e3" },
        dark: { window: "#04141f to #1f1404 at 359.6", sheet: "", text: "#EEEEEE", accent: "", selection: "#445566" },
    },
};
const PALE = withColors(plain("Pale"), false, { sheet: "#ffffff", text: "#222222", quiet: "#c0c0c0", red: "#ffaaaa" });
const FINE = withColors(plain("Fine"), true, { window: "#101418", text: "#f0f0f0", title: "#ffffff to #dddddd" });
const LOUD = withStyle(withColors(plain("Loud"), false, { sheet: "#ffe100", card: "#ffffff", yellow: "#d9a400" }), { rows: "cards" });

const LOOKS: Theme[] = [
    plain(),
    plain("Plain"),
    BAY,
    { ...BAY, mode: undefined },
    EMBER,
    { ...EMBER, mode: "system" },
    DEN,
    { ...DEN, mode: "auto" },
    HARBOR,
    { ...HARBOR, mode: "light" },
    { ...HARBOR, mode: "dark" },
    NIGHT,
    { ...NIGHT, mode: "system" },
    MUD,
    TIDE,
    WAYS,
    PALE,
    FINE,
    LOUD,
];

/** Of which themes the whole of some files is here, by their places in the list. */
const WHOLE: Record<number, string[]> = {
    3: ["css", "obsidian"],
    11: ["terminal", "css", "base16", "alacritty", "gimp", "obsidian"],
    15: ["css"],
};

say("forms", FORMS.map(({ id, label, file }) => `${id}: ${label}: ${file}`));

const print = (text: string) => `${hashOf(text)}:${text.length}`;
for (const [at, theme] of LOOKS.entries()) {
    say("theme", theme);
    for (const isDark of [false, true]) {
        const seen = seenOf(theme, isDark);
        say(`write ${isDark}`, FORMS.map((form) => print(form.write(theme, seen, isDark))).join(" "));
        const known = FORMS.map((form) => print(form.write(theme, seen, isDark, seenOf(theme, !isDark))));
        say(`known ${isDark}`, known.join(" "));
    }
    // The whole of what is written, for the themes that have the most to say.
    const wanted = theme === HARBOR ? FORMS.map((form) => form.id) : (WHOLE[at] ?? []);
    for (const form of FORMS.filter((form) => wanted.includes(form.id))) {
        const isDark = theme === NIGHT;
        const other = theme === HARBOR ? seenOf(theme, !isDark) : undefined;
        say(`whole ${isDark} ${theme === HARBOR} ${form.id}`, [form.write(theme, seenOf(theme, isDark), isDark, other)]);
    }
}

const NAMES: [name: string, author?: string][] = [
    ['Two "lines" \\\n*/ of # \u65e5\u672c', "Ada: 'one'"],
    [""],
    ["   ", "  "],
    ["\u0000a\u001fb\u007fc\u0085d\u009fe", "x\u2028y\u2029z"],
    ["\ufeffName\u00a0\u3000", "\t Ada \r\n Lovelace "],
    ["a\u200bb\u00adc", "\u180e"],
    ["*/*/ **/ /*", "*/"],
    ["Tab\tTab", "a\u000bb\u000cc"],
    ["\u1680\u2000\u200a\u202f\u205f"],
    ["e\u0301 \u{1f600}", "\u{1f600}"],
    ["\u0001\u0002", "\u0003"],
    ["a\n\n\nb  c\u0085\u0085d", "<b>&amp;</b>"],
    ["\u00a0\u00a0x\u00a0\u00a0y", "by"],
    ["Glint", ""],
    ["\u2028", "\u2029"],
    ["\u200b", "\u2060"],
];
for (const [name, author] of NAMES) {
    const theme: Theme = { ...plain(name), ...(author === undefined ? {} : { author }) };
    const written = Object.fromEntries(FORMS.map((form) => [form.id, form.write(theme, seenOf(theme, false), false)]));
    say("named", theme, [
        JSON.parse(written.terminal).name,
        JSON.parse(written.vscode).name,
        JSON.parse(written.vscode).author ?? null,
        written.css.split("\n")[0],
        written.base16.split("\n").slice(1, 3),
        written.alacritty.split("\n")[0],
        written.gimp.split("\n").slice(1, 4),
        written.obsidian.split("\n")[0],
        JSON.parse(written.tokens).$description,
        FORMS.map((form) => print(written[form.id])),
    ]);
}

/** A theme with a light or dark ground of any color, and signs of any color at all. */
function anyTheme(seed: number, isDark: boolean): Theme {
    const { between } = dice(seed);
    const ground = (l: number) => colorOf({ l, c: between(0, 0.05), h: between(0, 360) });
    const signs = SIGNS.map((key) => [key, colorOf({ l: between(0, 1), c: between(0, 0.3), h: between(0, 360) })]);
    const l = isDark ? between(0.1, 0.25) : between(0.9, 1);
    const colors = { window: `${ground(l)} to ${ground(l)} at 90`, sheet: ground(l), ...Object.fromEntries(signs) };
    return withColors(plain("Any"), isDark, colors);
}

for (let seed = 1; seed <= 60; seed += 1) {
    const isDark = seed % 2 > 0;
    const any = anyTheme(seed, isDark);
    const loud = withColors(any, isDark, { selection: seenOf(any, isDark).text });
    const all = FORMS.map((form) => print(form.write(any, seenOf(any, isDark), isDark)));
    const code = FORMS[1].write(loud, seenOf(loud, isDark), isDark);
    say(`seed ${seed}`, `${hashOf(JSON.stringify(any))} ${all.join(" ")} ${print(code)}`);
}
