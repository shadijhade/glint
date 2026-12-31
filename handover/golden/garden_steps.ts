// The steps on the way to a child, each for itself, a line for each time: a tag, a tab, and what came out. A theme is told
// by the length of its JSON and by a number that stands for it; those with "whole" in their tag are JSON.
//
// - "far": whether a turn is far.
// - "colors": a look with all its colors moved by this shift, and with this second color of its window.
// - "drawings": its own drawings turned so far, in the parts that are free.
// - "settled": any theme without what can't be together, where its parent is another one or itself.
// - "dressed": a look with any options, in another world or not.
// - "rule": a theme that has exactly one thing that can't be together, and what becomes of it.

import { type Dice, dice, hashOf } from "studio/making/chance.ts";
import {
    type Blend,
    type Change,
    lookOf,
    type Options,
    type Shift,
    type World,
} from "studio/making/garden/bud.ts";
import {
    drawingsTurned,
    isFar,
    recolored,
} from "studio/making/garden/colors.ts";
import { dressed, settled } from "studio/making/garden/options.ts";
import { CHARACTERS, LAYOUTS, SCENERIES, thrown } from "studio/making/garden/together.ts";
import {
    type Part,
    PARTS,
    plain,
    type Theme,
    withStyle,
} from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";
import { anyTheme, LOOKS, plainly } from "./garden_looks.ts";

const say = (tag: string, made: string) => console.log(`${tag}\t${made}`);

/** What a step makes, or "throws" where the script stops at it. */
function made(step: () => Theme): string {
    try {
        const text = JSON.stringify(step());
        return `${text.length}:${hashOf(text)}`;
    } catch {
        return "throws";
    }
}

for (const turn of [0, 25, 25.0001, -25, -26, 180]) say(`far ${turn}`, `${isFar(turn)}`);

const STILL: Shift = { turn: 0, apart: 0, warmth: 0, light: 0, tint: 0, strength: 0, contrast: 0 };

/** A shift that has some of all that one can have. */
function anyShift(throws: Dice): Shift {
    const some = (least: number, most: number) => {
        const is = throws.does(0.55);
        const much = throws.between(least, most);
        return is ? much : 0;
    };
    return {
        turn: some(-200, 200),
        apart: some(-180, 180),
        warmth: some(-1.8, 1.8),
        light: some(-1.5, 1.5),
        tint: some(-1.5, 2.4),
        strength: some(-1, 1.2),
        contrast: some(-1.3, 1.3),
    };
}

function anyBlend(throws: Dice): Blend | "none" | undefined {
    const kind = throws.whole(0, 4);
    const by = throws.between(-100, 100);
    const light = throws.between(-0.1, 0.1);
    const at = throws.one([180, 135, 160, 90, 225, 200, 0, -45]);
    return kind === 0 ? "none" : kind === 1 ? { by, light, at } : undefined;
}

/** The parts that a number says are free. */
const freeIn = (bits: number) => PARTS.filter((_, at) => (bits >> at) % 2 === 1);

let nth = 0;
for (const [key, theme] of Object.entries(LOOKS)) {
    const look = lookOf(theme, seenOf);
    say(`colors ${key} still`, made(() => recolored(look, STILL)));
    // Each thing alone, one way and the other.
    for (const [name, much] of [["turn", 90], ["turn", -14], ["apart", 60], ["warmth", 1.5], ["warmth", -1.5], ["light", 1.2], ["light", -1.2], ["tint", 1.4], ["tint", -1.4], ["strength", 0.9], ["strength", -0.9], ["contrast", 1.2], ["contrast", -1.2]] as const) {
        say(`colors ${key} ${name} ${much}`, made(() => recolored(look, { ...STILL, [name]: much })));
    }
    say(`colors ${key} blend`, made(() => recolored(look, STILL, { by: 40, light: 0.05, at: 135 })));
    say(`colors ${key} gone`, made(() => recolored(look, STILL, "none")));
    for (let time = 0; time < 5; time += 1) {
        nth += 1;
        const throws = dice(`colors ${nth}`);
        const [shift, blend] = [anyShift(throws), anyBlend(throws)];
        say(`colors ${key} any ${nth}`, made(() => recolored(look, shift, blend)));
    }
    for (const [turn, bits] of [[0, 127], [70, 127], [-150, 127], [33, nth % 128], [120, (nth * 37) % 128]]) {
        say(`drawings ${key} ${turn} ${bits}`, made(() => drawingsTurned(theme, turn, freeIn(bits))));
    }
}

/** Any options that go together, and some that don't. */
function anyOptions(throws: Dice): Options {
    const said: Options = {};
    if (throws.does(0.6)) Object.assign(said, thrown(throws.one(CHARACTERS).options, throws));
    if (throws.does(0.5)) Object.assign(said, thrown(throws.one(LAYOUTS), throws));
    if (throws.does(0.5)) {
        const { day, night, hue, guest, ...scenery } = thrown(throws.one(Object.values(SCENERIES)), throws);
        Object.assign(said, scenery);
    }
    if (throws.does(0.2)) said.stripes = true;
    if (throws.does(0.2)) Object.assign(said, { scene: "none", sceneStrength: "", glowStrength: 50, headBand: true });
    return said;
}

function anyWorld(throws: Dice): World | undefined {
    const is = throws.does(0.6);
    const day = throws.one(["none", "none", "snow", "rain", "petals"]);
    const night = throws.one(["none", "stars", "snow", "rain", "code"]);
    const glow = throws.one([0, 25, 40, -25, -40]);
    const guest = throws.one([undefined, "fox", "hot-air-balloon"]);
    return is ? { day, night, glow, guest } : undefined;
}

for (const [at, [key, theme]] of Object.entries(LOOKS).entries()) {
    for (let time = 0; time < 7; time += 1) {
        const seed = at * 10 + time;
        const throws = dice(`dressed ${seed}`);
        const change: Change = { colors: STILL, isTurned: false, options: anyOptions(throws), world: anyWorld(throws), isOther: throws.does(0.4) };
        const free = time < 3 ? [...PARTS] : freeIn(throws.whole(0, 127));
        const tag = `${key} ${seed} ${free.join("+") || "-"}`;
        if (time === 0 && at % 6 === 0) say(`dressed whole ${tag}`, plainly(dressed(theme, change, free)));
        else say(`dressed ${tag}`, made(() => dressed(theme, change, free)));
        // What a child is then settled to, beside its parent.
        say(`both ${tag}`, made(() => settled(dressed(theme, change, free), [theme], free)));
    }
}

for (let seed = 1; seed <= 260; seed += 1) {
    const [theme, parent] = [anyTheme(seed), anyTheme(seed + 1000)];
    const free = seed % 3 === 0 ? freeIn((seed * 29) % 128) : [...PARTS];
    const tag = `${seed} ${free.join("+") || "-"}`;
    say(`settled ${tag}`, [
        made(() => settled(theme, [], free)),
        made(() => settled(theme, [parent], free)),
        made(() => settled(theme, [parent, theme], free)),
    ].join(" "));
}

const STRONG = { window: "#e05a2b", sheet: "#fffdf8" };
const FRAMED = { window: "#1a1410", sheet: "#fffdf8" };
const WOOD = { sheet: "#fffaf0", card: "#7a5230" };
const ART = { head: "<svg><path fill='#123456'/></svg>" };
/** What can't be together, rule by rule, and what only looks like it. */
const TOGETHER: readonly (Record<string, unknown> & { beside?: Partial<Theme> })[] = [
    { lines: "none", depth: "none" },
    { lines: "none" },
    { rows: "ruled", lines: "none" },
    { sheet: "open", light: STRONG },
    { sheet: "open", light: FRAMED },
    { sheet: "open", dark: { window: "#f5f0e6", sheet: "#201a14" } },
    { sheet: "open", dark: STRONG },
    { seeThrough: 16, light: STRONG },
    { seeThrough: 15, light: STRONG },
    { light: FRAMED },
    { seeThrough: "80", light: FRAMED },
    { light: { sheet: "#ffd23f" } },
    { rows: "cards", light: { sheet: "#ffd23f" } },
    { rows: "cards", light: WOOD },
    { rows: "cards", dark: { sheet: "#101010", card: "#777777" } },
    { tiles: "polaroid", light: WOOD },
    { tiles: "card", dark: { sheet: "#101010", card: "#777777" } },
    { tiles: "shelf", light: WOOD },
    { sheet: "open", tabs: "folder" },
    { film: "scan" },
    { film: "scan", beside: { mode: "dark" } },
    { film: "vignette", beside: { mode: "dark" }, dark: { window: "#f5f0e6", sheet: "#201a14" } },
    { film: "grain" },
    { scene: "clouds" },
    { scene: "clouds", glowStrength: 45 },
    { scene: "clouds", glowStrength: 46 },
    { pattern: "own", patternStrength: 80, sheet: "islands" },
    { pattern: "own", patternStrength: 80, sheet: "islands", tabs: "top" },
    { pattern: "own", patternStrength: 80 },
    { pattern: "own" },
    { pattern: "own", patternStrength: 45 },
    { pattern: "dots", patternStrength: 80 },
    { barShape: "flat", barFill: "ink" },
    { barShape: "flat" },
    { barShape: "strip", barFill: "ink" },
    { beside: { headFont: "Impact" } },
    { beside: { font: "Segoe UI BLACK" } },
    { beside: { font: "Impact", headFont: "Georgia" } },
    { headWeight: "heavy", beside: { headFont: "Heavy Data" } },
    { headWeight: "regular", beside: { headFont: "Impact" } },
    { headWeight: "thin", beside: { headFont: "Impact" } },
    { head: "small", drawings: ART },
    { head: "small" },
    { headAlign: "center", drawings: ART },
    { headAlign: "center", drawings: { "head-dark": ART.head } },
    { headAlign: "center", drawings: { "head-moon": ART.head } },
    { headCover: "scene" },
    { headCover: "scene", scene: "peaks" },
    { headCover: "scene", scene: "reef" },
    { headCover: "scene", scene: "peaks", light: { head: "#ff0000" } },
    { headCover: "scene", scene: "peaks", dark: { head: "#ff0000" }, drawings: ART },
    { headCover: "scene", drawings: ART },
    { headCover: "scene", scene: "none" },
    { glowFrom: "own", dark: { glow: "#aacc33" } },
    { glowFrom: "own", dark: { glow: "#aacc33", window: "#2a1a10" } },
    { glowFrom: "own", dark: { glow: "#33cc66", window: "#2a1a10" } },
    { glowFrom: "own", dark: { glow: "#33cc66" } },
    { glowFrom: "own", dark: { accent: "#ccdd33 to #55bb22 at 40" } },
    { glowFrom: "accent", dark: { accent: "#aacc33", glow: "#ff0000" } },
    { glowFrom: "accent" },
    { glowFrom: "own", dark: { glow: "#3366ff to #3366ff at 20" } },
    { glowFrom: "place", dark: { glow: "#aacc33" } },
];
for (const [at, { beside = {}, ...style }] of TOGETHER.entries()) {
    const theme: Theme = JSON.parse(JSON.stringify({ ...withStyle(plain("One"), style), ...beside }));
    for (const [bits, parents] of [[127, []], [127, [plain()]], [127, [theme]], [1, []], [2, []], [4, []], [8, []], [16, []], [32, []]] as const) {
        const free: readonly Part[] = freeIn(bits);
        const isWhole = bits === 127 && parents.length === 0;
        const tag = `rule ${isWhole ? "whole " : ""}${at} ${free.join("+")} ${parents.length > 0 ? (parents[0] === theme ? "itself" : "plain") : "-"}`;
        if (isWhole) say(tag, `${plainly(theme)}\t${plainly(settled(theme, parents, free))}`);
        else say(tag, made(() => settled(theme, parents, free)));
    }
}
