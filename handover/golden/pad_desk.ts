// What is done with a drawing of the pad: how a look has it after each of many deeds by chance, several stickers put on
// in each way, lines on the board in pieces, and the paint box.

import { dice, hashOf } from "studio/making/chance.ts";
import { BEGINS, chanceSign, MIRRORS, type Pad, SIZES, svgOf, TOOLS } from "studio/making/pixels.ts";
import { plain, styleOf, type Theme } from "studio/making/theme.ts";
import { arranged, cleared, signsByChance, WAYS } from "studio/pages/pad/arranged.ts";
import { Board, type Hand } from "studio/pages/pad/board.ts";
import { boxOf, inkColors, inksByChance, inksFor, numberAt, numberFrom, placeOf } from "studio/pages/pad/inks.ts";
import { seenAlone } from "studio/pages/pad/pictures.ts";
import * as uses from "studio/pages/pad/uses.ts";
import { seenOf } from "studio/test/seen.ts";
import { plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));
const printOf = (text: string) => [text.length, hashOf(text)];
const told = (theme: Theme) => printOf(plainly(theme));
const tried = (make: () => Theme, theme: Theme): Theme => {
    try {
        return make();
    } catch {
        return theme;
    }
};

const signs = BEGINS.map(({ id, pad }, at) => ({ name: `drawn-${id}-${(at * 7919).toString(36).padStart(4, "0")}`, pad }));
const inks = ["#1e1a2b", "@accent", "@red", "@teal", "#fff"];
for (let run = 0; run < 24; run += 1) {
    // The look of this one says how large a sticker is with a text, which the script then reckons with.
    if (run === 18) continue;
    const chance = dice(run);
    let theme: Theme = run < 12 ? plain("") : THEMES[run * 5];
    for (let step = 0; step < 60; step += 1) {
        const before = chance.one(signs);
        const drawing = chance.does(0.4) ? { ...before, pad: chanceSign(chance.whole(0, 9999), inks) } : before;
        const deed = chance.whole(0, 9);
        const isOn = chance.does(0.7);
        const icon = chance.one(uses.ICONS).name;
        const { name, pad } = drawing;
        if (deed === 0) theme = uses.withDrawing(theme, drawing);
        else if (deed === 1) theme = tried(() => uses.stuck(theme, drawing), theme);
        else if (deed === 2) theme = tried(() => uses.stuckOn(theme, name, svgOf(pad)), theme);
        else if (deed === 3) theme = uses.withSign(theme, "folderSign", drawing, isOn);
        else if (deed === 4) theme = uses.withSign(theme, "emblem", drawing, isOn);
        else if (deed === 5) theme = uses.withPattern(theme, drawing, isOn);
        else if (deed === 6) theme = uses.withIcon(theme, drawing, isOn ? icon : undefined);
        else if (deed === 7) theme = uses.withIconOf(theme, icon, isOn ? svgOf(pad) : undefined);
        else if (deed === 8) theme = uses.swept(uses.having(theme, drawing));
        else {
            const way = chance.one(WAYS);
            theme = uses.swept(isOn ? arranged(theme, way, signsByChance(step), step) : cleared(theme, way));
        }
        say("deed", [run, step], [
            deed,
            told(theme),
            uses.iconIn(theme, name) ?? null,
            uses.isPattern(theme, name),
            uses.isSign(theme, "emblem", name),
            uses.hasIcon(theme, icon),
            uses.drawingsForPad(theme).map((one) => one.name),
        ]);
    }
}

for (let seed = 0; seed < 40; seed += 1) {
    const own = { large: [["own:drawn-sign-0001", 1]] as const, small: ["own:drawn-sign-0001"], cells: SIZES[seed % 5] };
    say("signs", seed, signsByChance(seed));
    for (const way of WAYS) {
        const theme = THEMES[(seed * 3) % THEMES.length];
        const [first, second] = [signsByChance(seed), own].map((all) => arranged(theme, way, all, seed * 1.5));
        const stuck = (theme.style as { stickers?: unknown[] } | undefined)?.stickers ?? [];
        say("way", [seed, way.id], [
            styleOf(first).stickers.slice(-3),
            [first, second, cleared(first, way)].map(told),
            stuck.length,
        ]);
    }
}

const HANDS: readonly Hand[] = [...TOOLS.map(({ id }) => id), "move"];
for (let run = 0; run < 20; run += 1) {
    const chance = dice(run + 0.5);
    const board = new Board(chance.one(signs));
    for (let step = 0; step < 40; step += 1) {
        const deed = chance.whole(0, 9);
        if (deed === 0) board.goBack();
        else if (deed === 1) board.goOn();
        else if (deed === 2) board.puts(chance.one(signs).pad);
        else if (deed === 3) board.begins(chance.one(signs));
        else {
            board.hand = chance.one(HANDS);
            board.ink = chance.one(inks);
            board.mirror = chance.one(MIRRORS).id;
            const parts = chance.whole(1, 3);
            for (let part = 0; part < parts; part += 1) {
                const places = Array.from({ length: chance.whole(0, 3) }, () => [chance.next(), chance.next()] as const);
                board.draws(places, { begins: part === 0 && chance.does(0.9), ends: part === parts - 1 });
            }
        }
        const { name, pad } = board.drawing;
        say("board", [run, step], [deed, name, printOf(svgOf(pad)), board.canGoBack, board.canGoOn]);
    }
}

for (const [at, theme] of THEMES.entries()) {
    for (const isDark of at % 2 ? [false] : [true]) {
        const colors = inkColors({ theme, isDark, seen: seenOf(theme, isDark) });
        const { pad } = signs[at % signs.length];
        const all = inksFor(pad, "#ff8fb1", at % 2 ? "@accent-40" : "#abcdef");
        const text = (bytes: Uint8Array) => new TextDecoder().decode(bytes);
        say("inks", [at, isDark], [
            all.map(({ ink }) => colors(ink)).join(""),
            ["@", "@accent-40", "@nobody", "@text-7.5-9", "@window-0", "@line"].map(colors),
            inksByChance(colors),
            printOf(text(boxOf(all.map(({ ink }) => ink), colors))),
            printOf(text(seenAlone(pad as Pad, colors))),
        ]);
    }
}
for (const count of [18, 19, 28]) {
    for (let number = 0; number < count; number += 1) {
        const { across, down, step } = placeOf(number, count);
        const to = [down + step, down - step, down + 5 * step, down - 5 * step, 0, 1, 0.33, down];
        say("place", [number, count], [
            [across, down, step],
            to.map((down) => numberFrom(number, across, Math.min(1, Math.max(0, down)), count)),
            [0, 0.2, 0.5, 0.97, 1].map((part) => numberAt(part, 1 - part, count)),
        ]);
    }
}
