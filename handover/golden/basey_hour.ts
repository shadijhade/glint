import { hashOf } from "studio/making/chance.ts";
import {
    type Moment,
    NAMES,
    nameOf,
    skyAt,
    themeAt,
} from "studio/making/hour.ts";

/** The moments of a day, so many in an hour. */
const dayOf = (month: number, often: number): Moment[] =>
    Array.from({ length: 24 * often }, (_, at) => ({ hour: at / often, month }));

function skyText(moment: Moment): string {
    const { from, to, sun, isDark } = skyAt(moment);
    return `${from} ${to} ${sun} ${isDark} ${nameOf(moment)}`;
}

console.log(JSON.stringify(NAMES));
// Each quarter of an hour of the year.
for (let month = 0; month < 12; month += 1) {
    for (const moment of dayOf(month, 4)) console.log(`${month} ${moment.hour} ${skyText(moment)}`);
}
// And what stands for the hours between them, with those before and after a day.
for (let month = 0; month < 12; month += 1) {
    const all: string[] = [];
    for (let at = -32; at < 16 * 26; at += 1) all.push(skyText({ hour: at / 16 + 0.0123, month }));
    console.log(`${month} ${hashOf(all.join("\n"))}`);
}
// The names of the hours of months that no year has.
for (let month = 12; month <= 40; month += 1) {
    console.log(`${month} ${hashOf(dayOf(month, 2).map(nameOf).join("\n"))}`);
}
// The theme of each half hour, each with a seed of its own.
const moments = Array.from({ length: 12 }, (_, month) => month).flatMap((month) => dayOf(month, 2));
for (const [seed, moment] of moments.entries()) {
    const text = JSON.stringify(themeAt(moment, seed));
    console.log(`${seed} ${text.length} ${hashOf(text)}`);
    if (seed % 29 === 0) console.log(text);
}
// Many seeds at one moment, and seeds that are no small whole numbers.
const SEEDS = [...Array.from({ length: 40 }, (_, seed) => seed), 0.5, -1, 1e21, 123456789012, -0];
const AT = [[13, 3], [13, 0], [23.5, 5], [23.5, 7], [6.25, 9], [18.75, 6], [3, 11], [20.9, 2]];
for (const [hour, month] of AT) {
    const all = SEEDS.map((seed) => JSON.stringify(themeAt({ hour, month }, seed)));
    console.log(`${hour} ${month} ${hashOf(all.join("\n"))}`);
    for (const text of all.slice(0, 2)) console.log(text);
}
