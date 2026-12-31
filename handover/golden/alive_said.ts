// What lives on a window: what the script says of each effect. A line for each effect with what it is known by and
// called, then a line for each of its things, and a line for each of its drawings with its length and what stands
// for it. `deno run … alive_said.ts drawn` prints each drawing whole instead, a line for each.
import { hashOf } from "studio/making/chance.ts";
import { ALIVE } from "studio/making/effects/alive/index.ts";

const isDrawn = Deno.args.includes("drawn");

for (const { id, label, detail, drawings, things } of ALIVE) {
    if (isDrawn) {
        for (const [name, svg] of Object.entries(drawings)) console.log(`${name}\t${svg}`);
        continue;
    }
    console.log(["effect", id, label, detail, things.length, Object.keys(drawings).length].join("\t"));
    for (const { draw, on, at, x, y, size, moves, strength, ...more } of things) {
        console.log(["thing", draw, on, at, x, y, size, moves, strength ?? "-", JSON.stringify(more)].join("\t"));
    }
    for (const [name, svg] of Object.entries(drawings)) {
        console.log(["drawing", name, svg.length, hashOf(svg)].join("\t"));
    }
}
