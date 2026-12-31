// What an agent hears of its tools, what it sees, and what becomes of the look: whole talks, call by call, with what the
// person does meanwhile. "all" as an argument has all themes go through it.

import { type Desk, type Look, type Reply, type Shown, toolsFor } from "studio/making/agent.ts";
import type { Pixels } from "studio/making/agent/desk.ts";
import { RAILWAY } from "studio/making/agent/guide/railway.ts";
import { STATION } from "studio/making/agent/guide/station.ts";
import { dice, hashOf } from "studio/making/chance.ts";
import { MAKERS } from "studio/making/drawn/index.ts";
import { EFFECTS } from "studio/making/effects.ts";
import { added, begun, type History, hereIn, withHere, wentTo } from "studio/making/history.ts";
import { isSame, plain, type Theme, withColors } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";
import { asRead, plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown): void =>
    console.log([tag, plainly(asked), plainly(made)].join("\t"));

const isAll = process.argv.includes("all");
const printOf = (text: string): unknown => (text.length < 200 ? text : [text.length, hashOf(text)]);
const sidesOf = (theme: Theme) => ({ light: seenOf(theme, false), dark: seenOf(theme, true) });

class Hands {
    theme: Theme;
    isDark: boolean;
    sides;
    history: History;
    constructor(theme: Theme, isDark: boolean) {
        [this.theme, this.isDark, this.sides] = [theme, isDark, sidesOf(theme)];
        this.history = begun({ theme, isDark, label: "As it was", at: 0 });
    }
    catchUp = () => Promise.resolve();
    change(label: string, make: (theme: Theme) => Theme, { isDark = this.isDark } = {}): Promise<void> {
        this.#wear(make(this.theme), isDark);
        const here = hereIn(this.history);
        if (!isSame(here.theme, this.theme) || here.isDark !== isDark)
            this.history = added(this.history, { theme: this.theme, isDark, label, at: 0 });
        return Promise.resolve();
    }
    turn(isDark: boolean): Promise<void> {
        this.#wear(this.theme, isDark);
        this.history = withHere(this.history, { isDark });
        return Promise.resolve();
    }
    call(words: Partial<Theme>): void {
        this.theme = { ...this.theme, ...words };
        this.history = withHere(this.history, { theme: this.theme });
    }
    goTo(id: number): Promise<void> {
        this.history = wentTo(this.history, id);
        const { theme, isDark } = hereIn(this.history);
        this.#wear(theme, isDark);
        return Promise.resolve();
    }
    #wear(theme: Theme, isDark: boolean): void {
        [this.theme, this.isDark, this.sides] = [theme, isDark, sidesOf(theme)];
    }
}

/** A picture of nothing but stripes and spots by chance, the same for the same drawing. */
function spotted(svg: string): Pixels {
    const [width, height] = [520, 330];
    const data = new Uint8Array(width * height * 4);
    const { whole } = dice(hashOf(svg));
    const paint = (left: number, top: number, right: number, foot: number, color: number[]) => {
        for (let y = top; y < Math.min(foot, height); y += 1)
            for (let x = left; x < Math.min(right, width); x += 1) data.set(color, (y * width + x) * 4);
    };
    const color = () => [whole(0, 255), whole(0, 255), whole(0, 255), 255];
    paint(0, 0, width, height, color());
    for (let nth = 0; nth < 60; nth += 1) {
        const [x, y] = [whole(0, width), whole(0, height)];
        paint(x, y, x + whole(4, 90), y + whole(4, 40), color());
    }
    return { data, width, height };
}

const MOON = "<svg viewBox='0 0 48 48'><circle cx='24' cy='24' r='20' fill='@accent'/></svg>";
const RED = "<svg viewBox='0 0 900 100'><path d='M0 0h900v100z' fill='#aa2030'/></svg>";
const WRONG = "<svg viewBox='0 0 48 48'><text>Hi</text><path d='M0 0' fill='@acent'/></svg>";
const LARGE = `<svg viewBox='0 0 48 48'>${"<path d='M1 1h40v40z' fill='#102030'/>".repeat(1_500)}</svg>`;

const many = (count: number): Record<string, string> =>
    Object.fromEntries(Array.from({ length: count }, (_, nth) => [`d${nth}`, MOON]));

/** `input` as the tools get it: what is too long for the list has only a name there. */
const filled = (input: object): object =>
    JSON.parse(JSON.stringify(input).replaceAll("LARGE", LARGE).replaceAll('"MANY"', JSON.stringify(many(70))));

type Call = [tool: string, input: object, reply?: Reply];

/** What an agent does with a look, and what the person does meanwhile, whose deeds begin with "I". */
const callsFor = (nth: number): Call[] => {
    const maker = MAKERS[nth % MAKERS.length];
    const use = maker.uses[nth % maker.uses.length];
    return [
        ["see_theme", {}],
        ["see_theme", { side: "both", what: "head" }],
        ["see_theme", { side: "dark", what: "icons" }],
        ["see_theme", { side: "light", what: "tiles" }],
        ["see_picture", {}],
        ["get_theme", {}],
        ["get_drawing", { name: "scene" }],
        ["get_drawing", { name: "none-such" }],
        ["check_theme", {}],
        ["I turn", {}],
        ["check_theme", { mend: true }],
        ["undo", {}],
        ["undo", { steps: 3 }],
        [
            "change_theme",
            {
                changes: {
                    corners: "rounded",
                    glowStrength: 140,
                    lines: "bold",
                    dark: { window: "rgb(16, 32, 48)", acent: "#ffaa00", sheet: "#13202c", text: "#1a2a3a" },
                    stickers: [{ draw: "star", at: "top-end", on: "head", size: 80 }],
                },
                step: "Deep water",
                show: "dark",
                see: "window",
            },
        ],
        ["change_theme", { changes: { lines: "bold" }, step: "Again" }],
        ["change_theme", { changes: { lines: "bolder", nothing: 1 }, step: "Nothing" }],
        ["I paint", { folder: "#aa3355" }],
        ["draw", { name: "scene", svg: MOON, step: "A moon" }],
        ["draw", { name: "head", svg: RED, step: "A red head" }],
        ["draw", { name: "folder-dark", svg: MOON, step: "Round folders" }],
        ["draw", { name: "folder-musik", svg: WRONG, step: "Wrong" }],
        ["draw", { name: "Moon", svg: MOON, step: "Wrong" }],
        ["draw", { name: "lamp", svg: MOON, step: "A lamp" }],
        ["draw", { name: "lamp", svg: MOON.replace("20'", "18'"), step: "A smaller lamp" }],
        [
            "draw",
            { name: "lamp", svg: MOON, step: "Elsewhere", place: { at: "top-end", on: "head", size: 90, moves: "drifts" } },
        ],
        ["draw", { name: "sign", svg: MOON, step: "A sign", for: "emblem" }],
        ["draw", { name: "sign", svg: MOON, step: "A sign", for: "folder_sign" }],
        ["draw", { name: "later-light", svg: MOON, step: "For later", for: "later" }],
        ["draw", { name: "bad", svg: MOON, step: "Nowhere", place: { at: "topp", size: 5000 } }],
        ["draw", { name: "pattern", svg: RED, step: "Stripes" }],
        ["undo", { steps: 2 }],
        ["make_drawing", { maker: maker.id, what: use, seed: nth * 7 + 1, step: maker.id }],
        [
            "make_drawing",
            {
                maker: maker.id,
                what: use,
                seed: 7,
                sliders: Object.fromEntries(maker.sliders.map(({ id, most }) => [id, most])),
                side: "dark",
                step: "More of it",
            },
        ],
        ["make_drawing", { maker: MAKERS[(nth * 5) % MAKERS.length].id, what: "head", seed: 3, step: "A head" }],
        ["add_effect", { effect: EFFECTS[nth % EFFECTS.length].id, step: "An effect" }],
        ["add_effect", { effect: EFFECTS[(nth * 7 + 3) % EFFECTS.length].id, strength: 25, step: "A little" }],
        ["I turn", {}],
        ["make_other_side", { from: nth % 2 ? "dark" : "light", step: "The other side", show: nth % 3 === 0 }],
        [
            "let_them_choose",
            {
                question: "Early or late?",
                looks: [
                    { name: "Dawn", changes: { light: { window: "#ffd9c0" } } },
                    { name: "Dusk", changes: { dark: { window: "#201830" } }, show: "dark", anew: true },
                ],
            },
            nth % 3 === 0 ? { look: "Dusk", words: " but darker " } : nth % 3 === 1 ? { look: "Dawn" } : { words: "" },
        ],
        [
            "let_them_choose",
            { question: "And now?", looks: [{ name: "Noon", changes: { corners: "spiky" } }, { name: "x", changes: {} }] },
        ],
        ["begin_with", { words: "moss", colors: ["#10201a"], side: "dark" }],
        ["begin_with", { take: 2, step: "Moss" }],
        ["begin_with", { take: 4 }],
        ["I go back", {}],
        ["change_theme", { changes: { head: "small", light: { text: "#dddddd" } }, step: "From nothing", anew: true }],
        ["draw", { name: "cat", svg: MOON, step: "No room", place: { on: "breakout" } }],
        ["change_theme", { changes: { drawings: "MANY" }, step: "Too many" }],
        ["change_theme", { changes: { drawings: { a: "LARGE", b: "LARGE", c: "LARGE", d: "LARGE" } }, step: "Large" }],
        ["draw", { name: "e", svg: "LARGE", step: "Larger" }],
        ["draw", { name: "f", svg: "LARGE", step: "Largest" }],
        ["finish", { name: "x".repeat(50), about: "At www.example.com", tags: ["a", "b", "c", "d", "e", "f"] }],
        ["finish", { name: " ", about: "y".repeat(161), tags: ["a word that is too long"] }],
        ["finish", { name: " Low Tide ", about: " Wet sand. ", tags: [" Calm ", "GRAY"] }],
        ["finish", { name: "Low Tide", about: "" }],
    ];
};

/**
 * The places of the themes that an agent can get. Some of the others say what no theme says any more once Glint has read
 * it, such as a number as a word.
 */
const READ = THEMES.flatMap((theme, nth) =>
    plainly(asRead(theme)) === plainly(theme) && theme.style?.stickers !== null ? [nth] : [],
);

/** One talk about a theme. */
async function talks(at: number, theme: Theme, isDark: boolean, calls: readonly Call[]): Promise<void> {
    const work = new Hands(theme, isDark);
    const from = Math.max(0, READ.indexOf(at));
    const thought = READ.slice(from, from + 3);
    say("begin", [at, isDark, thought], hashOf(JSON.stringify(theme)));
    let reply: Reply = {};
    let asked: readonly Look[] = [];
    let isDone = false;
    const shown: Shown[] = [
        { name: "bay.jpg", data: new Uint8Array([1]), colors: [{ color: "#264653", share: 0.634 }, { color: "#aabbcc", share: 0.005 }] },
        { name: "wall.png", data: new Uint8Array([2]), colors: [] },
    ];
    const desk: Desk = {
        work,
        pictures: () => (at % 2 ? shown : []),
        sidesOf: (theme) => Promise.resolve(sidesOf(theme)),
        read: (text) => Promise.resolve(JSON.parse(text)),
        ideas: ({ count, isDark, words, colors }) => {
            asked = [];
            const made = thought.map((nth) => ({ ...THEMES[nth], name: `${count} ${isDark} ${words} ${colors}` }));
            return Promise.resolve(made);
        },
        png: (svg) => Promise.resolve(new TextEncoder().encode(`${svg.length} ${hashOf(svg)}`)),
        pixels: (svg) => Promise.resolve(spotted(svg)),
        asks: (question, looks) => {
            asked = looks;
            return Promise.resolve({ ...reply });
        },
        done: () => void (isDone = true),
        say: (text) => text,
    };
    const tools = new Map(toolsFor(desk).map((tool) => [tool.name, tool]));
    for (const [name, input, answered] of calls) {
        reply = answered ?? {};
        asked = [];
        isDone = false;
        let told: unknown = null;
        if (name === "I turn") await work.turn(!work.isDark);
        else if (name === "I paint") await work.change("My folders", (theme) => withColors(theme, work.isDark, input as Record<string, string>));
        else if (name === "I go back") await work.goTo(work.history.moments[0].id);
        else {
            const { text, pictures } = await tools.get(name)!.does(filled(input), { signal: new AbortController().signal });
            told = [printOf(text), (pictures ?? []).map((picture) => (picture.length < 3 ? [...picture] : new TextDecoder().decode(picture)))];
        }
        const { history } = work;
        const looks = asked.map(({ name, theme, isDark }) => [name, hashOf(JSON.stringify(theme)), isDark ?? null]);
        say("call", [name, input, answered ?? null], [
            told,
            hashOf(JSON.stringify(work.theme)),
            work.isDark,
            [history.here, history.moments.length, hereIn(history).label],
            looks,
            isDone,
        ]);
    }
}

const steps = (all: typeof RAILWAY): Call[] => [
    ...all.map(({ tool, input }): Call => [tool, input as object]),
    ["check_theme", {}],
    ["see_theme", { side: "both" }],
    ["see_theme", { side: "both", what: "icons" }],
    ["get_theme", {}],
];
await talks(-1, plain(), false, steps(RAILWAY));
await talks(-1, plain(), true, steps(STATION));
for (const nth of READ) if (isAll || nth % 19 === 4) await talks(nth, THEMES[nth], nth % 2 === 0, callsFor(nth));
