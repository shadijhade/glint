import { dice, hashOf } from "studio/making/chance.ts";
import { colorOf, type Lch } from "studio/making/color.ts";
import { arranged, HARMONIES } from "studio/making/harmony.ts";
import {
    fiveOf,
    KINDS,
    paletteFrom,
    ROLES,
    roomFor,
    USUAL,
    type Wish,
    wishOf,
} from "studio/making/palette.ts";
import { type Palette, plain, withColors } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";

/** Any five colors, also ones that nobody would choose, and any wish: as the script's own test has them. */
function anything(seed: number, isDark: boolean): { five: Lch[]; wish: Wish } {
    const { next, between, does, one } = dice(seed);
    const color = (): Lch => ({ l: next(), c: does(0.1) ? 0 : between(0, 0.35), h: between(0, 360) });
    const amount = () => (does(0.3) ? one([0, 100]) : between(0, 100));
    return {
        five: does(0.5) ? Array.from({ length: 5 }, color) : arranged(color(), one(HARMONIES)),
        wish: { isDark, tint: amount(), depth: amount(), blend: amount() },
    };
}

const written = (five: readonly Lch[]) => {
    return five
        .map((color) => `${colorOf(color)} ${color.l.toFixed(9)} ${color.c.toFixed(9)} ${color.h.toFixed(6)}`)
        .join(" | ");
};

function look(isDark: boolean, colors: Palette) {
    const seen = seenOf(withColors(plain(), isDark, colors), isDark);
    console.log(`five ${written(fiveOf(seen))}`);
    for (const side of [isDark, !isDark]) {
        const wish = wishOf(seen, side);
        console.log(`wish ${wish.isDark} ${wish.tint} ${wish.depth} ${wish.blend}`);
    }
}

for (let seed = 1; seed <= 80; seed += 1) {
    for (const isDark of [true, false]) {
        const { five, wish } = anything(seed, isDark);
        const palette = paletteFrom(five, wish);
        const text = JSON.stringify(palette);
        console.log(`palette ${seed} ${JSON.stringify(wish)} ${text.length} ${hashOf(text)}`);
        if (seed <= 3) console.log(text);
        console.log(`room ${five.map(roomFor).join(" ")}`);
        if (seed <= 24) look(isDark, palette);
    }
}

const five = arranged({ l: 0.6, c: 0.12, h: 255 }, HARMONIES[4]);
for (const { id, label, wish } of KINDS) {
    for (const isDark of [true, false]) {
        console.log(`kind ${id} ${label} ${isDark} ${JSON.stringify(paletteFrom(five, { ...USUAL, ...wish, isDark }))}`);
    }
}
console.log(ROLES.map(({ id, label }) => `${id}: ${label}`).join(", "));

const looks: readonly [isDark: boolean, colors: Palette][] = [
    [true, {}],
    [false, {}],
    [true, { window: "#0c1310", sheet: "#121b17", text: "#e6efe6", accent: "#ffab45", folder: "#e8823a" }],
    [true, { window: "#0c3663", sheet: "#0d3b6c", text: "#e3efff", accent: "#ff8371", folder: "#e3efff" }],
    [false, { window: "#f0e7d5", sheet: "#f3ebdb", text: "#23272b", accent: "#b3321f", folder: "#23272b" }],
    [false, { window: "#d9f2e0 to #fff4c9", sheet: "#fafff8", accent: "#336a33", folder: "#c4683f" }],
];
for (const [isDark, colors] of looks) look(isDark, colors);
