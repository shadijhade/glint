// The five handles of the wheel over many themes: where they are, where they go when one is dragged, made lighter, ruled
// or thrown, and what each look becomes by them.

import { dice, hashOf } from "studio/making/chance.ts";
import { HARMONIES } from "studio/making/harmony.ts";
import { KINDS } from "studio/making/palette.ts";
import type { Theme } from "studio/making/theme.ts";
import {
    dragged,
    type Handles,
    handlesOf,
    inKind,
    painted,
    relit,
    ruled,
    thrown,
    withOwn,
} from "studio/pages/colors/handles.ts";
import { seenOf } from "studio/test/seen.ts";
import { plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));
const printOf = (text: string) => [text.length, hashOf(text)];
const told = (theme: Theme) => printOf(plainly(theme));
const placed = ({ five, from, wish, held, harmony }: Handles) => printOf(plainly({ five, from, wish, held, by: harmony.id }));

/** A handle that stands where it stood hasn't moved, whichever object of the script's says where it is. */
function settled(handles: Handles): Handles {
    const { five, own } = handles;
    const isThere = (at: number) => plainly(five[at]) === plainly(own?.five[at]);
    return { ...handles, five: five.map((color, at) => (own && isThere(at) ? own.five[at] : color)) };
}

const RULES = HARMONIES.filter(({ turns }) => turns.length > 0);

for (let number = 0; number < THEMES.length; number += 1) {
    const theme = THEMES[number];
    for (const isDark of [false, true]) {
        const first = handlesOf(theme, isDark, seenOf(theme, isDark));
        const chance = dice(number * 2 + Number(isDark));
        let handles = first;
        const made: unknown[] = [[first.harmony.id, placed(first), told(painted(theme, first))]];
        for (let step = 0; step < 10; step += 1) {
            const deed = chance.whole(0, 9);
            if (deed < 5) {
                handles = dragged(handles, chance.whole(0, 4), chance.between(0, 1), chance.between(0, 1));
            } else if (deed === 5) handles = relit(handles, chance.between(0.05, 0.97));
            else if (deed === 6) handles = ruled(handles, chance.one(RULES));
            else if (deed === 7) handles = thrown(handles, chance.whole(0, 99999));
            else if (deed === 8) handles = inKind(handles, chance.one(KINDS));
            else handles = withOwn(handles, painted(theme, handles));
            const id = chance.does(0.2) ? chance.one(HARMONIES).id : handles.harmony.id;
            handles = settled({ ...handles, harmony: HARMONIES.find((one) => one.id === id)! });
            made.push([deed, placed(handles), told(painted(theme, handles))]);
        }
        say("handles", [number, isDark], made);
    }
}
