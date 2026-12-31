// Every tool with every mirror on pads that dice throw, and strokes one after another: the pad after each of them.

import { dice } from "studio/making/chance.ts";
import {
    drawnOn,
    emptyPad,
    MIRRORS,
    type Pad,
    TOOLS,
} from "studio/making/pixels.ts";
import { markOf, patched, textOf } from "./pixels_help.ts";

const INKS = ["@text", "@accent", "#ffffff"];
const SIDES = [8, 12, 16, 24, 32];

type Place = readonly [number, number];
type Dice = ReturnType<typeof dice>;

/** A place that the dice choose: most of them on the pad, some at its very edges, beyond them, or nowhere. */
function placeOf(throws: Dice): Place {
    const kind = throws.whole(0, 24);
    if (kind === 0) return [Number.NaN, throws.next()];
    if (kind === 1) return [throws.next(), Number.POSITIVE_INFINITY];
    if (kind === 2) return [Number.NEGATIVE_INFINITY, Number.NaN];
    if (kind === 3) return [0, 1];
    if (kind === 4) return [1, 0];
    if (kind === 5) return [throws.between(-0.4, 1.4), throws.between(-0.4, 1.4)];
    return [throws.next(), throws.next()];
}

// The mirrors and the tools as they are to choose from.
for (const { id, label } of MIRRORS) console.log(`mirror ${id} | ${label}`);
for (const { id, label, icon } of TOOLS) console.log(`tool ${id} | ${label} | ${icon}`);

/** Each tool with each mirror on the same ground, along a line of places on the pad. */
for (const size of SIDES) {
    const ground = patched(size, [...INKS, undefined], size);
    console.log(`ground ${size} ${textOf(ground)}`);
    for (const { id: tool } of TOOLS) {
        for (const { id: mirror } of MIRRORS) {
            const throws = dice(size * 100 + tool.length * 10 + mirror.length);
            const line = Array.from({ length: throws.whole(1, 4) }, (): Place => [throws.next(), throws.next()]);
            const pad = drawnOn(ground, tool, line, "@wet", mirror);
            console.log(`${tool} ${mirror} ${line.length} ${size < 16 ? textOf(pad) : markOf(textOf(pad))}`);
        }
    }
}

/** Strokes one after another, each on what the last one left. */
for (let seed = 0; seed < 60; seed += 1) {
    const throws = dice(seed);
    const size = throws.one(SIDES);
    let pad: Pad = throws.does(0.5) ? emptyPad(size) : patched(size, INKS, seed);
    for (let nth = 0; nth < 14; nth += 1) {
        const { id: tool } = throws.one(TOOLS);
        const { id: mirror } = throws.one(MIRRORS);
        const ink = throws.one([...INKS, "@wet", ""]);
        const line = Array.from({ length: throws.whole(0, 5) }, () => placeOf(throws));
        pad = drawnOn(pad, tool, line, ink, mirror);
        const shown = seed < 16 && size < 24 ? textOf(pad) : markOf(textOf(pad));
        console.log(`stroke ${seed} ${nth} ${tool} ${mirror} ${line.length} ${shown}`);
    }
}

// Lines without a place, with one, and with the same place again and again.
const ground = patched(12, INKS, 7);
for (const { id: tool } of TOOLS) {
    const lines: Place[][] = [[], [[0.5, 0.5]], [[0.2, 0.9], [0.2, 0.9], [0.2, 0.9]], [[1, 1], [0, 0]], [[0.99, 0.01]]];
    const pads = lines.map((line) => drawnOn(ground, tool, line, "@wet", "eight"));
    console.log(`few ${tool} ${pads.map((pad) => markOf(textOf(pad))).join(" ")}`);
}
// A pad of no cells, and one of a single cell.
for (const size of [0, 1, 2]) {
    const pads = TOOLS.map(({ id: tool }) => drawnOn(emptyPad(size), tool, [[0.3, 0.7], [0.9, 0.1]], "@wet", "four"));
    console.log(`small ${size} ${pads.map(textOf).join(" | ")}`);
}
