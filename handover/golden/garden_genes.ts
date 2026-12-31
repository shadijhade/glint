// What each gene says about a child, a line for each time it moves: a tag, a tab, the change as JSON, a tab, and the next
// throw of the dice, which tells whether as many were thrown. The tag says which gene moves, in which look, which of the
// children it is, how wild that is, how much the gene moves, the seed of the dice, what is locked, and what was said
// before it. A number that was reckoned from a hue has nine digits after the point: the last ones differ by machine.
//
// First come the tables that the genes take from, as JSON, and what `thrown` makes of each of their texts.

import { dice, hashOf } from "studio/making/chance.ts";
import {
    type Bud,
    type Change,
    clamp,
    lookOf,
    type Orders,
    shown,
} from "studio/making/garden/bud.ts";
import { GENES } from "studio/making/garden/genes.ts";
import { BESIDE, isDrawn, valueOf } from "studio/making/garden/options.ts";
import {
    CHARACTERS,
    CORE,
    LAYOUTS,
    SCENERIES,
    SHAPES,
    thrown,
} from "studio/making/garden/together.ts";
import { OPTIONS } from "studio/making/options.ts";
import { type Part, PARTS, styleOf } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";
import { LOOKS, plainly } from "./garden_looks.ts";

const say = (tag: string, ...parts: string[]) => console.log([tag, ...parts].join("\t"));

/** A number that was reckoned, as far as machines agree on it. */
const near = (much: number) => Math.round(much * 1e9) / 1e9;

say("table sceneries", plainly(Object.entries(SCENERIES)));
say("table characters", plainly(CHARACTERS.map(({ options, colors = {}, behind, isOfNight = false }) => ({ options, colors, behind, isOfNight }))));
say("table core", plainly(CORE));
say("table shapes", plainly(SHAPES));
say("table layouts", plainly(LAYOUTS));
say("table genes", plainly(Object.entries(GENES).map(([name, { parts, often, from }]) => ({ name, parts, often, from }))));
say("table beside", plainly(Object.entries(BESIDE)));

for (const [at, options] of [...Object.values(SCENERIES), ...CHARACTERS.map((one) => one.options), ...SHAPES, ...LAYOUTS].entries()) {
    for (const seed of [1, 2, 3]) {
        const throws = dice(`${seed} ${at}`);
        say(`thrown ${seed} ${at}`, plainly(thrown(options, throws)), `${throws.next()}`);
    }
}
for (const [at, options] of ["a:-5", "a:1-2-3", "a:x-3", "a:3-x", "a:false|false", "a:0x10", "a: b:", "a:5-2", "a:1.5-4", "a:_", "a:7_"].entries()) {
    const throws = dice(`odd ${at}`);
    say(`odd ${at}`, plainly([options, thrown(options, throws)]), `${throws.next()}`);
}

for (const [value, least, most] of [[5, 0, 1], [-5, 0, 1], [0.5, 0, 1], [3, 5, 1], [0, 5, 1], [Number.NaN, 0, 1], [1, 1, 1]]) {
    say(`clamp ${value} ${least} ${most}`, `${clamp(value, least, most)}`);
}

// What each look says for each option, what is drawn in it, and the colors that are shown of it.
const KEYS = [...Object.keys(OPTIONS), ...Object.keys(BESIDE), "stickers", "drawings", "nothing", "mode", "light"];
for (const [key, theme] of Object.entries(LOOKS)) {
    say(`values ${key}`, plainly(KEYS.map((option) => valueOf(theme, option))));
    const { drawings } = styleOf(theme);
    say(`drawn ${key}`, PARTS.filter((part) => isDrawn(part, drawings)).join(" "));
    const [seen, own] = [lookOf(theme, seenOf), lookOf(theme)];
    say(`looks ${key}`, ...[shown(seen), ...seen.seen, shown(own), ...own.seen].map((all) => `${hashOf(JSON.stringify(all))}`));
}

/** The orders of the garden, from a seed of their own. There are fourteen ways, which no gene asks for. */
function ordersOf(seed: number): Orders {
    const throws = dice(seed);
    return {
        genes: throws.mixed(Object.keys(GENES)),
        characters: throws.mixed(CHARACTERS),
        sceneries: throws.mixed(Object.keys(SCENERIES)),
        layouts: throws.mixed(LAYOUTS),
        ways: throws.mixed(Array.from({ length: 14 }, () => [])),
        turn: throws.next(),
    };
}

/** What was said about a child before a gene moves. */
const BEFORE: Readonly<Record<string, () => Change>> = {
    nothing: () => ({ colors: still(), isTurned: false, isOther: false, options: {} }),
    much: () => ({
        colors: { turn: 12, apart: 3, warmth: 0.5, light: -0.25, tint: 0.125, strength: 1, contrast: -1 },
        blend: "none",
        isTurned: true,
        isOther: true,
        options: { corners: "full", scene: "peaks", glowStrength: 7, sheet: "open", film: "grain" },
        world: { day: "none", night: "snow", glow: 25 },
    }),
    tint: () => ({ colors: { ...still(), tint: 2 }, isTurned: false, isOther: false, options: { sheet: "card" } }),
};
const still = () => ({ turn: 0, apart: 0, warmth: 0, light: 0, tint: 0, strength: 0, contrast: 0 });

function written({ colors, blend, isTurned, isOther, options, world }: Change): string {
    const { turn, apart, warmth, light, tint, strength, contrast } = colors;
    return plainly({
        colors: [near(turn), apart, warmth, light, tint, strength, contrast],
        blend: blend && blend !== "none" ? [blend.by, blend.light, blend.at] : blend,
        isTurned,
        isOther,
        options,
        world: world && [world.day, world.night, world.glow, world.guest ?? null],
    });
}

const LOCKED: readonly (readonly Part[])[] = [[], ["background"], ["colors"], ["text"], ["shapes", "stickers"], ["background", "colors", "files"]];
const MUCH = [0.12, 0.4, 0.55, 0.66, 0.73, 0.85, 1];
let count = 0;
for (const [gene, { move }] of Object.entries(GENES)) {
    // The genes that only throw dice are told soon.
    const isSmall = ["partner", "warmth", "strength", "contrast"].includes(gene);
    for (const [at, [key, theme]] of Object.entries(LOOKS).entries()) {
        if (isSmall && at % 8 !== 0) continue;
        for (const [nth, much] of MUCH.entries()) {
            if ((at + nth) % 3 !== 0 && !isSmall) continue;
            const [wild, locked] = [[0.2, 0.5, 0.7, 1][(at + nth) % 4], LOCKED[count % LOCKED.length]];
            const before = Object.keys(BEFORE)[count % 5 === 4 ? 1 : count % 11 === 3 ? 2 : 0];
            const which = nth + at * 3;
            count += 1;
            const throws = dice(`gene ${count}`);
            const change = BEFORE[before]();
            const bud: Bud = {
                look: lookOf(theme, seenOf),
                parents: [theme],
                nth: which,
                wild,
                free: PARTS.filter((part) => !locked.includes(part)),
                throws,
                orders: ordersOf(at),
            };
            move(change, much, bud);
            const tag = [gene, key, which, wild, much, count, at, locked.join("+") || "-", before].join(" ");
            say(`gene ${tag}`, written(change), `${throws.next()}`);
        }
    }
}
