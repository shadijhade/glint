// Pictures as pads: those that dice throw, on pads of each size, and pictures with fewer pixels than they say.

import type { Pixels } from "studio/making/photo.ts";
import { padFrom } from "studio/making/pixels.ts";
import { markOf, textOf, thrown } from "./pixels_help.ts";

const SIDES = [8, 12, 16, 24, 32];

for (let seed = 0; seed < 150; seed += 1) {
    const picture = thrown(seed);
    const size = SIDES[seed % SIDES.length];
    const pad = padFrom(picture, size);
    const shown = seed < 40 && size < 24 ? textOf(pad) : markOf(textOf(pad));
    console.log(`thrown ${seed} ${picture.width} ${picture.height} ${size} ${shown}`);
    if (seed % 10 === 0) {
        const others = [1, 2, 5, 8, 12, 16, 0].map((other) => markOf(textOf(padFrom(picture, other))));
        console.log(`sizes ${seed} ${others.join(" ")}`);
    }
}

// The picture of the test: red on the left half and blue on the right one, and nothing on its first and last 10 rows.
const [width, height] = [120, 60];
const data = new Uint8ClampedArray(width * height * 4);
for (let at = 600 * 2; at < (height - 10) * width; at += 1) {
    data.set(at % width < 60 ? [214, 32, 24, 255] : [30, 90, 200, 255], at * 4);
}
const halves: Pixels = { data, width, height };
for (const size of [8, 12, 16, 5]) console.log(`halves ${size} ${textOf(padFrom(halves, size))}`);

// Pictures that have fewer pixels than they say, or none at all.
for (const seed of [3, 4, 11]) {
    const picture = thrown(seed);
    const all = picture.data.length;
    for (const bytes of [all - 1, all - 3, all - 4, all - 5, all >> 1, (all >> 1) + 2, 7, 4, 3, 0]) {
        const short = { ...picture, data: picture.data.slice(0, Math.max(0, bytes)) };
        console.log(`short ${seed} ${bytes} ${textOf(padFrom(short, 8))}`);
    }
}
const none: Pixels[] = [
    { data: new Uint8ClampedArray(0), width: 0, height: 7 },
    { data: new Uint8ClampedArray(0), width: 7, height: 0 },
    { data: new Uint8ClampedArray(64), width: 4, height: 4 },
    { data: new Uint8ClampedArray(4).fill(255), width: 1, height: 1 },
    { data: new Uint8ClampedArray(4).fill(128), width: 1, height: 1 },
    { data: new Uint8ClampedArray(4).fill(127), width: 1, height: 1 },
    { data: new Uint8ClampedArray(40).fill(200), width: 10, height: 1 },
    { data: new Uint8ClampedArray(40).fill(200), width: 1, height: 10 },
];
for (const [nth, picture] of none.entries()) console.log(`none ${nth} ${textOf(padFrom(picture, 8))}`);
