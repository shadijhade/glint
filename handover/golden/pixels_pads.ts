// Pads that dice throw, and what becomes of each as a whole: moved, turned, flipped, outlined, on pads of other sizes,
// and beside others that are like it or not.

import {
    emptyPad,
    flipped,
    isAlike,
    moved,
    outlined,
    type Pad,
    resized,
    SIZES,
    turned,
} from "studio/making/pixels.ts";
import { besides, inkAt, inksOf, outlineOf, padOf } from "studio/making/pixels/pad.ts";
import { markOf, noise, patched, textOf } from "./pixels_help.ts";

const INKS = ["@text", "@accent", "#ffffff", "@teal"];
const SIDES = [8, 12, 16, 24, 32, 1, 2, 3, 5, 7, 0];

/** The inks that the pad of a seed is thrown in: a few, or some with one that has no name, or with gaps. */
function inksOfSeed(seed: number): (string | undefined)[] {
    if (seed % 7 === 3) return [...INKS, ""];
    if (seed % 5 === 0) return [undefined, ...INKS.slice(0, 2)];
    return INKS.slice(0, 1 + (seed % 4));
}

const FAR = [
    [1, 0],
    [0, 1],
    [-1, -1],
    [5, -20],
    [-37, 64],
    [0.5, 0],
    [2, 0.25],
    [Number.NaN, 1],
    [3, Number.POSITIVE_INFINITY],
    [-0, 2],
];

const TO = [8, 12, 16, 24, 32, 1, 5, 0];

function report(seed: number, pad: Pad): void {
    const { size } = pad;
    console.log(`pad ${seed} ${seed < 33 ? textOf(pad) : markOf(textOf(pad))}`);
    console.log(`inks ${JSON.stringify(inksOf(pad))} ${JSON.stringify(outlineOf(pad) ?? null)}`);
    const looks = [turned(pad), flipped(pad), outlined(pad, "@line"), outlined(pad, "")];
    console.log(`looks ${looks.map((look) => markOf(textOf(look))).join(" ")}`);
    console.log(`moved ${FAR.map(([right, down]) => markOf(textOf(moved(pad, right, down)))).join(" ")}`);
    console.log(`resized ${TO.map((to) => markOf(textOf(resized(pad, to)))).join(" ")}`);
    const twice = resized(resized(pad, size * 2), size);
    const short = { size, cells: pad.cells.slice(0, -1) };
    const others = [pad, moved(pad, 0, 0), moved(pad, size, -size), turned(pad), twice, short, emptyPad(size)];
    const alike = others.flatMap((other) => [isAlike(pad, other), isAlike(other, pad)]);
    console.log(`alike ${alike.map(Number).join("")} ${isAlike(resized(pad, 8), resized(pad, 12)) ? 1 : 0}`);
    const places = [
        [0, 0],
        [size - 1, size - 1],
        [-1, 0],
        [0, size],
        [0.5, 0],
        [1, 0.5],
        [Number.NaN, 0],
        [0, Number.NaN],
        [size - 0.5, 0],
        [-0, -0],
    ];
    console.log(`at ${JSON.stringify(places.map(([x, y]) => inkAt(pad, x, y) ?? null))}`);
    if (seed < 12) {
        console.log(textOf(turned(pad)));
        console.log(textOf(outlined(pad, "@line")));
        console.log(textOf(moved(pad, 5, -20)));
        console.log(textOf(resized(pad, 12)));
        console.log(textOf(resized(pad, 5)));
    }
}

for (let seed = 0; seed < 66; seed += 1) report(seed, patched(SIDES[seed % SIDES.length], inksOfSeed(seed), seed));
for (let seed = 100; seed < 110; seed += 1) report(seed, noise(SIDES[seed % 5], INKS.slice(0, 1 + (seed % 3)), seed));
// A pad that says another size than its cells are, and one with fewer cells than it says.
report(200, { size: 4, cells: patched(8, INKS, 200).cells });
report(201, { size: 8, cells: patched(8, INKS, 201).cells.slice(0, 30) });
console.log(`sizes ${SIZES.join(" ")}`);
for (const size of [...SIDES, 4]) console.log(`empty ${textOf(emptyPad(size))}`);
console.log(`of ${textOf(padOf(3, (x, y) => (x === y ? undefined : `@${x}${y}`)))}`);
console.log(`besides ${JSON.stringify([besides(0, 0), besides(3, 7), besides(-1, 2.5)])}`);
