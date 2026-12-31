// The picture of a pad to draw on: pads of each size at many widths, with each mirror, for the light and for the dark,
// and with room on the right.

import {
    BEGINS,
    emptyPad,
    type Ink,
    MIRRORS,
    type Pad,
    pictureOf,
    resized,
} from "studio/making/pixels.ts";
import { hashOf } from "studio/making/chance.ts";
import { patched } from "./pixels_help.ts";

const INKS = ["@text", "@accent", "#ffffff", "@teal", "#1e1a2b"];

/** How an ink is seen in a window: a color as it is, and a name as the color or the way from one to another behind it. */
const WINDOW: Readonly<Record<string, string>> = {
    "@text": "#1c1c22",
    "@accent": "#3b82f6 to #a855f7 at 90",
    "@teal": "#14b8a6",
    "@red": "#cc2244 to #cc2244 at 90",
    "@purple": "#7c3aed",
    "@pink": "#ec4899 to #f9a8d4",
};
const colors = (ink: Ink): string => (ink.startsWith("#") ? ink : (WINDOW[ink] ?? "#808080"));

type Picture = ReturnType<typeof pictureOf>;

/** The bytes of a picture as a text, a sign for each. */
const signs = (data: Uint8ClampedArray): string => {
    let text = "";
    for (const part of data) text += String.fromCharCode(part);
    return text;
};
const markOf = ({ data, width, height }: Picture): string => `${width} ${height} ${data.length} ${hashOf(signs(data))}`;
const hexOf = ({ data }: Picture): string => Array.from(data, (part) => part.toString(16).padStart(2, "0")).join("");

const heart = BEGINS[0].pad;
const pads: [string, Pad][] = [
    ["heart", heart],
    ["heart8", resized(heart, 8)],
    ["heart32", resized(heart, 32)],
    ["robot12", resized(BEGINS[23].pad, 12)],
    ["whale24", resized(BEGINS[29].pad, 24)],
    ["empty16", emptyPad(16)],
    ["patched8", patched(8, INKS, 1)],
    ["patched12", patched(12, INKS, 2)],
    ["patched32", patched(32, INKS, 3)],
    ["nameless", { size: 8, cells: Array.from({ length: 64 }, (_, at) => (at % 3 ? "" : "@teal")) }],
    ["short", { size: 8, cells: patched(8, INKS, 4).cells.slice(0, 20) }],
];
/** A pad of so few cells that each of them has a grid round it in a small picture. */
const tiny: Pad = {
    size: 3,
    cells: ["@text", undefined, "@teal", undefined, "@accent", undefined, "#ffffff", "@text", undefined],
};
const sides = [161, 160, 112, 111, 96, 57, 56, 55, 33, 32, 16, 9, 8, 7, 3, 2, 1, 0];
for (const [name, pad] of pads) {
    for (const [nth, side] of sides.entries()) {
        const { id: mirror } = MIRRORS[nth % MIRRORS.length];
        const isDark = nth % 2 === 0;
        const free = [undefined, 0, 12, 1][nth % 4];
        const picture = pictureOf(pad, side, colors, { isDark, mirror, free });
        console.log(`${name} ${side} ${mirror} ${isDark} ${free} ${markOf(picture)}`);
    }
}
for (const { id: mirror } of MIRRORS) {
    for (const isDark of [false, true]) {
        for (const side of [161, 64, 23]) {
            const picture = pictureOf(heart, side, colors, { isDark, mirror, free: 5 });
            console.log(`heart ${mirror} ${isDark} ${side} ${markOf(picture)}`);
        }
        console.log(`small ${mirror} ${isDark} ${hexOf(pictureOf(pads[6][1], 10, colors, { isDark, mirror, free: 2 }))}`);
    }
    console.log(`grid ${mirror} ${hexOf(pictureOf(tiny, 22, colors, { isDark: true, mirror }))}`);
}
// How often it asks for the color of an ink, and for which.
const asked: string[] = [];
pictureOf(pads[6][1], 20, (ink) => (asked.push(ink), colors(ink)), { isDark: false, mirror: "none" });
console.log(`asked ${asked.length} ${hashOf(asked.join(" "))}`);
