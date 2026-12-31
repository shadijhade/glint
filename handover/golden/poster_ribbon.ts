// The ribbon of all looks, line by line: a tag, what was asked for as JSON, and what came of it as JSON.

import { hashOf } from "studio/making/chance.ts";
import { type Moment } from "studio/making/history.ts";
import { barAt, ribbonOf } from "studio/making/ribbon.ts";
import { seenOf } from "studio/test/seen.ts";
import { plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));

/** So many moments, each with the next theme from the first on. Every third is dark, and every fourth is kept. */
const momentsOf = (count: number, first: number): Moment[] =>
    Array.from({ length: count }, (_, at) => ({
        id: at + 1,
        theme: THEMES[(first + at) % THEMES.length],
        isDark: at % 3 === 2,
        label: "",
        at: 0,
        ...(at % 4 === 1 ? { isKept: true } : at % 4 === 2 ? { isKept: false } : {}),
    }));

for (const [count, first, here] of [[0, 0, 0], [1, 0, 1], [2, 3, 1], [3, 6, 9], [5, 40, 5], [7, 60, 3]]) {
    for (const isFromRight of [false, true]) {
        const seen = seenOf(THEMES[first], isFromRight);
        say("ribbon", [count, first, here, isFromRight], ribbonOf(momentsOf(count, first), here, seen, isFromRight));
    }
}
for (const [count, first, here] of [[13, 0, 4], [40, 20, 40], [79, 0, 80], [80, 0, 1], [150, 5, 77], [320, 0, 300], [1000, 0, 999]]) {
    for (const isFromRight of [false, true]) {
        const made = ribbonOf(momentsOf(count, first), here, seenOf(THEMES[first], isFromRight), isFromRight);
        say("print", [count, first, here, isFromRight], [made.length, hashOf(made)]);
    }
}
for (const count of [1, 2, 3, 7, 320]) {
    for (const isFromRight of [false, true]) {
        const places = [-1, 0, 0.1, 1 / 3, 0.4999, 0.5, 2 / 3, 0.9998, 0.9999, 1, 5];
        say("bar", [count, isFromRight, places], places.map((across) => barAt(across, count, isFromRight)));
    }
}
