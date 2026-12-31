// Walks through the whole studio as chance has it: it presses buttons, moves what can be moved, fills in fields, drops
// files and lets time pass. After each step it prints what was done, and what stands for all that there is then: the
// look of the window, the page, and what lies around that.
//
//     deno … walk.ts [first] [count] [steps]
//
// With WALK_OUT=<folder> it also writes there what there is after each step, one file for each.

import { AsyncResource } from "node:async_hooks";
import { startGlint } from "glint/test";
import { Refused } from "sdk/talk.js";
import { type Dice, dice, hashOf } from "studio/making/chance.ts";
import { isAlikeIn, PARTS, textOfLook } from "studio/making/theme.ts";
import { callsFor, filled, spotted } from "./agent_deeds.ts";
import { asRead, DRAWINGS, NAMES, plainly, THEMES } from "./poster_themes.ts";

// deno-lint-ignore-file no-explicit-any
type Any = any;

const BEGAN = 1_700_000_000_000;
const PLUGIN = `${Deno.env.get("GLINT_PLUGINS")}/plugins/theme-studio`;

// ---- A clock that stands still, and seeds that count up ----

let clock = BEGAN;
let timers: { readonly at: number; readonly number: number; readonly does: () => void }[] = [];
let last = 0;
const RealDate = Date;

/** A moment in a zone of its own, so that the hour is the same on every PC. */
class StillDate extends RealDate {
    constructor(...args: Any[]) {
        if (args.length) super(...(args as [number]));
        else super(clock);
    }
    static override now() {
        return clock;
    }
    override getHours() {
        return this.getUTCHours();
    }
    override getMinutes() {
        return this.getUTCMinutes();
    }
    override getMonth() {
        return this.getUTCMonth();
    }
}
const world = globalThis as Any;
world.Date = StillDate;
performance.now = () => clock - BEGAN;
world.setTimeout = (does: () => void, wait = 0) => {
    last += 1;
    // What goes on later is still for the page for which it was begun.
    timers.push({ at: clock + Math.max(0, wait), number: last, does: AsyncResource.bind(does) });
    return last;
};
world.clearTimeout = (number?: number) => {
    timers = timers.filter((timer) => timer.number !== number);
};
let seeds = 0;
Math.random = () => seeds++ / 2 ** 32;

/** Waits until all has gone on that can: nothing in the studio waits for anything else than this and the timers. */
async function settle(): Promise<void> {
    for (let round = 0; round < 24; round += 1) {
        await new Promise<void>((ends) => {
            const { port1, port2 } = new MessageChannel();
            port1.onmessage = () => {
                port1.close();
                port2.close();
                ends();
            };
            port2.postMessage(null);
        });
        await new Promise<void>((ends) => setImmediate(ends));
    }
}

async function pass(milliseconds: number): Promise<void> {
    await settle();
    const end = clock + milliseconds;
    for (;;) {
        const due = timers.filter(({ at }) => at <= end).sort((one, other) => one.at - other.at || one.number - other.number);
        if (!due.length) break;
        clock = Math.max(clock, due[0].at);
        timers = timers.filter((timer) => timer !== due[0]);
        due[0].does();
        await settle();
    }
    clock = end;
}

// ---- What there is on the PC ----

/** The colors of the pictures: of the place, across and down, and how large the picture is. */
const PIXELS: Record<string, (x: number, y: number, width: number, height: number) => number[]> = {
    dusk: (x, y, width, height) => [
        Math.floor((230 * (height - y)) / height),
        Math.floor((120 * x) / width) + 40,
        Math.floor((200 * y) / height) + 30,
        255,
    ],
    flag: (_x, y, _width, height) => [[214, 40, 57, 255], [250, 250, 245, 255], [24, 74, 160, 255]][Math.floor((3 * y) / height)],
    spots: (x, y) => {
        const at = (Math.imul(x + 1, 374761393) ^ Math.imul(y + 1, 668265263)) >>> 0;
        return [at & 255, (at >>> 8) & 255, (at >>> 16) & 255, at % 7 ? 255 : 0];
    },
};

const pictureOf = (kind: string, width: number, height: number) => ({
    width,
    height,
    pixels: ({ width, height }: { width: number; height: number }) => {
        const bytes = new Uint8Array(width * height * 4);
        for (let y = 0; y < height; y += 1) {
            for (let x = 0; x < width; x += 1) bytes.set(PIXELS[kind](x, y, width, height), (y * width + x) * 4);
        }
        return bytes;
    },
});

const good = THEMES.flatMap((theme, at) => (plainly(asRead(theme)) === plainly(theme) ? [at] : []));
/** Whether Glint could have a theme with these stickers: "nobody" is no color of theirs, and 1.7.0 breaks at it. */
const isKnown = ({ style }: Any) => !(style?.stickers ?? []).some?.(({ color }: Any) => color === "nobody");
/** The themes that the window can have: some that people made, and some of chance. */
const WORN = good.filter((at) => at !== 31 && at !== 32 && at !== 33 && isKnown(THEMES[at]));

const TEXTS: Record<string, string> = {
    "C:\\Things\\Harbor.json": plainly(THEMES[WORN[40]]),
    "C:\\Things\\No theme.json": '{"glint": "theme", "name": ""}',
    "C:\\Things\\code.json":
        '{"name":"Night Shift","type":"dark","colors":{"editor.background":"#10141c","editor.foreground":"#d5dbe6","sideBar.background":"#0c0f16","focusBorder":"#5aa9ff","activityBarBadge.background":"#ff7a59","terminal.ansiRed":"#ff6b6b","terminal.ansiGreen":"#7bd88f","terminal.ansiYellow":"#ffd866","terminal.ansiBlue":"#5aa9ff"}}',
    "C:\\Things\\base16.yaml":
        'scheme: "Moss"\nauthor: "Nobody"\nbase00: "1d2319"\nbase01: "2a3224"\nbase02: "3b4632"\nbase03: "6d7a5f"\nbase04: "9aa78b"\nbase05: "d7dfc9"\nbase06: "e6ecdb"\nbase07: "f4f8ec"\nbase08: "d9644a"\nbase09: "d98f4a"\nbase0A: "d9c04a"\nbase0B: "8fbf5a"\nbase0C: "5abf9d"\nbase0D: "5a94bf"\nbase0E: "a56fbf"\nbase0F: "8f6a4a"\n',
    "C:\\Things\\colors.css": ":root { --one: #264653; --two: #2a9d8f; --three: rgb(233, 196, 106); --four: #f4a261; --five: #e76f51 }",
    "C:\\Things\\nothing.toml": "title = \"no colors at all\"\n",
    "C:\\Things\\plain.svg": DRAWINGS.plain,
    "C:\\Things\\marked.svg": DRAWINGS.marked,
    "C:\\Things\\loud.svg": DRAWINGS.loud,
    "C:\\Things\\broken.svg": DRAWINGS.broken,
    "C:\\Things\\words.svg": DRAWINGS.words,
    "C:\\Things\\torn.png": "no picture",
};
const PICTURES: Record<string, [kind: string, width: number, height: number]> = {
    "C:\\Things\\dusk.png": ["dusk", 640, 400],
    "C:\\Things\\flag.jpg": ["flag", 90, 60],
    "C:\\Things\\spots.png": ["spots", 32, 32],
    "C:\\Things\\tall.webp": ["dusk", 30, 200],
};
/** How large the drawings are that are pictures too. */
const SIZES: Record<string, [width: number, height: number]> = {
    "C:\\Things\\plain.svg": [40, 20],
    "C:\\Things\\marked.svg": [48, 48],
};
const FOLDER = "C:\\Out";
const PATHS = [...Object.keys(TEXTS), ...Object.keys(PICTURES)];

/** What the person writes, whatever is asked for. */
const WORDS = [
    "ocean at night",
    "a warm forest, calm",
    "Harbor",
    "",
    "corners",
    "rain",
    "zzz",
    "#ff8800 #203050, #e0e0e0",
    "K",
    "\u591c",
    "M\u00fcller & S\u00f6hne",
    "\u0645\u064a\u0646\u0627\u0621",
    DRAWINGS.plain,
    TEXTS["C:\\Things\\colors.css"],
    TEXTS["C:\\Things\\code.json"],
    "0123456789012345678901234567890123456789",
    ...NAMES.slice(0, 6),
];
const COLORS = ["#204060", "#e0b070", "#ffffff", "#000000", "#c01060", "#2a9d8f", "#777777"];

/** What Glint has to choose from: some of each kind. */
const OPTIONS = [
    { id: "corners", label: "Corners", section: "corners", sectionLabel: "Corners", of: [{ value: "round", label: "Round" }, { value: "square", label: "Square" }] },
    { id: "lines", label: "Lines", hint: "Between the parts", section: "corners", sectionLabel: "Corners", of: [{ value: "none", label: "None" }, { value: "hairline", label: "Hairline" }] },
    { id: "weather", label: "Weather", hint: "Rain or snow", section: "effects", sectionLabel: "Effects", of: [{ value: "rain", label: "Rain" }, { value: "snow", label: "Snow" }] },
    { id: "accent", label: "Accent", section: "colors", sectionLabel: "Colors" },
    { id: "sceneStrength", label: "How strong the scene is", section: "scene", sectionLabel: "Scene" },
];
const POINTS = [
    { label: "Tabs", options: ["tabs", "tabMarks", "titleSwitch", "title"] },
    { label: "Folders", options: ["folder", "icons", "folderIcon"] },
    { label: "Header", options: ["head", "headAlign", "headPicture", "headFont"] },
    { label: "Background", options: ["window", "scene", "pattern", "glass"] },
];

// ---- The person's agents ----

/** What an agent does that was asked for something, one after another. */
type Part = [what: "says" | "uses" | "rests" | "ends" | "fails", ...how: Any[]];

const OWN = { claude: "Claude Code", codex: "Codex" };
/** One that the person has connected. */
const OTHER = ["Kimi", "Codex"];
const SAYS = [
    "A quiet one.",
    "# Done\n\nIt is **warm** now, `style` and all.",
    "\u2026",
    "I look at it first.\n\n- one\n- two",
    "It takes long. ".repeat(300),
];

/** A tool that an agent uses, and what for. */
function useBy({ one, whole }: Dice): [tool: string, input: Any] {
    const [tool, input] = one(callsFor(whole(0, 200)).filter(([tool]) => !tool.startsWith("I ")));
    return [tool, input];
}

/** All that an agent does until it ends. */
function planBy(throws: Dice): Part[] {
    const { one, whole, does } = throws;
    const parts = Array.from({ length: whole(0, 7) }, (): Part => {
        if (does(0.25)) return ["says", one(SAYS)];
        return does(0.25) ? ["rests", one([50, 400, 2000])] : ["uses", ...useBy(throws)];
    });
    return [...parts, does(0.2) ? ["fails", "There is no account"] : ["ends", does(0.5) ? one(SAYS) : ""]];
}

// ---- What the person can do on a page ----

interface Deed {
    [what: string]: Any;
}

const flat = (blocks: Any[]): Any[] =>
    blocks.flatMap((block) => [block, ...(block.columns ?? []).flatMap((column: Any[]) => flat(column))]);
/** The id of some tiles without the number that those have which are others each time: it counts on from page to page. */
const named = (id: string) => id.replace(/^(second .*) \d+$/, "$1");
const fine = (number: number) => Math.round(number * 1000) / 1000;

/** All kinds of what can be done now, each with how often chance takes it, and what chance does then. */
function deedsOn(page: Any, throws: Dice, agents: Any): [number, () => Deed][] {
    const { one, whole, between, does } = throws;
    const each = flat(page.blocks);
    const kinds: [number, () => Deed][] = [
        [2, () => ({ pass: one([30, 300, 700, 1500]) })],
        [1, () => ({ wear: [one(WORN), does(0.5)] })],
        [0.3, () => ({ sight: !page.isInSight })],
    ];
    const tabs = each.find(({ tabs }) => tabs)?.tabs;
    if (tabs) {
        kinds.push([1.5, () => ({ tab: one<Any>(tabs.each).label })]);
        if (agents && tabs.open !== 0) kinds.push([2, () => ({ tab: tabs.each[0].label })]);
    }
    const buttons = each.flatMap(({ buttons }) => buttons ?? []);
    const pressed = buttons.filter(({ label, off }, at) => {
        return !off && buttons.findIndex((other) => other.label === label) === at;
    });
    if (pressed.length) kinds.push([8, () => ({ press: one<Any>(pressed).label })]);
    if (agents) {
        kinds.push([0.5, () => ({ pass: 400_000 })]);
        // They come more often than chance would have them.
        const own = pressed.filter(({ label }) => ["Your agent", "Make it", "Go on", "Say it"].includes(label));
        if (own.length) kinds.push([8, () => ({ press: one<Any>(own).label })]);
        if (Object.keys(agents.tools).length) {
            kinds.push([3, () => ({ use: [one(OTHER), ...useBy(throws)] })]);
            kinds.push([0.5, () => ({ here: [one(OTHER), does(0.5)] })]);
        }
    }
    const fields = each.flatMap(({ form }) => form ?? []).filter(({ off }) => !off);
    if (fields.length) kinds.push([7, () => ({ fill: valueFor(one<Any>(fields)) })]);
    const lists = each.flatMap(({ id, table, tiles }) => {
        const about = table ?? tiles;
        const count = (about?.rows ?? about?.each)?.length;
        return count ? [{ id, count, about }] : [];
    });
    const can = (what: string) => lists.filter(({ about }) => about[what]);
    const row = ({ id, count }: Any): [string, number] => [named(id), whole(0, count - 1)];
    if (can("pick").length) {
        kinds.push([6, () => {
            const list = one(can("pick"));
            const [id, number] = row(list);
            const isThere = list.about.pick === "many" && page.ticked[list.id].includes(number);
            return isThere ? { untick: [id, number] } : { tick: [id, number] };
        }]);
    }
    if (can("open").length) kinds.push([1, () => ({ open: row(one(can("open"))) })]);
    if (can("menu").length) {
        kinds.push([2, () => {
            const list = one(can("menu"));
            const [id, number] = row(list);
            const entries = list.about.menu.filter(({ without }: Any) => !without?.includes(number));
            return entries.length ? { choose: [one<Any>(entries).label, id, number] } : { pass: 30 };
        }]);
    }
    const moved = can("order").filter(({ count }) => count > 1);
    if (moved.length) {
        kinds.push([1, () => {
            const { id, count } = one(moved);
            const order = Array.from({ length: count }, (_, at) => at);
            const [taken] = order.splice(whole(0, count - 1), 1);
            order.splice(whole(0, count - 1), 0, taken);
            return { order: [named(id), order] };
        }]);
    }
    const pictures = each.flatMap(({ picture }) => picture ?? []);
    const first = (what: string) => pictures.find((picture) => picture[what]);
    const place = () => fine(between(0, 1));
    if (first("move")) {
        kinds.push([5, () => ({ move: [whole(0, first("move").handles.length - 1), place(), place()] })]);
    }
    if (first("drag")) kinds.push([3, () => ({ drag: [fine(between(-0.6, 0.6)), fine(between(-0.6, 0.6))] })]);
    if (first("draw")) {
        kinds.push([10, () => {
            const parts = Array.from({ length: does(0.3) ? 3 : 1 }, () => {
                return Array.from({ length: whole(1, 4) }, () => [place(), place()]);
            });
            return { draw: parts };
        }]);
    }
    const drops = each.flatMap(({ dropped }) => dropped ?? []);
    const isTaken = (path: string) => {
        const isOf = (type: string) => path.toLowerCase().endsWith(`.${type}`);
        return drops.some(({ types }) => !types?.length || types.some(isOf));
    };
    if (drops.length) {
        kinds.push([1.5, () => {
            const taken = PATHS.filter(isTaken);
            return { drop: does(0.8) ? [one(taken)] : [one(taken), one(PATHS)] };
        }]);
    }
    return kinds;

    /** What chance puts in the `field`. */
    function valueFor(field: Any): [string, Any] {
        const { id, kind, of, min = 0, max = 100, step = 1 } = field;
        switch (kind) {
            case "slider":
            case "number": {
                const value = one([min, max, min + Math.round(between(0, max - min) / step) * step].map(fine));
                // The wheel's own slider is moved by whoever moves it, and never to where it is.
                const isThere = id === "light" && value === page.fields.light;
                return [id, isThere ? (value > min ? value - 1 : value + 1) : value];
            }
            case "choice":
                return [id, one<Any>(of).value];
            case "switch":
                return [id, !page.fields[id]];
            case "color":
                return [id, one(COLORS)];
            default:
                return [id, one(WORDS)];
        }
    }
}

/** Has an agent use a tool. What that says goes to the end of `told`, whenever it comes. */
async function uses(told: Any[], call: (tool: string, input: Any) => Promise<Any>, tool: string, input: Any): Promise<void> {
    const at = told.push([tool]) - 1;
    try {
        const { text } = await call(tool, filled(input));
        told[at] = [tool, text.length < 200 ? text : printOf(text)];
    } catch (error) {
        if (failure(error) === "") throw error;
        told[at] = [tool, { fails: failure(error) }];
    }
}

/** Does what a deed says. */
async function doing(glint: Any, page: Any, deed: Deed, told: Any[]): Promise<void> {
    const list = (name: string) => page.list(Object.keys(page.ticked).find((id) => named(id) === name) ?? name);
    const [[what, how]] = Object.entries(deed);
    switch (what) {
        case "pass":
            return await pass(how);
        case "use":
            uses(told, (tool, input) => glint.agents.call(tool, input, { agent: how[0] }), how[1], how[2]).catch(() => {});
            return;
        case "here":
            return await glint.agents[how[1] ? "comes" : "goes"](how[0]);
        case "wear":
            return await glint.wear(structuredClone(THEMES[how[0]]), how[1]);
        case "sight":
            page.isInSight = how;
            return;
        case "tab":
        case "press":
            return await page[what](how);
        case "fill":
            return await page.fill(...how);
        case "tick":
        case "untick":
        case "open":
            return await list(how[0])[what](how[1]);
        case "choose":
            return await list(how[1]).choose(how[0], how[2]);
        case "order":
            return await list(how[0]).order(...how[1]);
        case "move":
        case "drag":
            return await page[what](...how);
        case "draw":
            for (const [at, line] of how.entries()) {
                await page.draw(line, { begins: at === 0, ends: at === how.length - 1 });
            }
            return;
        case "drop":
            return await page.drop(...how);
        default:
            throw new Error(what);
    }
}

// ---- What there is after a step ----

/** What a function on the page is called by. Those names are the kit's own. */
const CALLS = new Set(["press", "change", "open", "order", "changed", "drag", "pan", "zoom", "move", "draw", "relight"]);
const isCall = (key: string, value: unknown) => CALLS.has(key) && typeof value === "string";

/** The number of these bytes. */
function hashOfBytes(bytes: Uint8Array): number {
    let hash = 0x811c9dc5;
    for (const byte of bytes) hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
    return hash;
}

const isEmpty = (value: Any): boolean =>
    value && !Array.isArray(value) && Object.values(value).every((one) => one === undefined);

/** The `theme` as Glint has it, with its parts in one order: 1.7.0 keeps the place of an author that it takes away. */
function worn(theme: Any): Any {
    const { drawings, ...style } = theme.style ?? {};
    const all = isEmpty(drawings) ? { ...theme, style } : theme;
    return Object.fromEntries(Object.entries(all).sort(([one], [other]) => (one < other ? -1 : 1)));
}

/** What stands for a look, as the studio keeps it. */
const lookOf = (theme: Any): number => hashOf(textOfLook({ ...theme, mode: undefined }));

/** What stands for each look that there was, and for the same without a drawing that is nothing. */
const looks = new Map<number, number>();

/** What is kept, as if no drawing in it were nothing: how long each step is, and what stands for the last look. */
function kept(stored: Map<string, Any>): Any {
    const all = Object.fromEntries(stored);
    const each = all.steps?.each?.map(([id, length]: [number, number]) => {
        const { theme } = all[`step ${id}`] ?? {};
        return [id, theme ? length - JSON.stringify(theme).length + JSON.stringify(worn(theme)).length : length];
    });
    const look = looks.get(all.steps?.look) ?? all.steps?.look;
    return each ? { ...all, steps: { ...all.steps, each, look } } : all;
}

/** A text that is copied or shown. Glint writes a theme itself, in an order of its own. */
function read(text: string): Any {
    if (!text.startsWith("{")) return text;
    try {
        const theme = JSON.parse(text);
        return theme.glint === "theme" ? { theme } : text;
    } catch {
        return text;
    }
}

/** `value` as both studios would write it: without what isn't there, and with its keys in one order. */
function even(value: Any, pictures: Uint8Array): Any {
    // The time of day, a list of things and the name of the plugin are written as Glint writes them.
    if (typeof value === "string") {
        const theme = read(value);
        if (theme !== value) return even(theme, pictures);
        const text = value.replace(/\d{1,2}:\d\d(?:[ \u00a0\u202f][AP]M)?/g, "#time");
        return text.replaceAll(", and ", " and ").replaceAll("the-plugin", "theme-studio");
    }
    if (Array.isArray(value)) return value.map((one) => even(one, pictures));
    if (!value || typeof value !== "object") return value;
    const entries = Object.entries<Any>(value).flatMap(([key, one]): [string, Any][] => {
        if (one === undefined || one === null || one === false) return [];
        // Where a sign has no drawing, 1.7.0 can keep one that is nothing.
        if (key === "drawings" && isEmpty(one)) return [];
        // A picture is of a list and a menu is for all rows, unless something else is said.
        if (one === "list" || (Array.isArray(one) && !one.length && (key === "menu" || key === "without"))) return [];
        if (isCall(key, one)) return [[key, true]];
        // Nothing of a picture says what its look is called, and 1.7.0 calls the looks otherwise that it has shown.
        if (key === "look" && typeof one === "object") {
            const { name: _name, author: _author, about: _about, tags: _tags, ...look } = one;
            return [[key, even(look, pictures)]];
        }
        if (key === "bytes" && Array.isArray(one)) {
            const [at, length] = one;
            return [[key, [length, hashOfBytes(pictures.subarray(at, at + length))]]];
        }
        return [[key, even(one, pictures)]];
    });
    return Object.fromEntries(entries.sort(([one], [other]) => (one < other ? -1 : 1)));
}

/**
 * The entries of a menu that take a part of a look, each without the looks that have it as the window has it. Where a
 * sign has no drawing, 1.7.0 keeps one that is nothing, and then takes the look for another one.
 */
function entriesOf(menu: Any[], tiles: Any[], theme: Any): Any[] {
    const first = menu.findIndex(({ label }) => label.startsWith("Only its"));
    if (first < 0) return menu;
    const looks = tiles.map(({ picture }) => picture.look);
    return menu.map((entry, at) => {
        const part = PARTS[at - first];
        if (!part) return entry;
        return { ...entry, without: looks.flatMap((look, row) => (isAlikeIn(part, look, theme) ? [row] : [])) };
    });
}

/** What is on the page. The wheel is a picture and a slider here, and a surface of Glint's in the other studio. */
function onPage(page: Any, theme: Any): Any {
    const isWheel = ({ alt }: Any) => alt === "The colors of the look";
    const wheel = flat(page.blocks).some(({ picture }) => picture && isWheel(picture));
    const blocks = (all: Any[]): Any[] =>
        all.map((block) => {
            if (block.picture && isWheel(block.picture)) {
                return { wheel: block.picture.handles.map(({ across, down, label }: Any) => [across, down, label]) };
            }
            const { id, ...rest } = block;
            if (rest.columns) return { columns: rest.columns.map(blocks) };
            if (wheel && rest.form) return { form: rest.form.filter(({ id }: Any) => id !== "light") };
            if (rest.tiles?.menu) {
                rest.tiles = { ...rest.tiles, menu: entriesOf(rest.tiles.menu, rest.tiles.each, theme) };
            }
            return block.tiles || block.table ? { ...rest, id: named(id) } : rest;
        });
    const { light: _, ...fields } = page.fields;
    const held = wheel ? fields : page.fields;
    const ticked = Object.fromEntries(Object.entries(page.ticked).map(([id, numbers]) => [named(id), numbers]));
    return even({ title: page.title, blocks: blocks(page.blocks), held, ticked }, page.pictures);
}

/** What the studio has made of what lies around the page, and what the agents were `told`. */
function around(glint: Any, page: Any, told: Any[]): Any {
    const { theme, saved, exported, offered } = glint.look;
    looks.set(lookOf(theme), lookOf(worn(theme)));
    const files = glint.paths.filter((path: string) => !PATHS.includes(path)).sort();
    const written = files.map((path: string) => [path, hashOfBytes(glint.bytes(path))]);
    const { opened, revealed, copied, stored } = glint;
    return even(
        {
            saved,
            exported,
            offered,
            opened,
            revealed,
            copied,
            written,
            notices: page.notices,
            stored: kept(stored),
            asked: glint.agents.asked.map(({ agent, wish, goesOn }: Any) => [agent, wish, goesOn ?? ""]),
            told,
        },
        new Uint8Array(),
    );
}

const printOf = (value: unknown) => {
    const text = JSON.stringify(value);
    return [text.length, hashOf(text)];
};

/** Why something has failed, in the words of both studios. Nothing where it was stopped. */
const failure = (error: Any): string => {
    if (error.name === "AbortError") return "";
    if (error.message.includes("it is no picture")) return "It is no picture";
    if (error instanceof Refused || error.constructor === Error) return error.message;
    return `broken: ${error.message}`;
};

// ---- The walks ----

const plugin = (await import("studio/main.ts")).default;
const manifest = JSON.parse(Deno.readTextFileSync(`${PLUGIN}/plugin.json`));
const TABS = [null, "colors", "effects", "background", "shapes", "files", "bars", "stickers", "garden", "finish"];
const out = Deno.env.get("WALK_OUT");

async function walk(number: number, steps: number): Promise<void> {
    const throws = dice(`walk ${number}`);
    const { one, does } = throws;
    // So large that a name that is made of one has all its four signs: 1.7.0 loses one that would be a 0.
    const seed = 1_000_000 + number * 10_000;
    [clock, timers, seeds] = [BEGAN, [], seed];
    const tab = TABS[number % TABS.length];
    const [first, isDark] = [one(WORN), does(0.5)];
    const [saved, shared] = [1, 3].map((count) => Array.from({ length: count }, () => one(WORN)));
    const files = {
        ...TEXTS,
        ...Object.fromEntries(
            Object.entries(SIZES).map(([path, [width, height]]) => [path, { data: TEXTS[path], width, height }]),
        ),
        ...Object.fromEntries(Object.entries(PICTURES).map(([path, about]) => [path, pictureOf(...about)])),
        [FOLDER]: null,
    };
    // In every third walk there are agents, on the PC and elsewhere.
    const hasAgents = number % 3 === 1;
    let [plans, told]: [Part[][], Any[]] = [[], []];
    const standsIn = async function* (_wish: string, { call }: Any) {
        const plan = planBy(throws);
        plans.push(plan);
        for (const [what, ...how] of plan) {
            if (what === "says") yield { says: how[0] };
            else if (what === "rests") {
                await new Promise<void>((ends) => setTimeout(ends, how[0]));
                // It does nothing more where it was stopped meanwhile, and nobody hears this else.
                yield {};
            }
            else if (what === "uses") await uses(told, call, how[0], how[1]);
            else if (what === "ends") return how[0] || undefined;
            else throw new Error(how[0]);
        }
    };
    const themes = (all: number[]) => all.map((at, nth) => ({ ...structuredClone(THEMES[at]), name: `Theme ${nth + 1}` }));
    const glint: Any = await startGlint({
        plugin,
        manifest,
        files,
        picked: [...PATHS, FOLDER],
        stored: tab ? { tab } : {},
        agents: hasAgents
            ? Object.fromEntries(Object.entries(OWN).map(([id, name]) => [id, { name, does: standsIn }]))
            : {},
        encodes: (about: Any) => {
            const mark = about.as === "png" ? [0x89, 0x50, 0x4e, 0x47] : [0xff, 0xd8, 0xff];
            return new Uint8Array([...mark, ...new TextEncoder().encode(JSON.stringify(about))]);
        },
        look: {
            theme: structuredClone(THEMES[first]),
            isDark,
            saved: themes(saved),
            shared: themes(shared),
            wallpaper: ["#203040", "#c08040", "#e0e0e0"],
            options: OPTIONS,
        },
    });
    // What the person picks and points at is chosen when it is asked for, as only then it is known what.
    let [picks, points]: Any[][] = [[], []];
    const asked = glint.asked;
    let page: Any;
    glint.asked = (method: string, params: Any, more: Any) => {
        if (method === "folders.pick" || method === "files.pick") {
            page.acts();
            const isFolder = method === "folders.pick";
            const isOf = (path: string) => params.types.some((type: string) => path.toLowerCase().endsWith(`.${type}`));
            const those = isFolder ? [FOLDER] : PATHS.filter(isOf);
            const path = does(0.15) ? null : one(those);
            picks.push(path);
            if (!path) return { answer: null };
            const { name, size } = isFolder ? { name: "Out", size: 0 } : { ...glint.item(path) };
            const about = { path, name, isFolder, isLink: false, isHidden: false, isOnline: false };
            return { answer: { ...about, size: size ?? 0, modified: Date.UTC(2026, 0, 1) } };
        }
        if (method === "look.point") {
            page.acts();
            const point = does(0.15) ? null : one(POINTS);
            points.push(point);
            return { answer: point };
        }
        // Glint knows how large a drawing is too.
        if (method.startsWith("picture.") && params.picture?.bytes && !params.picture.width) {
            const [at, length] = params.picture.bytes;
            const text = new TextDecoder().decode(more.bytes.subarray(at, at + length));
            const [, view = ""] = /viewBox="([^"]*)"/.exec(text) ?? [];
            const [, , width, height] = view.split(/\s+/);
            if (height) {
                const picture = { ...params.picture, width: Math.floor(Number(width)), height: Math.floor(Number(height)) };
                if (method !== "picture.pixels") return asked.call(glint, method, { ...params, picture }, more);
                const { answer } = asked.call(glint, "picture.size", { ...params, picture }, more) as Any;
                const { data } = spotted(text, answer.width, answer.height);
                return { answer: { width: answer.width, height: answer.height }, bytes: data };
            }
        }
        if (method === "look.read") {
            try {
                JSON.parse(params.text);
            } catch {
                throw new Error("That is no JSON");
            }
        }
        return asked.call(glint, method, params, more);
    };
    let step = 0;
    const tells = (tag: string, deed: Any, said: string) => {
        const all = { theme: worn(glint.look.theme), isDark: glint.look.isDark, page: page.isOpen ? onPage(page, glint.look.theme) : null, around: around(glint, page, told), said };
        const made = [printOf(all.theme), all.isDark, printOf(all.page), printOf(all.around), said];
        console.log([tag, plainly(deed), plainly(made)].join("\t"));
        if (out) Deno.writeTextFileSync(`${out}/${number}-${step}.json`, JSON.stringify({ deed, ...all }, undefined, 1));
        step += 1;
    };
    const command = number % 7 === 3 ? one(Object.keys(PICTURES)) : null;
    page = command ? glint.begin("picture", command) : glint.begin("studio");
    let said = "";
    page.done.catch((error: Any) => (said = failure(error)));
    // What 1.7.0 breaks at is no measure for what comes after it.
    const isBroken = () => said.startsWith("broken:");
    await settle();
    if (isBroken()) return;
    tells("walk", { number, first, isDark, tab, saved, shared, command, seeds: seed, agents: hasAgents }, said);
    for (let nth = 0; nth < steps && page.isOpen; nth += 1) {
        const kinds = deedsOn(page, throws, hasAgents && glint.agents);
        let at = throws.next() * kinds.reduce((sum, [often]) => sum + often, 0);
        const [, make] = kinds.find(([often]) => (at -= often) < 0) ?? kinds[0];
        const deed = make();
        [picks, points, plans] = [[], [], []];
        said = "";
        let goes = true;
        const done = doing(glint, page, deed, told).then(() => (goes = false), (error) => {
            goes = false;
            said = failure(error);
        });
        if (deed.pass === undefined) await settle();
        else await done;
        if (isBroken()) return;
        if (goes) {
            // It goes on until the person stops it, as a day that goes by.
            tells("goes", { ...deed, picks, points, plans }, said);
            await pass(90);
            tells("on", { pass: 90 }, said);
            page.stop();
            await pass(90);
            if (goes) throw new Error(`It never ends: ${plainly(deed)}`);
            tells("stop", {}, said);
        } else {
            tells("step", { ...deed, picks, points, plans }, said);
        }
    }
    // Nobody hears what a tool still says once the page is gone.
    const before = [...told];
    if (page.isOpen) await page.close();
    await settle();
    for (const [at, one] of before.entries()) if (one.length === 1) told[at] = one;
    tells("end", {}, "");
}

const [first = 0, count = 40, steps = 50] = Deno.args.map(Number);
for (const [path, text] of Object.entries(TEXTS)) console.log(["text", plainly(path), plainly(text)].join("\t"));
for (const [path, about] of Object.entries(PICTURES)) console.log(["picture", plainly(path), plainly(about)].join("\t"));
for (const [path, size] of Object.entries(SIZES)) console.log(["size", plainly(path), plainly(size)].join("\t"));
console.log(["options", "[]", plainly(OPTIONS)].join("\t"));
for (let number = first; number < first + count; number += 1) await walk(number, steps);
Deno.exit(0);
