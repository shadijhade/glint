// Signs by chance: creatures and ornaments from many seeds, in dyes that differ and in dyes that are the same, and
// what `chanceSign` makes of lists of inks.

import { dice, hashOf } from "studio/making/chance.ts";
import { chanceSign } from "studio/making/pixels.ts";
import { creature, type Dyes } from "studio/making/pixels/creature.ts";
import { ornament } from "studio/making/pixels/ornament.ts";
import { textOf } from "./pixels_help.ts";

const DYES: readonly Dyes[] = [
    { line: "face", skin: "@a", mark: "@b", spark: "@c" },
    { line: "face", skin: "@a", mark: "@a", spark: "@c" },
    { line: "face", skin: "@a", mark: "@b", spark: "@a" },
    { line: "face", skin: "@a", mark: "@b", spark: "@b" },
    { line: "face", skin: "@a", mark: "@a", spark: "@a" },
    { line: "@l", skin: "@l", mark: "", spark: "@c" },
];

const INKS: readonly (readonly string[])[] = [
    ["#1e1a2b", "@accent", "@teal", "@yellow", "#ffffff"],
    ["@text", "@accent"],
    ["@text"],
    [],
    ["@text", "@text", "@text"],
    ["face", "@a", "@b"],
    ["@a", "@b", "@c"],
    ["@a", "@b", "@a", "@b"],
];

/** What stands for the signs of ten seeds from `from` on. */
const tenOf = (from: number, sign: (seed: number) => string): number =>
    hashOf(Array.from({ length: 10 }, (_, more) => sign(from + more)).join("\n"));

const creatureOf = (dyes: Dyes) => (seed: number) => textOf(creature(dice(seed), dyes));
const ornamentOf = (dyes: Dyes) => (seed: number) => textOf(ornament(dice(seed), dyes));

for (const [nth, dyes] of DYES.entries()) {
    const [creatureAt, ornamentAt] = [creatureOf(dyes), ornamentOf(dyes)];
    const [each, all] = nth === 0 ? [300, 6000] : [40, 400];
    for (let seed = 0; seed < each; seed += 1) {
        console.log(`made ${nth} ${seed} ${hashOf(creatureAt(seed))} ${hashOf(ornamentAt(seed))}`);
    }
    for (let from = each; from < all; from += 10) {
        console.log(`ten ${nth} ${from} ${tenOf(from, creatureAt)} ${tenOf(from, ornamentAt)}`);
    }
}
for (let seed = 0; seed < 24; seed += 1) {
    console.log(creatureOf(DYES[0])(seed));
    console.log(ornamentOf(DYES[0])(seed));
}
for (const [nth, inks] of INKS.entries()) {
    const signAt = (seed: number) => textOf(chanceSign(seed, inks));
    const [each, all] = nth === 0 ? [200, 2000] : [60, 500];
    for (let seed = 0; seed < each; seed += 1) console.log(`sign ${nth} ${seed} ${hashOf(signAt(seed))}`);
    for (let from = each; from < all; from += 10) console.log(`signs ${nth} ${from} ${tenOf(from, signAt)}`);
    for (let seed = 0; seed < 10; seed += 1) console.log(signAt(seed));
}
// Seeds that are no counts.
for (const seed of [-1, 0.5, -0.7, 1e10, 2 ** 32 + 5, 2 ** 53, -(2 ** 31), Number.NaN, Number.POSITIVE_INFINITY]) {
    console.log(`odd ${seed} ${textOf(chanceSign(seed, INKS[0]))}`);
}
