// Pads as drawings: empty ones, in one ink and in several, with shapes inside shapes, and the longest that there can be.

import { emptyPad, type Pad, svgOf } from "studio/making/pixels.ts";
import { markOf, noise, patched, textOf } from "./pixels_help.ts";

const INKS = ["@text", "@accent", "#ffffff", "@teal"];
const SIDES = [8, 12, 16, 24, 32];

const show = (name: string, pad: Pad, isWhole: boolean): void =>
    console.log(`${name} ${isWhole ? svgOf(pad) : markOf(svgOf(pad))}`);

for (const size of [...SIDES, 0, 1, 3]) show(`empty ${size}`, emptyPad(size), true);
for (let seed = 0; seed < 80; seed += 1) {
    const size = SIDES[seed % SIDES.length];
    const inks = seed % 7 === 3 ? [...INKS, ""] : INKS.slice(0, 1 + (seed % 4));
    show(`patched ${seed}`, patched(size, inks, seed), size < 16 || seed < 5);
}
for (let seed = 0; seed < 40; seed += 1) {
    const size = SIDES[seed % SIDES.length];
    show(`noise ${seed}`, noise(size, INKS.slice(0, 1 + (seed % 4)), seed), seed < 6);
}
// Glint takes 64 KB for a drawing, and this is the longest that there can be.
show("longest", { size: 32, cells: Array.from({ length: 1024 }, (_, at) => `#${at.toString(16).padStart(6, "0")}`) }, false);
// One ink all over, a ring in a ring, a board of checkers, and two inks that have as much of the edge.
const ring = (x: number, y: number) => Math.max(Math.abs(x - 3.5), Math.abs(y - 3.5));
const made: [string, Pad][] = [
    ["full", { size: 8, cells: Array.from({ length: 64 }, () => "@text") }],
    ["rings", { size: 8, cells: Array.from({ length: 64 }, (_, at) => (ring(at % 8, at >> 3) % 2 > 1 ? "@a" : undefined)) }],
    ["nested", { size: 8, cells: Array.from({ length: 64 }, (_, at) => ["@a", "@b", undefined, "@a"][Math.floor(ring(at % 8, at >> 3))]) }],
    ["checkers", { size: 8, cells: Array.from({ length: 64 }, (_, at) => ((at + (at >> 3)) % 2 ? "@a" : "@b")) }],
    ["sparse", { size: 8, cells: Array.from({ length: 64 }, (_, at) => ((at + (at >> 3)) % 2 ? "@a" : undefined)) }],
    ["halves", { size: 8, cells: Array.from({ length: 64 }, (_, at) => (at % 8 < 4 ? "@left" : "@right")) }],
    ["nameless", { size: 8, cells: Array.from({ length: 64 }, (_, at) => (at % 3 ? "" : undefined)) }],
    ["short", { size: 8, cells: patched(8, INKS, 5).cells.slice(0, 41) }],
    ["long", { size: 4, cells: patched(8, INKS, 6).cells }],
    ["one", { size: 1, cells: ["#123456"] }],
];
for (const [name, pad] of made) {
    show(name, pad, true);
    console.log(`${name} ${textOf(pad)}`);
}
