// The themes that the posters are compared with, each as a line of JSON: first those that each have something odd, then
// a few that people made, then those that chance made of all that can be chosen. The other scripts take them from here.

import { type Dice, dice } from "studio/making/chance.ts";
import { colorOf } from "studio/making/color.ts";
import { OPTIONS } from "studio/making/options.ts";
import {
    FILLS,
    plain,
    PLAIN,
    type Theme,
    withColors,
    withStyle,
} from "studio/making/theme.ts";

/** As JSON in the letters of English alone, so that no editor takes a sign in it for the end of a line. */
export const plainly = (value: unknown): string =>
    JSON.stringify(value).replace(/[^\x20-\x7e]/g, (sign) => `\\u${sign.charCodeAt(0).toString(16).padStart(4, "0")}`);

/** Drawings that are as they should be, and such as nobody should make. */
export const DRAWINGS: Readonly<Record<string, string>> = {
    plain: "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'><path fill='@accent' d='M0 0h40v20z'/></svg>",
    dressed:
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1600 1000\" fill=\"@line\" stroke='@quiet-40' opacity='.9' width='9'>" +
        "<defs><linearGradient id='sky' x1='0' y1='0' x2='0' y2='1'><stop offset='0' stop-color='@window'/>" +
        "<stop offset='1' stop-color='@accent-60'/></linearGradient><mask id='fade'><rect width='1600' height='1000' fill='url(#sky)'/></mask></defs>" +
        "<g mask='url(#fade)'><circle cx='800' cy='500' r='300' fill='@second'/><use href='#sky' x='4'/></g></svg>",
    marked:
        "<svg viewBox='0 0 48 48'><rect x='4' y='4' width='40' height='40' rx='6' fill='@color'/>" +
        "<rect id='mark' x='12' y='13.5' width='20' height='20' fill='@light'/><path id='marked' d='M1 1' fill='@dark-30'/></svg>",
    bare: "<svg viewBox='0,0,64,32'><rect id=\"mark\"/><rect id='mark' width='x'/><g id='mark'></g></svg>",
    spaced:
        "\n <!-- a <b> c --> <svg\n  viewBox = '9 9 9 9' viewBox=\" -4, -4  ,  96   24 \"\n fill = '@green' stroke-width='2'\n>" +
        "<g  opacity = '.5' ><path d = 'M0 0 h 9'\t/></g ><circle r='3'\n/></svg >",
    called:
        "<svg viewBox='0 0 24 24'><symbol id='a-b_c' viewBox='0 0 4 4'><path d='M0 0h4'/></symbol>" +
        "<use xlink:href='#a-b_c'/><use href='https://a.b/c#d'/><use href=''/><use href='#'/>" +
        "<g clip-path='url(#a-b_c)'/><g clip-path='url(#)'/><g clip-path=' url(#a)'/><g fill='url(a.svg#b)'/>" +
        "<g fill='url(#a) #fff'/><g mask=\"url('#a')\"/><g fill='@url(#a)'/></svg>",
    loud:
        "<svg viewBox='0 0 48 48' onload='go()'><script>go(\"<path d='M9 9'/>\")</script><style>path{fill:red}</style>" +
        "<PATH d='M0 0'/><Path d='M1 1'/><lineargradient id='x'/><linearGradient id='x'/><foreignObject><p>words</p></foreignObject>" +
        "<image href='https://a.b/c.png'/><text x='1'>hi</text><circle style='x:y' r='9' class='a' fill='&amp;'/><rect fill='a<b' x='1'/>" +
        "<rect fill='a>b' x='2'/><rect fill='a\"b' x='3'/><rect fill=\"a'b\" x='4'/></svg>",
    broken:
        "<svg viewBox='0 0 48 48'><path d='M0 0h9'<rect x='1'/><g fill='red'><path d=M0 x='1'/><path d='M2 2' hidden/>" +
        "<circle r='4'/ ><circle r='5'//><a.b/><g:h/><path\u00a0d='M3 3'/><path d='M4 4'/>",
    colors:
        "<svg viewBox='0 0 48 48' fill='@' stroke='@accent-'><g fill='@accent'/><g fill='@second'/><g fill='@color'/>" +
        "<g fill='@light'/><g fill='@dark'/><g fill='@sheet'/><g fill='@nobody'/><g fill='@line-40'/><g fill='@text-0'/>" +
        "<g fill='@red-100'/><g fill='@blue-250'/><g fill='@teal-7.5-9'/><g fill='@second-50'/><g fill='@window-20'/>" +
        "<g fill='@accent-20'/><g fill='-@accent'/><stop stop-color='@glow'/><g d='@pink'/></svg>",
    noBox: "<svg width='20' height='20'><circle cx='10' cy='10' r='9' fill='#123456'/></svg>",
    oddBox: "<svg viewBox='0 0'><path d='M0 0'/></svg>",
    noNumbers: "<svg viewBox='a b c d'><path d='M0 0'/><g viewBox='1 2 30 40'/></svg>",
    onlyBlank: "<svg viewBox='  '><path d='M0 0'/></svg>",
    commas: "<svg viewBox=',0 0,300 100,'><path d='M0 0'/></svg>",
    below: "<svg viewBox='0 0 -20 10'><path d='M0 0'/></svg>",
    words: "no drawing at all",
    empty: "",
    unclosed: "<svg viewBox='0 0 30 60' fill='red' <path d='M0 0h9'/>",
    svgs: "<svgx fill='red' viewBox='0 0 12 9'><path d='M0 0h9'/></svgx>",
    letters: "<svg viewBox='0 0 9 9'><g id='\u00e4\u00f6' fill='\u00fcber'/><path id='\u6771' d='M0 0'/><use href='#\u6771'/><g \u00e4='1' x='2'/></svg>",
    twice: "<svg viewBox='0 0 48 48' fill='red' fill='blue'><rect id='a' id='mark' x='1' x='2' width='12' width='36'/></svg>",
};

/** Names of themes: short and long ones, and such in all kinds of letters. */
export const NAMES: readonly string[] = [
    "Tide",
    "The Long Way Home Through The Snow",
    "Donaudampfschifffahrtsgesellschaft",
    "<b>&\"'",
    "\u0642\u0635\u0631 \u0627\u0644\u0646\u0647\u0627\u0631",
    "\u58a8\u97f5",
    "\u6771\u4eac\u306e\u591c\u666f\u3068\u96e8",
    "\uc11c\uc6b8\uc758 \ubc24",
    "\u{1f335} Mesa",
    "\u{1f469}\u200d\u{1f469}\u200d\u{1f467} Family",
    "\u00c5ngstr\u00f6m \u00c9lan",
    "na\u00efve caf\u00e9",
    "aeon",
    "\u01c5ungla",
    "\u05e9\u05dc\u05d5\u05dd \u05e2\u05d5\u05dc\u05dd",
    "\u03a9 mega",
    "\u0130stanbul",
    "stra\u00dfe",
    "\u03a3\u038a\u03a3\u03a5\u03a6\u039f\u03a3",
    "Zoe\u0308 Mu\u0308ller",
    "x",
    "   spaced   out  ",
    "A\tB\nC",
    "\u0967\u0968\u0969 \u0939\u093f\u0928\u094d\u0926\u0940",
    "\u0e44\u0e17\u0e22",
    "\u0401\u043b\u043a\u0430",
    "\u0646\u0635 mixed \u6f22\u5b57 text",
    "W".repeat(60),
    "Jumpy quilts, gypsy joy",
    "\u6f22 \u5b57 \u3042",
    "",
    "One two three four five six seven eight nine ten",
    "E\u0301e",
    "Quay",
    "\u00a9 1984",
    "\ufeffGhost\u200b\u00ad!",
    "\ufb01ne",
    "\u{1d400}\u{1d401}",
];

const ABOUTS: readonly string[] = [
    "",
    "A harbor in the morning, and at night.",
    "Warm paper, brown ink and one red pencil. For long letters, short days and everything that has to be read twice before anybody answers it, whatever the weather is like outside and whoever asks.",
    "https://example.com/a/very/long/address/that/goes/on/and/on/without/any/blank/at/all/until/it/ends;",
    "\u0647\u062f\u0648\u0621 \u0627\u0644\u0644\u064a\u0644 \u0641\u0648\u0642 \u0627\u0644\u0645\u062f\u064a\u0646\u0629 \u0627\u0644\u0642\u062f\u064a\u0645\u0629\u060c \u0648\u0636\u0648\u0621 \u062e\u0627\u0641\u062a \u0639\u0644\u0649 \u0627\u0644\u0645\u0627\u0621.",
    "\u53e4\u3044\u6c60\u3084\u86d9\u98db\u3073\u8fbc\u3080\u6c34\u306e\u97f3\u3002\u9759\u304b\u306a\u591c\u306b\u3001\u6708\u304c\u6c60\u306b\u6620\u308b\u3002\u53e4\u3044\u6c60\u3084\u86d9\u98db\u3073\u8fbc\u3080\u6c34\u306e\u97f3\u3002",
    "  two   words \n and a line  ",
    "Ends with a lot of dots . . . , ; : and then it has to go on until there is no more room for any of it, so that what is left out begins right after a comma, or after a colon: here, there, and once more, so that the last line of all is one that is cut.",
];

const FONTS: readonly (string | undefined)[] = [
    undefined,
    "Segoe UI",
    "Segoe UI Black",
    "Segoe UI Variable Display",
    "Sitka Banner",
    "Georgia",
    "Consolas",
    "JetBrainsMonoNL Nerd Font",
    "Crimes Times Six",
    "Gabriola",
    "Segoe Script",
    "Brush Script MT",
    "Arial Black",
    "Arialist",
    "Impact",
    "O'Brien \"Quoted\" <Font> & Co\\",
    "",
    "Font ",
    "Courier New",
    "Lucida Handwriting",
    "Bahnschrift",
];

/** Colors for one side of a theme: some keys of all, some of them with a way from one color to another. */
function colorsOf({ between, does }: Dice, isDark: boolean, often: number): Record<string, string> {
    const color = (from: number, to: number, most: number) =>
        colorOf({ l: between(from, to), c: between(0, most), h: between(0, 360) });
    const of = (key: string): string => {
        if (key === "window" || key === "sheet") return isDark ? color(0.08, 0.36, 0.08) : color(0.8, 1, 0.08);
        if (key === "text") return isDark ? color(0.8, 1, 0.05) : color(0.1, 0.4, 0.05);
        return color(0, 1, 0.3);
    };
    const fill = (key: string): string => {
        if (!(FILLS as readonly string[]).includes(key) || does(0.6)) return of(key);
        return `${of(key)} to ${of(key)}${does(0.5) ? ` at ${Math.round(between(-90, 400))}` : ""}`;
    };
    const keys = [...FILLS, ...PLAIN].filter(() => does(often));
    return Object.fromEntries(keys.map((key) => [key, fill(key)]));
}

const LAYERS = ["window", "sidebar", "files", "head", "breakout", "top", undefined, "preview"];
const PLACES = ["top-start", "top", "top-end", "start", "center", "end", "bottom-start", "bottom", "bottom-end", undefined];
const COLORS = ["accent", "text", "quiet", "#12ab9F", "folder", "nobody", undefined, "window"];

/** What is stuck on a window. */
function stickerOf({ between, does, one, whole }: Dice, names: readonly string[]): Record<string, unknown> {
    const draw = one<string | undefined>([
        `own:${one(names)}`,
        `own:${one(names)}`,
        "own:cat",
        `words:${one(NAMES)}`,
        "art:anchor",
        "own:",
        "own:missing",
        "own",
        undefined,
    ]);
    const all: Record<string, unknown> = { draw, on: one(LAYERS), at: one(PLACES), color: one(COLORS) };
    if (does(0.6)) all.x = whole(-40, 90);
    // No longer than people write them: Rust's JSON reads the last digit of a long fraction differently.
    if (does(0.6)) all.y = does(0.1) ? null : Math.round(between(-40, 90) * 1000) / 1000;
    if (does(0.7)) all.size = does(0.1) ? "64" : whole(12, 260);
    if (does(0.5)) all.turn = one<unknown>([0, 9, -12.345, "30", 360]);
    if (does(0.3)) all.flip = does(0.8);
    if (does(0.4)) all.strength = one<unknown>([100, 40, 33.3, 0, null, 7]);
    if (does(0.3)) all.room = one([0, 300, 700, 4000]);
    if (does(0.4)) all.keepsClear = does(0.8);
    return all;
}

/** A theme that chance makes of all that can be chosen. */
export function thrown(seed: number): Theme {
    const throws = dice(seed);
    const { does, one, whole } = throws;
    const style: Record<string, unknown> = {};
    for (const [key, { of, usual }] of Object.entries(OPTIONS)) {
        if (does(0.35)) continue;
        if (of) style[key] = one(of);
        else if (typeof usual === "number") style[key] = does(0.1) ? String(whole(0, 100)) : one([0, 100, whole(1, 99)]);
        else if (typeof usual === "boolean") style[key] = does(0.5);
    }
    // What has a drawing of its own is chosen more often than chance would.
    const names = Object.keys(DRAWINGS);
    const drawings: Record<string, string> = {};
    for (const name of [
        "scene", "pattern", "folder", "file", "file-image", "file-code", "place", "place-home", "place-settings", "head", "cat",
    ]) {
        if (does(0.75)) continue;
        drawings[name] = DRAWINGS[one(names)];
        if (does(0.2)) drawings[`${name}-${one(["dark", "light"])}`] = DRAWINGS[one(names)];
    }
    if (drawings.scene !== undefined && does(0.8)) style.scene = "own";
    if (drawings.pattern !== undefined && does(0.8)) style.pattern = "own";
    if (drawings.head !== undefined && does(0.8)) style.headCover = "scene";
    if (does(0.3)) style.emblem = one(["own:cat", "own:folder", "own:", "own:a b", "own:missing", DRAWINGS.plain, ` ${DRAWINGS.marked}`, "cat", "words:x"]);
    if (does(0.5)) style.stickers = Array.from({ length: whole(1, 5) }, () => stickerOf(throws, Object.keys(drawings).concat("cat")));
    if (Object.keys(drawings).length > 0) style.drawings = drawings;
    const often = one([0, 0.3, 0.7, 1]);
    for (const isDark of [false, true]) {
        if (does(0.15)) continue;
        const side: Record<string, unknown> = colorsOf(throws, isDark, often);
        if (does(0.15)) side.scene = one(["none", "sea", "city", "own", "planets"]);
        if (does(0.15)) side.pattern = one(["none", "dots", "own", "checks"]);
        style[isDark ? "dark" : "light"] = side;
    }
    const theme: Record<string, unknown> = { ...plain(one(NAMES)), style };
    if (does(0.7)) theme.about = one(ABOUTS);
    if (does(0.5)) theme.font = one(FONTS);
    if (does(0.5)) theme.headFont = one(FONTS);
    if (does(0.4)) theme.stripes = does(0.7);
    return JSON.parse(JSON.stringify(theme));
}

const all = (name: string) => ["scene", "pattern", "folder", "file", "place", "head", "cat"].map((key) => [key, DRAWINGS[name]]);

const ODD: readonly Theme[] = [
    plain("Tide"),
    plain(""),
    { ...plain("No style"), style: {} },
    withColors(plain("Tide"), true, { window: "#04141f to #102a40 at 90", accent: "#30c0d0" }),
    // Colors that no side has, that both have, and that are the same as Glint's.
    withColors(withColors(plain("Twins"), false, { window: "#102030", accent: "#ff8800" }), true, { window: "#102030", accent: "#ff8800" }),
    withColors(plain("Named"), false, { window: "#f1eef4", sheet: "#ffffff", accent: "#db2777 to #db2777" }),
    // A name in the colors of the accent, and one that can't be.
    withColors(plain("Both ways"), false, { window: "#ffffff", accent: "#c01060 to #1040c0 at 45", folder: "#ffcc00" }),
    withColors(plain("Too pale"), false, { window: "#ffffff to #000000", accent: "#808080 to #909090", sheet: "#ffffff" }),
    withColors(plain("Yellow"), false, { window: "#fffbe6", accent: "#ffd400", folder: "#ffe680" }),
    ...Object.keys(DRAWINGS).map((name) =>
        withStyle(withColors(plain(`All ${name}`), false, { accent: "#aa1155 to #2277cc", glow: "#113355 to #774411" }), {
            drawings: Object.fromEntries(all(name)),
            stickers: ["window", "head", "files", "top", "sidebar", "breakout"].map((on) => ({ draw: "own:cat", on, turn: 9 })),
            emblem: "own:cat",
            headCover: "scene",
            pattern: "own",
            scene: "own",
        })),
    // Options that nobody knows, and such as aren't what they should be.
    withStyle(plain("Odd options"), {
        corners: "odd", lines: "odd", depth: "odd", sheet: "odd", tabs: "odd", bar: "odd", barShape: "odd", barFill: "odd",
        barAlign: "odd", marks: "odd", tabMarks: "odd", rows: "odd", icons: "odd", tones: "odd", density: "odd", sidebar: "odd",
        address: "odd", buttons: "odd", film: "odd", glass: "odd", scene: "odd", pattern: "odd", headAlign: "odd", headCase: "odd",
        headWeight: "odd", headCover: "odd", cornerRows: "odd", stickers: [], emblem: "odd",
    }),
    withStyle(plain("Levels in words"), {
        pattern: "grid", patternStrength: "80", sceneStrength: " 30 ", scene: "own", drawings: { scene: DRAWINGS.plain },
        stripes: true, headPicture: 0, headChips: "", headBand: "yes",
    }),
    withStyle(plain("Below none"), { pattern: "dots", patternStrength: -20, scene: "own", sceneStrength: 0, drawings: { scene: DRAWINGS.dressed } }),
    withStyle(plain("Nothing on it"), { scene: null, pattern: null, light: { scene: null }, drawings: null, stickers: null }),
    // A head that leaves the files less room than there is, with two rows of tabs over it.
    withStyle(plain("Poster"), {
        head: "poster", headAlign: "center", headPicture: true, tabs: "title", bar: "top", barShape: "strip", density: "roomy",
    }),
    withStyle(plain("Poster"), { head: "poster", headAlign: "center", headPicture: true, tabs: "title", sheet: "islands", rows: "cards" }),
    withStyle(plain("Poster"), { head: "poster", headAlign: "center", headPicture: true, tabs: "top", sheet: "open", bar: "bottom", density: "compact" }),
    // Tabs in the title bar of a window that is all of glass, where no tab goes on into what is under it.
    ...["joined", "card", "islands", "open"].map((sheet, at) =>
        withStyle(plain(`Glass ${sheet}`), {
            tabs: "title", glass: "all", sheet, bar: at % 2 ? "top" : "bottom", barShape: "strip", sidebar: at > 1 ? "end" : "start", tabMarks: "line",
        })),
    // No color that is apart from the window, the files and the words.
    withColors(plain("All alike"), false, { window: "#ffffff", sheet: "#ffffff", accent: "#fefefe", folder: "#ffffff" }),
    withColors(plain("Nearly black"), true, { window: "#000000", sheet: "#050505", accent: "#0a0a0a to #101010", folder: "#0d0d0d", red: "#ff0000" }),
];

const MADE = ["less", "capuccian-flat", "hairline", "metro", "void", "obsidian", "grid-system", "broadsheet", "workshop-1923", "loud"];
const HOME = Deno.env.get("GLINT_THEMES") ?? "";

/** How many of them there are of each kind. */
export const COUNTS = { odd: ODD.length, made: MADE.length, thrown: 100 };

export const THEMES: readonly Theme[] = [
    ...ODD.map((theme) => JSON.parse(JSON.stringify(theme))),
    ...MADE.map((name) => JSON.parse(Deno.readTextFileSync(`${HOME}/${name}.json`))),
    ...Array.from({ length: COUNTS.thrown }, (_, seed) => thrown(seed + 1)),
];

/** What of a sticker is a number, which some of the themes write as words. */
const NUMBERS = ["x", "y", "size", "turn", "strength", "room"];

/** A sticker with numbers for numbers, and without what is null: that is nothing to Glint. */
const stuck = (one: Record<string, unknown>) => {
    const said = Object.entries(one).filter(([, value]) => value !== null);
    return Object.fromEntries(said.map(([key, value]) => [key, NUMBERS.includes(key) ? Number(value) : value]));
};

/** A theme that says all as Glint reads it, with the usual weight in place of one that nobody knows. */
export const asRead = (theme: Theme): Theme => {
    const style = Object.entries(theme.style ?? {}).filter(([key, said]) => key !== "headWeight" || said !== "odd");
    const read = style.map(([key, said]) => [
        key,
        key === "stickers" && Array.isArray(said) ? said.map(stuck) : said,
    ]);
    return { ...theme, style: Object.fromEntries(read) };
};
if (import.meta.main) for (const theme of THEMES) console.log(plainly(theme));
