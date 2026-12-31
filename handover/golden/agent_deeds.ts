// What an agent does with a look in the lists here, tool by tool, and pictures for it to see.

import type { Reply } from "studio/making/agent.ts";
import type { Pixels } from "studio/making/agent/desk.ts";
import { dice, hashOf } from "studio/making/chance.ts";
import { MAKERS } from "studio/making/drawn/index.ts";
import { EFFECTS } from "studio/making/effects.ts";

/** A picture of nothing but stripes and spots by chance, the same for the same drawing. */
export function spotted(svg: string, width: number, height: number): Pixels {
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
export const filled = (input: object): object =>
    JSON.parse(JSON.stringify(input).replaceAll("LARGE", LARGE).replaceAll('"MANY"', JSON.stringify(many(70))));

export type Call = [tool: string, input: object, reply?: Reply];

/** What an agent does with a look, and what the person does meanwhile, whose deeds begin with "I". */
export const callsFor = (nth: number): Call[] => {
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
