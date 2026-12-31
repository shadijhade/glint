// What the scripts for the pad of pixels share: a pad as a short text, and pads and pictures that dice throw.

import { dice, hashOf } from "studio/making/chance.ts";
import type { Pixels } from "studio/making/photo.ts";
import type { Ink, Pad } from "studio/making/pixels/pad.ts";

/** The letter for the ink with this number among those of a pad. */
const letterOf = (nth: number): string =>
    nth < 26 ? String.fromCharCode(97 + nth) : nth < 52 ? String.fromCharCode(39 + nth) : `{${nth}}`;

/** A pad as a short text: its size, its inks in the order in which they come, and a letter for each cell. */
export function textOf(pad: Pad | undefined): string {
    if (!pad) return "none";
    const inks: Ink[] = [];
    const letters = pad.cells.map((ink) => {
        if (ink === undefined) return ".";
        if (!inks.includes(ink)) inks.push(ink);
        return letterOf(inks.indexOf(ink));
    });
    return `${pad.size} ${JSON.stringify(inks)} ${letters.join("")}`;
}

/** How long a text is, and what stands for it. */
export const markOf = (text: string): string => `${text.length} ${hashOf(text)}`;

/** A text with nothing in it but the letters that every file can have. */
export const plain = (text: string): string =>
    JSON.stringify(text).replace(/[\u007f-\uffff]/g, (sign) => `\\u${sign.charCodeAt(0).toString(16).padStart(4, "0")}`);

/** A pad with a few patches on it, square ones and round ones, each in one of the inks or in none. */
export function patched(size: number, inks: readonly (Ink | undefined)[], seed: number): Pad {
    const chance = dice(seed);
    const cells: (Ink | undefined)[] = Array.from({ length: size * size }, () => undefined);
    const count = chance.whole(1, 9);
    for (let nth = 0; nth < count; nth += 1) {
        const ink = chance.one(inks);
        const [left, top] = [chance.whole(0, size - 1), chance.whole(0, size - 1)];
        const [wide, high] = [chance.whole(1, size), chance.whole(1, size)];
        const isRound = chance.does(0.4);
        for (let y = top; y < Math.min(size, top + high); y += 1) {
            for (let x = left; x < Math.min(size, left + wide); x += 1) {
                const [across, down] = [2 * (x - left) + 1 - wide, 2 * (y - top) + 1 - high];
                const isOut = across * across * high * high + down * down * wide * wide > wide * wide * high * high;
                if (!(isRound && isOut)) cells[y * size + x] = ink;
            }
        }
    }
    return { size, cells };
}

/** A pad on which chance has painted each cell in one of the inks, or in none. */
export function noise(size: number, inks: readonly Ink[], seed: number): Pad {
    const chance = dice(seed);
    return { size, cells: Array.from({ length: size * size }, () => chance.one([undefined, ...inks])) };
}

/** A picture that the dice make: its size, its colors, how they lie, and a frame in which little or nothing is seen. */
export function thrown(seed: number): Pixels {
    const throws = dice(seed);
    const [width, height] = [throws.whole(1, 40), throws.whole(1, 40)];
    const [kind, count] = [throws.whole(0, 4), throws.whole(1, 5)];
    const colors: number[][] = [];
    for (let nth = 0; nth < count; nth += 1) {
        colors.push([throws.whole(0, 255), throws.whole(0, 255), throws.whole(0, 255)]);
    }
    const [left, top] = [throws.whole(0, width >> 1), throws.whole(0, height >> 1)];
    const [right, foot] = [throws.whole(width >> 1, width), throws.whole(height >> 1, height)];
    const data = new Uint8ClampedArray(width * height * 4);
    for (let at = 0; at < width * height; at += 1) {
        const [x, y] = [at % width, Math.floor(at / width)];
        const which = [
            throws.whole(0, count - 1),
            Math.floor((x * count) / width),
            Math.floor((y * count) / height),
            (x + y) % count,
            ((x >> 2) + (y >> 2)) % count,
        ][kind];
        const isIn = x >= left && x < right && y >= top && y < foot;
        const solid = isIn ? (kind === 4 ? throws.one([0, 127, 128, 200, 255]) : 255) : throws.one([0, 0, 0, 127]);
        data.set([...colors[which], solid], at * 4);
    }
    return { data, width, height };
}
