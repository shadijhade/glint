// The looks that the garden and the mixing are tried on. `deno run … garden_looks.ts` prints each on a line: its key, a
// tab, and the theme as JSON. The other scripts of the garden take them from here.

import { armsOf } from "studio/making/arms.ts";
import { themeOf } from "studio/making/arms/window.ts";
import { dice } from "studio/making/chance.ts";
import { colorOf } from "studio/making/color.ts";
import { themeAt } from "studio/making/hour.ts";
import { OPTIONS } from "studio/making/options.ts";
import {
    FILLS,
    plain,
    SIGNS,
    type Theme,
    withColors,
    withStyle,
} from "studio/making/theme.ts";
import { THEMES } from "./effects_themes.ts";

/** As JSON in the letters of English alone, so that no editor takes a sign in it for the end of a line. */
export const plainly = (value: unknown): string =>
    JSON.stringify(value).replace(/[^\x20-\x7e]/g, (sign) => `\\u${sign.charCodeAt(0).toString(16).padStart(4, "0")}`);

/** `theme` as it comes out of a file: a key without a value isn't there. */
const read = (theme: Theme): Theme => JSON.parse(JSON.stringify(theme));

const drawn = (color: string): string =>
    `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'><path fill='${color}' d='M0 9h40v9z'/></svg>`;

/** As in test/garden.test.ts. */
const BAY: Theme = {
    ...plain("Bay"),
    font: "Corbel",
    style: {
        light: { window: "#d7e8ef to #f6efe2 at 120", sheet: "#fbfdff", text: "#17293b", accent: "#1f6fa8" },
        dark: { window: "#0d1c2b", sheet: "#12263a", text: "#e6f0f7", accent: "#7cc4ee", quiet: "#9fb4c4" },
        scene: "sea",
        corners: "round",
        icons: "glass",
        emblem: "own:boat",
        stickers: [{ draw: "own:boat", at: "bottom-end", x: 20, y: 6, size: 60 }],
        drawings: { boat: drawn("#1f6fa8") },
    },
};
const EMBER: Theme = {
    ...plain("Ember"),
    mode: "dark",
    headFont: "Georgia",
    style: {
        dark: {
            window: "#1d1116",
            sheet: "#26171c",
            text: "#f7e9e4",
            accent: "#ff5c7a to #ffb347 at 90",
            pink: "#ff7fa0",
        },
        scene: "own",
        corners: "square",
        icons: "line",
        bar: "bottom",
        drawings: { scene: drawn("#3a1a22") },
    },
};
const DEN: Theme = {
    ...plain("Den"),
    mode: "light",
    style: {
        light: { window: "#241a12", sheet: "#f6eddc", text: "#2a1f16", accent: "#2f6b4a", red: "#a83a2a" },
        pattern: "waves",
        sheet: "islands",
    },
};

/** As in test/mix.test.ts: two that have a boat each, and one of them shows it on its folders too. */
const SHIP: Theme = {
    ...plain("Ship"),
    font: "Corbel",
    style: {
        light: { window: "#d7e8ef to #f6efe2 at 120", sheet: "#fbfdff", text: "#17293b", accent: "#1f6fa8" },
        dark: { window: "#0d1c2b", sheet: "#12263a", text: "#e6f0f7", accent: "#7cc4ee", quiet: "#9fb4c4" },
        corners: "round",
        emblem: "own:boat",
        folderSign: "own:boat",
        drawings: { boat: drawn("#1f6fa8") },
    },
};
const RAFT: Theme = {
    ...plain("Raft"),
    mode: "dark",
    headFont: "Georgia",
    style: {
        dark: { window: "#1d1116", sheet: "#26171c", text: "#f7e9e4", accent: "#ff5c7a to #ffb347 at 90" },
        scene: "own",
        corners: "square",
        rows: "ruled",
        emblem: "own:boat",
        drawings: { boat: drawn("#ff5c7a"), scene: drawn("#3a1a22") },
    },
};

const SCENE =
    "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'><mask id='fade'><path fill='#ffffff' d='M0 0h40v20z'/>" +
    "</mask><g mask='url(#fade)'><path fill='#b9d9e6' d='M0 9h40v9z'/><path fill='#fff' d='M3 3h4v4z'/><path fill='#7a5' " +
    "d='M1 1h1'/><path fill='@accent' d='M9 9h3v3z'/></g></svg>";

/** All kinds of drawings, and signs that show some of them. Two signs show the same one, and one drawing nobody shows. */
const PORT: Theme = {
    ...plain("Port"),
    author: "Ada",
    about: "Ships in the evening",
    tags: ["sea", "evening"],
    font: "Candara",
    headFont: "Impact",
    codeFont: "Consolas",
    textWeight: "semibold",
    stripes: true,
    backdrop: "solid",
    style: {
        stickers: [
            { draw: "own:gull", at: "top-end", x: 4, y: 6, size: 40, on: "head" },
            { draw: "cat", at: "bottom", size: 30 },
            { draw: "own:boat", on: "sidebar", isFlipped: true },
            { on: "top" },
        ],
        drawings: {
            head: drawn("#22405c"),
            "head-dark": drawn("#101d2c"),
            boat: drawn("#b8562b"),
            scene: SCENE,
            "pattern-dark": drawn("#334455"),
            "folder-music": drawn("#b48f3c"),
            gull: drawn("#9aa7b4"),
            left: drawn("#c0ffee"),
            "boat-2": drawn("#118844"),
        },
        dark: {
            glow: "#ffcc66 to #99bb33",
            scene: "own",
            window: "#0c1420 to #1a1030 at 200",
            sheet: "#141c2a",
            head: "#24405a",
            toolbar: "#5a2440",
            text: "#e8edf5",
            accent: "#ffb454",
            weather: "stars",
        },
        light: {
            window: "#f3e9dc",
            sheet: "#fffaf2",
            title: "#7a3b2e",
            text: "#2b1d12",
            accent: "#a8431f",
            folder: "#d99a3a",
            patternColor: "#c9a27a",
            line: "#e0cdb4",
        },
        headCover: "scene",
        headWeight: "thin",
        headAlign: "center",
        head: "large",
        glowFrom: "own",
        emblem: "own:boat",
        folderSign: "own:folder-music",
        pattern: "own",
        patternStrength: 80,
        barHides: ["new", "disk"],
        tabs: "folder",
        backdropFx: "aurora",
        emitters: [{ draw: "own:gull", on: "head" }],
        moods: { music: { headDrawing: "own:head-music" } },
    },
};

/** The same names as in the last one, for other drawings. */
const DOCK: Theme = {
    ...plain("Dock"),
    mode: "light",
    headFont: "Arial Black",
    stripes: false,
    style: {
        emblem: "own:boat-2",
        folderSign: "own:boat",
        barHides: ["disk"],
        drawings: { "boat-2": drawn("#445566"), boat: drawn("#665544"), gull: drawn("#101010"), "scene-light": SCENE },
        stickers: [{ draw: "own:boat", size: 12 }, { draw: "own:gull" }],
        headWeight: "heavy",
        sheet: "open",
        rows: "ruled",
        lines: "none",
        depth: "none",
        scene: "own",
        light: { window: "#e8f0e0", sheet: "#fdfff8", accent: "#4c7a1f to #1f7a5c at 45", weather: "leaves" },
        dark: { window: "#20301a", accent: "#a6e060" },
    },
};

/** Grounds with no color at all, for the light alone. */
const GRAY: Theme = {
    ...plain("Gray"),
    mode: "light",
    style: { light: { window: "#e6e6e6", sheet: "#fafafa", text: "#202020", accent: "#5a5a5a" }, head: "small" },
};

/** All signs of one color, and the files on the window itself. */
const TERMINAL: Theme = {
    ...plain("Terminal"),
    mode: "dark",
    font: "Consolas",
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
        film: "scan",
        glowFrom: "accent",
        icons: "line",
        corners: "square",
        lines: "clear",
        depth: "none",
        weather: "code",
        seeThrough: 10,
    },
};

/** Cards as dark as the wood of a shelf, and a paper as strong as a poster. */
const SHELF: Theme = {
    ...plain("Shelf"),
    style: {
        light: { window: "#8a6a4a", sheet: "#ffd23f", card: "#5a3d28", text: "#241509", accent: "#7a2e1f", head: "#3a2416" },
        dark: { window: "#efe2cf", sheet: "#2a1c12", card: "#c9a27a", text: "#f4e6d4", accent: "#ffb45c", glow: "#b7d94a" },
        rows: "cards",
        tiles: "polaroid",
        film: "vignette",
        headCover: "scene",
        glowFrom: "own",
        barShape: "flat",
        barFill: "accent",
        corners: "slight",
        tabs: "folder",
        sheet: "open",
        headChips: false,
        headPicture: false,
        glowShape: "whole",
        glowStrength: 0,
    },
};

/** Options that Glint doesn't know, and texts where numbers are. */
const ODD: Theme = {
    ...plain("Odd"),
    mode: "system",
    headFont: "",
    style: {
        corners: "nope",
        glowStrength: "90",
        seeThrough: 100,
        patternStrength: "30",
        pattern: "dots",
        scene: "clouds",
        sceneStrength: "",
        head: "Poster",
        headAlign: "center",
        light: { accent: "#ff0000", sheet: "#ffffff", glow: "#00ff00" },
        dark: {},
        drawings: {},
    },
};

/** Text that is large, and all bars elsewhere. */
const POSTER: Theme = {
    ...plain("Poster"),
    mode: "light",
    font: "Bahnschrift",
    headFont: "Impact",
    style: {
        light: { window: "#ffe600", sheet: "#fffbe0", text: "#000000", accent: "#ff2e63", head: "#111111", title: "#ff2e63" },
        icons: "block",
        tones: "two",
        strokes: "thick",
        marks: "solid",
        corners: "square",
        lines: "bold",
        depth: "hard",
        head: "poster",
        headCase: "upper",
        headWeight: "thin",
        headAlign: "start",
        headPicture: false,
        headBand: false,
        tabs: "top",
        bar: "top",
        sidebar: "end",
        address: "pill",
        density: "roomy",
        motion: "springy",
        pattern: "dots",
        patternStrength: 60,
    },
};

/** A glow of olive over a warm night, once as the theme's own and once as its accent. */
const OLIVE: Theme = {
    ...plain("Olive"),
    mode: "dark",
    style: {
        dark: { window: "#2a1a10 to #1a1020", sheet: "#33221a", text: "#f0e6d8", accent: "#9aa51e", glow: "#a8b820 to #77aa33 at 90" },
        glowFrom: "own",
        glowShape: "lamp",
        scene: "forest",
        cornerRows: "full",
        cornerSheet: "square",
    },
};
const MOSS: Theme = {
    ...withStyle(OLIVE, { glowFrom: "accent", scene: undefined, pattern: "leaves" }),
    name: "Moss",
    mode: undefined,
};

/**
 * A theme of any colors at all on one side or on both, with some of what a style can say. The tests in Rust make the
 * same ones: everything here is thrown one after another.
 */
export function anyTheme(seed: number): Theme {
    const throws = dice(`any ${seed}`);
    const does = (chance: number) => throws.does(chance);
    const color = () => {
        const l = throws.between(0, 1);
        const c = throws.between(0, 0.25);
        return colorOf({ l, c, h: throws.between(0, 360) });
    };
    const ground = () => {
        const from = color();
        return does(0.4) ? `${from} to ${color()} at ${throws.whole(0, 359)}` : from;
    };
    let theme = plain(`Any ${seed}`);
    for (const isDark of [false, true]) {
        if (!does(0.75)) continue;
        const colors: Record<string, string> = {};
        for (const key of FILLS) if (does(0.35)) colors[key] = ground();
        for (const key of ["sheet", "card", "text", "quiet", "folder", ...SIGNS]) if (does(0.3)) colors[key] = color();
        theme = withColors(theme, isDark, colors);
    }
    const style: Record<string, unknown> = {};
    for (const [key, { of, isLevel }] of Object.entries(OPTIONS)) {
        if (!does(0.4)) continue;
        if (isLevel) style[key] = throws.whole(0, 100);
        else style[key] = of ? throws.one(of) : does(0.5);
    }
    const drawings: Record<string, string> = {};
    for (const name of ["scene", "scene-dark", "pattern", "head", "head-light", "folder", "file-pdf", "place-home", "star", "moon"]) {
        if (does(0.3)) drawings[name] = drawn(color());
    }
    const signs = ["cat", "fox", ...Object.keys(drawings).map((name) => `own:${name}`)];
    if (does(0.3)) style.emblem = throws.one(signs);
    if (does(0.3)) style.folderSign = throws.one(signs);
    const stickers = signs.filter(() => does(0.25)).map((draw) => ({ draw, at: "bottom-end", size: throws.whole(10, 90) }));
    if (stickers.length > 0) style.stickers = stickers;
    if (Object.keys(drawings).length > 0) style.drawings = drawings;
    const made: Record<string, unknown> = { ...withStyle(theme, style) };
    const fonts = ["Impact", "Georgia", "Segoe UI Black", "Consolas", "Corbel"];
    if (does(0.4)) made.font = throws.one(fonts);
    if (does(0.4)) made.headFont = throws.one(fonts);
    if (does(0.6)) made.mode = throws.one(["light", "dark"]);
    if (does(0.2)) made.stripes = true;
    return read(made as Theme);
}

const ALL: Readonly<Record<string, Theme>> = {
    unnamed: plain(),
    bay: BAY,
    ember: EMBER,
    den: DEN,
    ship: SHIP,
    raft: RAFT,
    port: PORT,
    dock: DOCK,
    gray: GRAY,
    terminal: TERMINAL,
    shelf: SHELF,
    odd: ODD,
    poster: POSTER,
    olive: OLIVE,
    moss: MOSS,
    ...Object.fromEntries(THEMES.map((theme) => [theme.name.toLowerCase(), theme])),
    morning: themeAt({ hour: 7.25, month: 3 }, 11),
    noon: themeAt({ hour: 12.5, month: 0 }, 4),
    evening: themeAt({ hour: 20.75, month: 6 }, 8),
    late: themeAt({ hour: 2, month: 10 }, 2),
    arms: themeOf(armsOf("Zo\u00eb M\u00fcller"), "Zo\u00eb"),
    house: themeOf(armsOf("house 7", 3), "House"),
    any1: anyTheme(1),
    any2: anyTheme(2),
    any3: anyTheme(3),
    any4: anyTheme(4),
};

/** All looks by their keys. */
export const LOOKS: Readonly<Record<string, Theme>> = Object.fromEntries(
    Object.entries(ALL).map(([key, theme]) => [key, read(theme)]),
);

/** The look that is called by this key: one of those above, or `any:` and the seed of one with any colors. */
export const lookBy = (key: string): Theme => LOOKS[key] ?? anyTheme(Number(key.slice(4)));

if (import.meta.main) for (const [key, theme] of Object.entries(LOOKS)) console.log(`${key}\t${plainly(theme)}`);
