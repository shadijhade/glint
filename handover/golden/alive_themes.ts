// The themes that the effects which live on a window are tried on: plain ones, ones with stickers and drawings of
// their own, ones that have had such an effect before, and ones with little or no room left.
// `deno run … alive_themes.ts` prints each as JSON, a line for each.
import { ALIVE } from "studio/making/effects/alive/index.ts";
import { plain, type Theme, withStyle } from "studio/making/theme.ts";
import { THEMES as COLORED } from "./effects_themes.ts";

export { seen } from "./effects_themes.ts";

const cats = (count: number) => Array.from({ length: count }, (_, nth) => ({ draw: "cat", x: nth, y: 0 }));
const drawn = (count: number, from = 0) =>
    Object.fromEntries(Array.from({ length: count }, (_, nth) => [`a${from + nth}`, "<svg/>"]));
const colored = (name: string): Theme => COLORED.find((theme) => theme.name === name)!;

/** The names of all drawings that the effects have, and what their stickers say that they show. */
const NAMES = ALIVE.flatMap(({ drawings }) => Object.keys(drawings));
const SHOWN = [...new Set(ALIVE.flatMap(({ things }) => things.map(({ draw }) => `own:${draw}`)))];

export const THEMES: readonly Theme[] = [
    plain("Plain"),
    colored("Harbor"),
    colored("Night"),
    colored("Levels"),
    // As in test/living.test.ts.
    withStyle(plain("Cat"), {
        corners: "round",
        light: { accent: "#0b6aa8" },
        stickers: [{ draw: "own:cat", at: "bottom-start", x: 4, y: 0 }],
        drawings: { cat: "<svg/>" },
    }),
    // Stickers that say what an effect's own say, or nothing that can be read, and old drawings by an effect's names.
    withStyle(plain("Odd"), {
        stickers: [
            { draw: "own:firefly", x: 1 },
            { draw: 5 },
            { x: 2 },
            { draw: "own:lantern", size: 400, moves: "still" },
            { draw: "lantern" },
            { draw: "" },
            { draw: "own:cumulus-light", at: "top" },
            { draw: "own:fish-striped", flip: false, strength: 3 },
            { draw: "own:night-train" },
            { draw: "own:world-star" },
            { draw: "own:wings-own", turn: 90 },
            { draw: "art:lighthouse", on: "head" },
        ],
        drawings: {
            lantern: "<svg old/>",
            moon: "<svg/>",
            "firefly-dark": "<svg old/>",
            "night-train": "<svg old/>",
            "world-moon": "<svg old/>",
            "fish-plants": "<svg old/>",
        },
    }),
    // Every sticker that an effect could have left, and every drawing by an effect's name, with others between them.
    withStyle(plain("Known"), {
        stickers: SHOWN.map((draw, nth) => ({ draw, x: nth })).slice(0, 20),
        drawings: Object.fromEntries(
            [...NAMES.map((name) => [name, "<svg old/>"]), ...Object.entries(drawn(64 - NAMES.length))].reverse(),
        ),
    }),
    withStyle(plain("Full"), { stickers: cats(22) }),
    withStyle(plain("Fuller"), { stickers: cats(23) }),
    withStyle(plain("Fullest"), { stickers: cats(24) }),
    withStyle(plain("Over"), { stickers: cats(30) }),
    ...[60, 61, 62, 63, 64].map((count) => withStyle(plain(`Drawn${count}`), { drawings: drawn(count) })),
    // Room for four stickers and for three drawings more.
    {
        ...withStyle(colored("Harbor"), { stickers: [...cats(19), { draw: "gull", x: 80, y: 10 }], drawings: drawn(61) }),
        name: "Both",
    } as Theme,
];

if (import.meta.main) for (const theme of THEMES) console.log(JSON.stringify(theme));
