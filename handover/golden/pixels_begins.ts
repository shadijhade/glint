// The signs to begin from: each as it is drawn, as a drawing, and on pads of the other sizes.

import { BEGINS, resized, svgOf } from "studio/making/pixels.ts";
import { inksOf, outlineOf } from "studio/making/pixels/pad.ts";
import { markOf, textOf } from "./pixels_help.ts";

for (const { id, label, pad } of BEGINS) {
    console.log(`${id} | ${label} | ${textOf(pad)}`);
    console.log(`${id} svg ${markOf(svgOf(pad))}`);
    console.log(`${id} inks ${JSON.stringify(inksOf(pad))} ${JSON.stringify(outlineOf(pad) ?? null)}`);
    for (const size of [8, 12, 24, 32]) {
        const other = resized(pad, size);
        console.log(`${id} ${size} ${markOf(textOf(other))} ${markOf(svgOf(other))}`);
    }
}
for (const nth of [0, 1, 2, 7, 13, 23, 29]) console.log(svgOf(BEGINS[nth].pad));
for (const nth of [3, 17]) console.log(svgOf(resized(BEGINS[nth].pad, 32)));
for (const nth of [5, 11]) console.log(textOf(resized(BEGINS[nth].pad, 12)));
console.log(`all ${markOf(JSON.stringify(BEGINS))}`);
