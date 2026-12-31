// What modes.ts makes, line by line: a tag, a tab, and what was made. A "theme" line sets the theme that the lines
// after it are about, and a "drawing" line the drawing.

import { dice, hashOf } from "studio/making/chance.ts";
import { colorOf, mixed, readable } from "studio/making/color.ts";
import {
    glowing,
    legible,
    nearness,
    onWheel,
    otherSide,
    printed,
    redrawn,
    repainted,
    sidesOf,
    swapped,
    underFiles,
    wholeOf,
    withScene,
} from "studio/making/modes.ts";
import {
    type Palette,
    paletteOf,
    plain,
    SIGNS,
    type Theme,
    withColors,
} from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";

/** As JSON in the letters of English alone, so that no editor takes a sign in it for the end of a line. */
const plainly = (value: unknown) =>
    JSON.stringify(value).replace(/[^\x20-\x7e]/g, (sign) => `\\u${sign.charCodeAt(0).toString(16).padStart(4, "0")}`);

const say = (tag: string, made: unknown) => console.log(`${tag}\t${typeof made === "string" ? made : plainly(made)}`);

const SVG = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'>";
const MASK = "<mask id='fade'><path fill='#ffffff' d='M0 0h40v20z'/></mask>";
const SEA = "<path fill='#b9d9e6' d='M0 9h40v9z'/>";
const CLOUD = "<path fill='#fff' d='M3 3h4v4z'/>";
const BOAT = "<path fill='@accent' d='M9 9h3v3z'/>";
const SCENE = `${SVG}${MASK}<g mask='url(#fade)'>${SEA}${CLOUD}${BOAT}</g></svg>`;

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
    style: {
        light: {
            window: "#dbe7f1 to #f7e6d6 at 120",
            sidebar: "#12283a to #1d1a33",
            text: "#14202c",
            accent: "#0b6aa8 to #8a3f9c at 90",
            selection: "#cfe3f3",
        },
        dark: { window: "#0d1822 to #2a1c2e at 120", sheet: "#121e2a", text: "#9aa3ad", toolbar: "#1f6f9f" },
    },
};
const NIGHT_SCENE =
    `${SVG}<defs><linearGradient id="fall" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffffff"/>` +
    `<stop offset="1" stop-color="#000"/></linearGradient><radialGradient id='sun'><stop stop-color='#FFD27A'/>` +
    `<stop offset='1' stop-color='#ff7a3c'/></radialGradient><linearGradient id="bare"/></defs>` +
    `<MASK id="veil"><rect fill="url(#fall)" width="40" height="20"/></MASK>` +
    `<rect fill="#0b1026" width="40" height="20"/><circle fill="url(#sun)" cx="30" cy="6" r="4"/>` +
    `<g mask="url(#veil)"><path fill="#1c2b4a" d="M0 12h40v8z"/><path stroke="#9fb4d8" fill="#ABC" d="M2 2h3"/></g></svg>`;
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
        drawings: { scene: NIGHT_SCENE, "folder-music": `${SVG}<path fill='#ff8ad1' d='M1 1h2'/></svg>` },
    },
};
const TERMINAL: Theme = {
    ...plain("Terminal"),
    mode: "dark",
    style: {
        dark: {
            window: "#001100",
            sheet: "#001a00",
            text: "#33ff66",
            accent: "#66ff88",
            folder: "#55ee77",
            red: "#44dd66",
            orange: "#55ee66",
            yellow: "#66ff66",
            green: "#33ff66",
            teal: "#44ee77",
            blue: "#22dd55",
            purple: "#55ff77",
            pink: "#66ee88",
        },
        sheet: "open",
    },
};
const PAPER: Theme = {
    ...plain("Paper"),
    mode: "light",
    style: {
        light: {
            sheet: "#fffdf5",
            text: "#000000",
            accent: "#e8b400",
            folder: "#c98a00",
            yellow: "#e8d000",
            orange: "#e87a00",
            green: "#7ab800",
            head: "#ffffff",
            toolbar: "#f0e9d2",
            card: "#fff3c4",
            glow: "#ffe08a",
            selection: "#ffe9a8",
            quiet: "#6b6453",
            line: "#d9d2bd",
            pattern: "dots",
            scene: "own",
        },
        dark: { pattern: "lines" },
        weather: "rain",
        sheet: "open",
        drawings: { "scene-light": `${SVG}<path fill='#fff3c4' d='M0 0h9'/><path fill='#8a7a3c' d='M0 9h9'/></svg>` },
    },
};
const FLAT: Theme = {
    ...plain("Flat"),
    mode: "light",
    style: {
        light: {
            window: "#808080",
            sheet: "#808080",
            text: "#808080",
            quiet: "#808080",
            line: "#7f8081",
            patternColor: "#808080",
            weatherColor: "#818080",
            accent: "#808080",
        },
    },
};
const ODD: Theme = {
    ...plain("Odd"),
    style: {
        light: { window: "", sheet: "#fafafa", text: "", panel: "#fafafa", title: "#fafafa", scene: "own", weather: 0 },
        dark: { window: "#202020 to #303030", accent: "#808080 to #909090 at 30", scene: null, pattern: "" },
        scene: null,
        drawings: { scene: `${SVG}<path fill='#123456'/></svg>`, "scene-dark": "" },
    },
};
const TWO: Theme = { ...BAY, style: { ...BAY.style, drawings: { scene: SCENE, "scene-dark": `${SVG}${CLOUD}</svg>` } } };
const PLAIN: Theme = plain("Plain");
const TIDE: Theme = withColors(
    withColors(plain("Tide"), false, BAY.style.light),
    true,
    EMBER.style.dark,
);

const LOOKS = [PLAIN, BAY, EMBER, DEN, HARBOR, NIGHT, TERMINAL, PAPER, FLAT, ODD, TWO, TIDE];

const PAINT: Palette = { text: "#101010", window: "#fefefe to #eeeeee at 30", glow: "#ff00ff", scene: "none" };

for (const theme of LOOKS) {
    say("theme", theme);
    say("sides", sidesOf(theme));
    say("under", underFiles(theme));
    for (const isDarkSide of [false, true]) {
        say(`whole ${isDarkSide}`, wholeOf(paletteOf(theme, isDarkSide), isDarkSide));
        say(`legible ${isDarkSide}`, legible(theme, isDarkSide));
        say(`other ${isDarkSide}`, otherSide(theme, isDarkSide, seenOf(theme, isDarkSide)));
        say(`repainted ${isDarkSide}`, repainted(theme, isDarkSide, PAINT));
        for (const good of [false, true]) {
            for (const window of ["#101014", "#f4f1ea", "#203040 to #f0f0f0 at 20"]) {
                const made = JSON.stringify(withScene(theme, isDarkSide, good, window));
                say(`scene ${isDarkSide} ${good} ${window}`, `${hashOf(made)} ${made.length}`);
            }
        }
    }
    say("swapped", swapped(theme));
}

for (const h of [-400, -30, 0, 14.5, 29.999, 52, 60, 77, 90, 118, 180, 251.25, 359.9, 360, 725.5]) {
    const all = [nearness(h, 52, 25), nearness(h, 90, 55), onWheel([1, 2, 4], h), glowing(h), printed(h)];
    say(`wheel ${h}`, all.map(String).join(" "));
}

const DRAWINGS = [
    NIGHT_SCENE,
    SCENE,
    `${SVG}<path id='abc' fill='#abc' stroke='#AABBCC'/><use href='#abc' fill='url(#abc)'/></svg>`,
    "#abc #abcd #abcde #abcdef #abcdefa #12g #123_ #1234567 x#fff. (#fff) HREF=\"#fff\" href= #fff href=\n#eee href=\u2028#ddd " +
        "href=\u{1f600}#ccc hrefs='#bbb' é#aaa (\n#999 #FfF #fFf <0> <1> <01> <22> <x> <3",
    "<mask>one #111</mask><masks>#222</mask><MASK a>#333</Mask> <mask b>#444 <linearGradient id='x'>#555</linearGradient>" +
        "</mask><mask c fill='url(#y)'/> </mask><linearGradient id=\"y\">#666</lineargradient><radialGradient xid='y' " +
        "id='z'>#777</radialGradient><linearGradient>>#888</linearGradient><radialGradient id='y'/>#999</radialGradient>" +
        "<linearGradient data-id='y' id='q'>#aaa</linearGradient><mask d fill='url(#undefined)'>#bbb</mask>" +
        "<linearGradient nothing>#ccc</linearGradient><linearGradients id='y'>#ddd</linearGradients><0> <5> <9>",
    "<mask>#111</mask><mask>#111</mask>#111<mask>#111",
    "",
];
for (const drawing of DRAWINGS) {
    say("drawing", [drawing]);
    const heard: string[] = [];
    const made = redrawn({ one: drawing, two: `${drawing}#abc` }, (color) => {
        heard.push(color);
        return mixed(color, "#ff0000", 0.5);
    });
    say("redrawn", { made, heard });
}

function anySide(seed: number, isDarkSide: boolean): Palette {
    const { between, does } = dice(seed);
    const any = (least: number, most: number, c = 0.25) =>
        colorOf({ l: between(least, most), c: between(0, c), h: between(0, 360) });
    const ground = () => (isDarkSide ? any(0.1, 0.32, 0.09) : any(0.86, 1, 0.09));
    const sheet = ground();
    const others = ["accent", "folder", ...SIGNS].filter(() => does(0.7)).map((key) => [key, any(0.3, 0.9)]);
    const window = does(0.5) ? `${ground()} to ${ground()} at 90` : ground();
    return { window, sheet, text: readable(any(0, 1, 0.05), [sheet], 7), ...Object.fromEntries(others) };
}

for (let seed = 1; seed <= 200; seed += 1) {
    const isDarkSide = seed % 2 === 0;
    const any = { ...withColors(plain("Any"), isDarkSide, anySide(seed, isDarkSide)), mode: isDarkSide ? "dark" : "light" };
    const other = JSON.stringify(otherSide(any, isDarkSide, seenOf(any, isDarkSide)));
    const two = withColors(withColors(plain("Two"), false, anySide(seed, false)), true, anySide(seed + 1000, true));
    const turned = JSON.stringify(swapped(two));
    say(`seed ${seed}`, `${hashOf(other)} ${other.length} ${hashOf(turned)} ${turned.length} ${hashOf(JSON.stringify(swapped(any)))}`);
}
