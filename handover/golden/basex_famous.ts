// What famous.ts makes, line by line: a tag, a tab, and what was made. A "famous" line has one palette, a "theme" line
// sets the theme that the lines after it are about, an "in" line has it whole in the colors of a palette, a "print" line
// a fingerprint of that and its length, and a "words" line the palette that words name.

import { hashOf } from "studio/making/chance.ts";
import { FAMOUS, famousIn, inFamous } from "studio/making/famous.ts";
import { plain, type Theme, withColors, withStyle } from "studio/making/theme.ts";

/** As JSON in the letters of English alone, so that no editor takes a sign in it for the end of a line. */
const plainly = (value: unknown) =>
    JSON.stringify(value).replace(/[^\x20-\x7e]/g, (sign) => `\\u${sign.charCodeAt(0).toString(16).padStart(4, "0")}`);

const say = (...parts: string[]) => console.log(parts.join("\t"));

for (const [at, { name, light, dark }] of FAMOUS.entries()) say(`famous ${at}`, plainly({ name, light, dark }));

const SVG = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'>";
const MASK = "<mask id='fade'><path fill='#ffffff' d='M0 0h40v20z'/></mask>";
const SEA = "<path fill='#b9d9e6' d='M0 9h40v9z'/>";
const CLOUD = "<path fill='#fff' d='M3 3h4v4z'/>";
const BOAT = "<path fill='@accent' d='M9 9h3v3z'/>";
const SCENE = `${SVG}${MASK}<g mask='url(#fade)'>${SEA}${CLOUD}${BOAT}</g></svg>`;
const STARS = `${SVG}<path fill='#0b1020' d='M0 0h40v20z'/><path fill='#fdf6c8' d='M5 5h1v1z'/><path stroke='@text' d='M9 2h2'/></svg>`;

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
            selection: "#0b6aa8",
            scene: "sea",
        },
        dark: {
            window: "#0d1822 to #2a1c2e at 120",
            sheet: "#121e2a",
            text: "#9aa3ad",
            toolbar: "#1f6f9f",
            glow: "#ff8a5c",
            scene: "city",
            weatherColor: "#aaccee",
        },
        weather: "rain",
        head: "large",
        stickers: [{ draw: "anchor", color: "#0b6aa8" }],
    },
};
const NIGHT: Theme = {
    ...plain("Night"),
    mode: "dark",
    font: "Georgia",
    style: {
        dark: { window: "#0b1020 to #1a1033 at 160", sheet: "#101528", text: "#e8ecff", accent: "#7aa2ff", pattern: "dots" },
        scene: "own",
        weather: "stars",
        emblem: "moon",
        drawings: { scene: STARS, "scene-dark": STARS },
    },
};
const BOTH = withColors(withColors(withStyle(plain("Both"), { scene: "peaks" }), false, { accent: "#aa3300" }), true, {
    sheet: "#202020",
});
const SYSTEM: Theme = { ...BAY, name: "System", mode: "system" };
const LATE: Theme = { name: "Late", ...EMBER, glint: "theme", version: 1, mode: "dark" };

/** The themes, and the palettes that each is written whole in. The others have a fingerprint. */
const THEMES: [Theme, number[]][] = [
    [plain(), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]],
    [BAY, [0, 3, 6]],
    [EMBER, [1]],
    [DEN, [5]],
    [HARBOR, [4, 10]],
    [NIGHT, [1, 9]],
    [BOTH, [11]],
    [SYSTEM, []],
    [LATE, [2]],
];
for (const [theme, whole] of THEMES) {
    say("theme", plainly(theme));
    for (const [at, colors] of FAMOUS.entries()) {
        const made = JSON.stringify(inFamous(theme, colors));
        if (whole.includes(at)) say(`in ${at}`, plainly(JSON.parse(made)));
        else say(`print ${at}`, `${hashOf(made)} ${made.length}`);
    }
}

const WORDS = [
    "a harbor in nord", "Rose-Pine, with rain", "Nordsee", "", "NORD", " nord ", "nord", "Nord.", "(nord)", "nord's", "nord_",
    "nord\u00b2", "\u00b2dracula", "Dracula2", "dracula 2", "tokyo  night", "Tokyo-Night", "tokyonight", "T\u014dky\u014d Night",
    "tokyo\tnight", "tokyo\u00a0night", "tokyo\u2014night", "tokyo night owl", "night owl in tokyo", "the night owl of tokyo night",
    "ayu nord", "nord ayu", "Ayurveda", "ayu", "AYU!", "Rose\u0301 Pine", "ros\u00e9 pine", "ROS\u00c9 PINE", "ROSE\u0301 PINE",
    "rose\u0300 pine", "rose pine", "rosepine", "ros\u00e9-pine", "Gruvbox_light", "gruvbox\u0301", "gruvbox\u0663", "gruvbox dark",
    "\uff4b\uff41\uff4e\uff41\uff47\uff41\uff57\uff41", "kanagawa\u3005", "Kanagawa wave", "\u00f1ord", "n\u0303ord", "\u0144ord",
    "one dark", "onedark", "ONE\tDARK", "one\u00a0dark", "one\u2014dark", "one_dark", "1dark", "one dark pro", "someone dark",
    "one darker", "solarized!", "Solarized Light", "ever forest", "everforest2", "everforest", "catppuccin's", "Catppuccin Mocha",
    "\u0130stanbul nord", "NORD\u0307", "\u01c5racula", "\u039d\u039f\u03a1\u0394", "dracula\u200d", "dra\u00adcula",
    "\uff2e\uff2f\uff32\uff24", "\u24ddord", "dracula\ud83e\udddb", "\ud83e\udddbdracula\ud83e\udddb", "night\nowl", "Night  Owl",
    "night-owl", "nightowl", "a y u", "ay\u00fc", "ayu\u0308", "\u00c5yu", "k\u0430nagawa", "tokyo night, nord and dracula",
    "dracula, then nord", "  ", ", ", "\u0301", "\u00df nord", "NORD\u017f", "\u017folarized", "\u212aanagawa", "kanagawa\u00aa",
];
for (const words of WORDS) say("words", plainly([words]), plainly([famousIn(words)?.name ?? null]));
