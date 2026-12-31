// Two looks as one, a line for each time: a tag, a tab, and what came out. A theme is told by the length of its JSON and
// by a number that stands for it; those with "whole" in their tag are JSON.
//
// - "alike": how much two looks are alike, with twelve digits after the point.
// - "mix": the first look's name, the second's, how far the colors are, and what is from the second.
// - "join": parts of the second look and the rest of the first.
// - "smeared": whether the font of a head gets too heavy, by its theme.
//
// `soak` after the name of the script gives far more of them, for a comparison that nobody keeps.

import { hashOf } from "studio/making/chance.ts";
import { likeness } from "studio/making/garden.ts";
import { blended, isSmeared, joined } from "studio/making/mix.ts";
import {
    type Part,
    PARTS,
    plain,
    styleOf,
    type Theme,
    withStyle,
} from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";
import { lookBy, LOOKS, plainly } from "./garden_looks.ts";

const KEYS = Object.keys(LOOKS);
const isSoak = Deno.args.includes("soak");
const say = (tag: string, made: string) => console.log(`${tag}\t${made}`);
const freeIn = (bits: number) => PARTS.filter((_, at) => (bits >> at) % 2 === 1);

function told(theme: Theme, isWhole = false): string {
    if (isWhole) return plainly(theme);
    const text = JSON.stringify(theme);
    return `${text.length}:${hashOf(text)}`;
}

function mixed(one: string, other: string, colors: number, from: readonly Part[], isWhole = false): void {
    const parts = Object.fromEntries(from.map((part) => [part, "other"]));
    const tag = `mix ${isWhole ? "whole " : ""}${one} ${other} ${colors} ${from.join("+") || "-"}`;
    say(tag, told(blended(lookBy(one), lookBy(other), { colors, parts }, seenOf), isWhole));
}

function together(one: string, other: string, parts: readonly Part[], isWhole = false): void {
    const tag = `join ${isWhole ? "whole " : ""}${one} ${other} ${parts.join("+") || "-"}`;
    say(tag, told(joined(lookBy(one), lookBy(other), parts), isWhole));
}

for (const [at, one] of KEYS.entries()) {
    for (const other of KEYS.slice(at)) {
        say(`alike ${one} ${other}`, likeness(LOOKS[one], LOOKS[other], seenOf).toFixed(12));
    }
}

const SHARES = [0, 50, 100, 1, 25, 49.9, 63, 75, 99, 12.5, 88];

// Whole ones: each part alone and all of them, halfway and at the ends.
mixed("bay", "ember", 50, PARTS, true);
mixed("bay", "den", 30, ["background", "text"], true);
mixed("port", "dock", 0, ["background", "stickers"], true);
mixed("dock", "port", 70, ["bars", "files"], true);
mixed("ship", "raft", 0, ["bars", "stickers", "files"], true);
mixed("raft", "poster", 100, ["text"], true);
mixed("morning", "late", 50, ["background", "shapes"], true);
together("ship", "raft", ["bars"], true);
together("port", "dock", ["stickers", "files"], true);

// Each look with each other one, and what is mixed goes round. Each is mixed with itself too.
let nth = 0;
for (const one of KEYS) {
    for (const other of KEYS) {
        for (let time = 0; time < (isSoak ? 24 : 1); time += 1) {
            nth += 1;
            mixed(one, other, SHARES[nth % SHARES.length], freeIn((nth * 53) % 128));
        }
        if (isSoak || nth % 2 === 0) together(one, other, freeIn((nth * 29) % 128));
    }
}

// Each share and each part alone, for a few pairs.
for (const [one, other] of [["bay", "ember"], ["den", "bay"], ["port", "dock"], ["dock", "port"], ["terminal", "poster"], ["evening", "unnamed"]]) {
    for (const share of [-10, 0, 0.5, 20, 40, 49, 50, 51, 80, 100, 130]) mixed(one, other, share, []);
    for (const share of [0, 45, 100]) {
        for (const part of PARTS) mixed(one, other, share, [part]);
        mixed(one, other, share, PARTS);
    }
    for (let bits = 0; bits < (isSoak ? 128 : 16); bits += 1) {
        // The order in which the parts are named doesn't go round the parts themselves.
        const parts = freeIn(isSoak ? bits : bits * 8 + 3);
        together(one, other, bits % 2 === 1 ? parts.reverse() : parts);
    }
}

// Themes of any colors.
for (let seed = 1; seed <= (isSoak ? 3000 : 150); seed += 1) {
    mixed(`any:${seed}`, `any:${seed + 5000}`, SHARES[seed % SHARES.length], freeIn((seed * 37) % 128));
    if (seed % 3 === 0) together(`any:${seed}`, `any:${seed + 5000}`, freeIn((seed * 91) % 128));
    if (seed % 2 === 0) {
        const [one, other] = [`any:${seed}`, `any:${seed + 5000}`];
        say(`alike ${one} ${other}`, likeness(lookBy(one), lookBy(other), seenOf).toFixed(12));
    }
}

const HEADS: readonly (Partial<Theme> & { headWeight?: unknown })[] = [
    {},
    { font: "Impact" },
    { font: "Impact", headFont: "" },
    { font: "Impact", headFont: "Georgia" },
    { headFont: "impact" },
    { headFont: "Segoe UI Black" },
    { headFont: "Blackadder" },
    { headFont: "Franklin Gothic Heavy" },
    { headFont: "Impact", headWeight: "thin" },
    { headFont: "Impact", headWeight: "regular" },
    { headFont: "Impact", headWeight: "semibold" },
    { headFont: "Impact", headWeight: "heavy" },
    { headFont: "Impact", headWeight: "" },
    { headFont: "Impact", headWeight: "Thin" },
    { headFont: "Impact", headWeight: "irregularly" },
    { headFont: "Impact", headWeight: 400 },
    { headFont: "Georgia", headWeight: "heavy" },
];
for (const { headWeight, ...beside } of HEADS) {
    const theme = { ...withStyle(plain("One"), { headWeight }), ...beside };
    say(`smeared ${plainly(theme)}`, `${isSmeared({ ...theme, ...styleOf(theme) })}`);
}
