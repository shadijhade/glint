// The small drawings of what is hard to see in a look, line by line: a tag, what was asked for as JSON, and what came of
// it as JSON.

import { hashOf } from "studio/making/chance.ts";
import { type Pair, pairs } from "studio/making/check.ts";
import { alike, EYES } from "studio/making/eyes.ts";
import { alikeOf, sampleOf } from "studio/making/samples.ts";
import { seenOf } from "studio/test/seen.ts";
import { NAMES, plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));

/** What stands on the samples, one after another. */
const WORDS = [
    { text: "Files that are selected", isFromRight: false },
    { text: "A name that is much too long for the little room that there is on a sample", font: "Georgia", isFromRight: false },
    { text: NAMES[4], font: "Segoe UI", isFromRight: true },
    { text: NAMES[6], font: "Impact", isFromRight: false },
    { text: "Left <&> right", isFromRight: true },
    { text: "", font: "", isFromRight: false },
];
WORDS.forEach((words, at) => say("words", at, words));

THEMES.forEach((theme, at) => {
    const isDark = at % 2 === 1;
    const [now, then] = [seenOf(theme, isDark), seenOf(theme, !isDark)];
    const all = pairs(now).map((pair, nth): [Pair, (typeof WORDS)[number]] => [pair, WORDS[(at + nth) % WORDS.length]]);
    const drawn = all.map(([pair, words]) => sampleOf(pair, theme, [now, then], words));
    // For each pair, how long its sample is and its number.
    say("samples", [at, isDark], all.flatMap(([{ id }], nth) => [id, drawn[nth].length, hashOf(drawn[nth])]));
    if (at === 0) say("whole", [at, isDark], drawn);
    for (const { id: eye } of EYES) {
        const pairs = alike(now, eye).map(([one, other], nth) => [now[one], now[other], WORDS[nth % WORDS.length]] as const);
        const drawn = alikeOf(pairs, theme, now);
        if (at % 5 === 0) say("alike", [at, isDark, eye], [pairs.length, drawn.length, hashOf(drawn)]);
    }
});
const made = [["#ff0000", "#00ff00", WORDS[0]], ["#123456", "#654321", WORDS[2]], ["#abcdef", "#fedcba", WORDS[3]]] as const;
say("pairs", [3, true], alikeOf(made, THEMES[3], seenOf(THEMES[3], true)));
say("none", [3, false], alikeOf([], THEMES[3], seenOf(THEMES[3], false)));
