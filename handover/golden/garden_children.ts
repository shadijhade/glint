// The children that the garden makes of the looks in garden_looks.ts, a line for each brood: a tag, a tab, and what came
// out. The tag says which parents, how many children, the seed, how wild, and what is locked. A "whole" line has the
// children as JSON, and a "many" line the length of the JSON of each with a number that stands for it. Where the script
// stops at a broken theme, the line says "throws".
//
// `soak` after the name of the script gives far more of them, for a comparison that nobody keeps.

import { hashOf } from "studio/making/chance.ts";
import { children } from "studio/making/garden.ts";
import { type Part, PARTS } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";
import { lookBy, LOOKS, plainly } from "./garden_looks.ts";

const KEYS = Object.keys(LOOKS);
const isSoak = Deno.args.includes("soak");

interface Brood {
    parents: readonly string[];
    count: number;
    seed: number;
    wild: number;
    locked?: readonly Part[];
}

function say(kind: "whole" | "many", { parents, count, seed, wild, locked = [] }: Brood): void {
    const tag = [kind, parents.join(",") || "-", count, seed, wild, locked.join("+") || "-"].join(" ");
    let made: string;
    try {
        const all = children(
            parents.map(lookBy),
            { count, seed, wild, locked, seen: seenOf },
        );
        made = kind === "whole" ? plainly(all) : all.map((child) => shortly(JSON.stringify(child))).join(" ");
    } catch {
        made = "throws";
    }
    console.log(`${tag}\t${made}`);
}

const shortly = (text: string) => `${text.length}:${hashOf(text)}`;

/** The look so far after this one, round and round. */
const after = (key: string, by: number) => KEYS[(KEYS.indexOf(key) + by) % KEYS.length];

const WILD = [0, 8, 20, 31, 45, 55, 62, 75, 88, 100];

// Whole ones: a tame, a middle and a wild child of a few looks, and some of two and of three.
for (const [at, key] of ["bay", "ember", "den", "unnamed", "port", "terminal"].entries()) {
    for (const wild of [15, 60, 100]) say("whole", { parents: [key], count: 1, seed: at + 1, wild });
}
say("whole", { parents: ["bay", "ember"], count: 3, seed: 5, wild: 50 });
say("whole", { parents: ["port", "dock"], count: 2, seed: 9, wild: 100 });
say("whole", { parents: ["den", "bay", "every"], count: 3, seed: 2, wild: 80 });

// One look: each with every number of wildness, which goes round with the seed.
for (const [at, key] of KEYS.entries()) {
    const seeds = isSoak ? [1, 2, 3, 4, 5, 6] : [1];
    for (const seed of seeds) {
        for (const wild of isSoak ? WILD : [WILD[at % 10], WILD[(at + 4) % 10], WILD[(at + 7) % 10]]) {
            say("many", { parents: [key], count: isSoak ? 6 : 3, seed: seed + at, wild });
        }
    }
}

// Two looks, each with a few others.
for (const [at, key] of KEYS.entries()) {
    const steps = isSoak ? KEYS.slice(1).map((_, step) => step + 1) : [1, 5, 13, 22];
    for (const by of steps) {
        const wild = WILD[(at + by) % 10];
        say("many", { parents: [key, after(key, by)], count: isSoak ? 4 : 2, seed: 40 + at + by, wild });
    }
}

// Three looks and more.
for (let at = 0; at < (isSoak ? 60 : 9); at += 1) {
    const key = KEYS[(at * 5) % KEYS.length];
    const parents = [key, after(key, 3), after(key, 11), after(key, 17), after(key, 26), after(key, 30)].slice(0, 3 + (at % 4));
    say("many", { parents, count: isSoak ? 24 : 7, seed: 100 + at, wild: WILD[(at * 3) % 10] });
}

// Each choice of what is locked, for one look and for two. The parts are named in an order that goes round.
for (let bits = 0; bits < 2 ** PARTS.length; bits += 1) {
    const all = PARTS.filter((_, at) => (bits >> at) % 2 === 1);
    const locked = [...all.slice(bits % 3), ...all.slice(0, bits % 3)];
    const key = KEYS[bits % KEYS.length];
    const wild = WILD[9 - (bits % 5)];
    const count = isSoak ? 6 : 1;
    say("many", { parents: [key], count, seed: bits, wild, locked });
    say("many", { parents: [key, after(key, 1 + (bits % 31))], count, seed: bits + 7, wild, locked });
    if (isSoak) {
        for (const one of ["bay", "port", "dock", "arms", "any4"]) say("many", { parents: [one], count, seed: bits, wild, locked });
        for (const two of [["bay", "ember"], ["port", "dock"], ["dock", "port"], ["arms", "house"], ["ship", "raft"]]) {
            say("many", { parents: two, count, seed: bits, wild, locked });
        }
    }
}

// Looks of any colors, alone and together, with some of it locked now and then.
for (let seed = 1; seed <= (isSoak ? 1200 : 60); seed += 1) {
    const parents = [seed, seed + 2000, seed + 3000].slice(0, 1 + (seed % 3)).map((one) => `any:${one}`);
    const locked = seed % 4 === 0 ? PARTS.filter((_, at) => ((seed * 13) >> at) % 2 === 1) : [];
    say("many", { parents, count: isSoak ? 5 : 2, seed, wild: WILD[(seed * 7) % 10], locked });
}

// Numbers that nobody types, and none at all.
for (const [seed, wild] of [[0.5, 33.3], [-3, 66.6], [4294967303.5, 45], [1e21, 30], [1.5e-7, 72.4], [7, -20], [7, 170]]) {
    say("many", { parents: ["bay"], count: 2, seed, wild });
    say("many", { parents: ["olive", "every"], count: 2, seed, wild });
}
say("many", { parents: [], count: 5, seed: 1, wild: 50 });
say("many", { parents: ["bay"], count: 0, seed: 1, wild: 50 });
// More children than there are genes, characters, sceneries and ways.
say("many", { parents: ["unnamed"], count: isSoak ? 64 : 34, seed: 77, wild: 96 });
say("many", { parents: ["shelf", "olive"], count: isSoak ? 64 : 16, seed: 77, wild: 96 });
