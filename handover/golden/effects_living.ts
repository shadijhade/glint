// What lives on a window: what the script makes of some themes with so much of an effect that is made up here.
import { hashOf } from "studio/making/chance.ts";
import { type Alive, enlivened } from "studio/making/effects/living.ts";
import { plain, type Theme, withStyle } from "studio/making/theme.ts";

const POND: Alive = {
    id: "pond",
    label: "Pond",
    detail: "Fish among reeds",
    drawings: { "fish-light": "<svg a/>", "fish-dark": "<svg b/>", reed: "<svg c/>", cat: "<svg d/>" },
    things: [
        { draw: "fish", on: "files", at: "bottom-end", x: 96, y: 120, size: 52, moves: "drifts", strength: 85 },
        { draw: "reed", on: "window", at: "bottom-start", x: -4, y: 0, size: 140, moves: "still" },
        { draw: "fish", on: "sidebar", at: "bottom", x: 10, y: 30, size: 44, moves: "floats", flip: true, strength: 70 },
        { draw: "fish", on: "head", at: "top-end", x: 64, y: 18, size: 40, moves: "passes", strength: 33, turn: -12 },
        { draw: "reed", on: "sidebar", at: "top-start", x: 0, y: 12.5, size: 90, moves: "glows", room: 700, keepsClear: true },
        { draw: "fish", on: "window", at: "end", x: 60, y: -40, size: 32, moves: "drifts", keepsClear: false, turn: 7, strength: 61 },
    ],
};

const cats = (count: number) => Array.from({ length: count }, (_, nth) => ({ draw: "cat", x: nth, y: 0 }));
const drawn = (count: number) => Object.fromEntries(Array.from({ length: count }, (_, nth) => [`a${nth}`, "<svg/>"]));

const THEMES: readonly Theme[] = [
    plain("Plain"),
    withStyle(plain("Cat"), {
        corners: "round",
        light: { accent: "#0b6aa8" },
        stickers: [{ draw: "own:cat", at: "bottom-start", x: 4, y: 0 }],
        drawings: { cat: "<svg/>" },
    }),
    withStyle(plain("Odd"), {
        stickers: [{ draw: "own:fish", x: 1 }, { draw: 5 }, { x: 2 }, { draw: "own:reed" }, { draw: "reed" }, { draw: "" }],
        drawings: { reed: "<svg old/>", moon: "<svg/>" },
    }),
    withStyle(plain("Full"), { stickers: cats(22) }),
    withStyle(plain("Fuller"), { stickers: cats(23) }),
    withStyle(plain("Fullest"), { stickers: cats(24) }),
    withStyle(plain("Nearly"), { drawings: drawn(60) }),
    withStyle(plain("Crowded"), { drawings: drawn(61) }),
];

/** The theme as JSON, or for a theme that is full of stickers or drawings the hash and the length of that. */
const printed = (theme: Theme): string => {
    const text = JSON.stringify(theme);
    return ["Plain", "Cat", "Odd"].includes(String(theme.name)) ? text : `${theme.name} ${hashOf(text)} ${text.length}`;
};

for (const theme of THEMES) {
    for (const strength of [0, 0.4, 1, 5, 20, 40, 55, 60, 80, 100, 250, -5, NaN]) {
        console.log(printed(enlivened(theme, POND, strength)));
    }
    console.log(printed(enlivened(enlivened(theme, POND, 100), POND, 60)));
}
