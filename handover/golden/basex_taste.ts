// What taste.ts makes of answers, line by line: a tag, a tab, and what was found. The "traits" lines are what the looks
// of the script's own test are like, each number as the script has it to the last digit; all lines after them are about
// these looks. A number that was reckoned has twelve digits after the point: the last ones of a power differ by machine.

import { dice } from "studio/making/chance.ts";
import { TAGS } from "studio/making/fits.ts";
import { children } from "studio/making/garden.ts";
import { themeAt } from "studio/making/hour.ts";
import {
    answered,
    bestOf,
    liking,
    refused,
    tagsOf,
    type Taste,
    type Traits,
    traitsOf,
    twoOf,
    UNKNOWN,
    usualOf,
} from "studio/making/taste.ts";
import type { Theme } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";

/** As JSON in the letters of English alone, so that no editor takes a sign in it for the end of a line. */
const plainly = (value: unknown) =>
    JSON.stringify(value).replace(/[^\x20-\x7e]/g, (sign) => `\\u${sign.charCodeAt(0).toString(16).padStart(4, "0")}`);

const say = (tag: string, ...parts: string[]) => console.log([tag, ...parts].join("\t"));

const exactly = (traits: Traits) =>
    Object.entries(traits)
        .map(([name, much]) => `${name}=${much}`)
        .join(" ");
const nearly = (traits: Traits) =>
    Object.entries(traits)
        .map(([name, much]) => `${name}=${much.toFixed(12)}`)
        .join(" ");
const shown = ({ likes, asked, answers }: Taste) => `${answers} ## ${nearly(likes)} ## ${nearly(asked)}`;

/** The looks of the script's test: some that differ as much as those that Glint thinks up. */
const themes: Theme[] = Array.from({ length: 30 }, (_, seed) => {
    const throws = dice(seed);
    const sky = themeAt({ hour: throws.between(0, 24), month: throws.whole(0, 11) }, seed);
    return [sky, ...children([sky], { count: 5, seed, wild: 100, locked: [], seen: seenOf })];
}).flat();
const all = themes.map((theme) => {
    const isDark = theme.mode === "dark";
    return traitsOf(theme, isDark, seenOf(theme, isDark));
});

// Some of the looks themselves, so that what they are like is found here from the theme too.
for (const at of [0, 1, 2, 3, 6, 7, 13, 20, 26, 33, 47, 59, 61, 90, 121, 150, 179]) {
    say("sky", plainly(themes[at]), nearly(all[at]));
}

for (const traits of all) say("traits", exactly(traits));
say("usual", nearly(usualOf(all)));
say("usual of none", nearly(usualOf([])));
say("two of none", twoOf(UNKNOWN, []).join(" "), twoOf(UNKNOWN, all.slice(0, 1)).join(" "));

let taste = UNKNOWN;
for (let round = 0; round < 14; round += 1) {
    const some = all.slice(round * 11, round * 11 + 24);
    const [one, other] = twoOf(taste, some);
    const left = [some[one], some[other], some[(one + 3) % some.length]];
    taste = round % 4 === 3 ? refused(taste, left, usualOf(some)) : answered(taste, some[one], some[other]);
    say(`round ${round}`, `${one} ${other}`, shown(taste));
    say(`best ${round}`, bestOf(taste, all, 6).join(" "), bestOf(taste, some, 30).join(" "), bestOf(taste, some, 0).join(" "));
    say(`tags ${round}`, tagsOf(taste, TAGS).join(" "), tagsOf(taste, Object.keys(all[0]).reverse()).join(" "));
    say(`liking ${round}`, all.slice(round, round + 6).map((traits) => liking(taste, traits).toFixed(12)).join(" "));
}

// Looks that say less than others, and a taste that knows less than it is asked.
const less: Traits[] = [{ light: 1, warm: 0.5 }, { light: 0.25 }, { warm: 0.75, cold: 1, light: 0 }, {}];
for (const [at, one] of less.entries()) {
    for (const [to, other] of less.entries()) {
        const after = answered(taste, one, other);
        const likings = [liking(after, one), liking(after, all[0])].map((much) => much.toFixed(12));
        say(`less ${at} ${to}`, shown(answered(UNKNOWN, one, other)), likings.join(" "));
    }
}
say("usual of less", nearly(usualOf(less)), nearly(usualOf([less[1], less[0]])));
say("two of less", twoOf(taste, less).join(" "), twoOf(UNKNOWN, less).join(" "), twoOf(answered(UNKNOWN, less[0], less[1]), less).join(" "));
say("best of less", bestOf(taste, less, 4).join(" "), bestOf(answered(UNKNOWN, less[0], less[2]), less, 3).join(" "));
const odd: Taste = { likes: { light: 0.25, dark: 0.2499, warm: 3, cold: 3, calm: -1, neon: 0.5, space: 0.5, cute: 9 }, asked: {}, answers: 2 };
say("tags of odd", tagsOf(odd, TAGS).join(" "), tagsOf(odd, ["cold", "warm", "x", "neon", "space", "light"]).join(" "));

/** The script's own test: after eight answers the looks for somebody are more to their taste than most. */
const ranks = Array.from({ length: 40 }, (_, person) => {
    const throws = dice(`person ${person}`);
    const wants = throws.mixed(Object.keys(all[0])).slice(0, 5);
    const own: Taste = { ...UNKNOWN, likes: Object.fromEntries(wants.map((trait, at) => [trait, at % 2 ? -1 : 1])) };
    let taste = UNKNOWN;
    for (let round = 0; round < 8; round += 1) {
        const some = throws.mixed(all).slice(0, 24);
        const [one, other] = twoOf(taste, some).map((at) => some[at]);
        taste = liking(own, one) > liking(own, other) ? answered(taste, one, other) : answered(taste, other, one);
    }
    const likings = all.map((traits) => liking(own, traits));
    const best = bestOf(taste, all, 6).map((at) => likings[at]);
    return best.reduce((sum, one) => sum + likings.filter((other) => other <= one).length / all.length / 6, 0);
});
const middle = ranks.reduce((sum, rank) => sum + rank, 0) / ranks.length;
say("people", middle.toFixed(12), ranks.map((rank) => rank.toFixed(12)).join(" "));
