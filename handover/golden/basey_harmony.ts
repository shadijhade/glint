import { dice, hashOf } from "studio/making/chance.ts";
import { colorOf, type Lch, strongest } from "studio/making/color.ts";
import {
    arranged,
    brightest,
    HARMONIES,
    moved,
    nearest,
    standing,
    strengthOf,
} from "studio/making/harmony.ts";

const written = (points: readonly Lch[]) => {
    return points.map((point) => `${colorOf(point)} ${point.l} ${point.c} ${point.h}`).join(" | ");
};

const throws = dice(21);
for (let time = 0; time < 24; time += 1) {
    const [l, h] = [throws.between(0.1, 0.95), throws.between(-90, 450)];
    const c = strongest(l, h) * throws.between(0, 1);
    const first = { l, c, h };
    const lines: string[] = [];
    const say = (line: string) => lines.push(line);
    say(`first ${written([first])} ${strengthOf(first)} ${brightest(h)}`);
    for (const harmony of HARMONIES) {
        const five = arranged(first, harmony);
        say(`${harmony.id} arranged ${written(five)}`);
        say(`${harmony.id} nearest ${nearest(five).id}`);
        const which = throws.whole(0, 4);
        const to = { c: throws.between(0, 0.3), h: throws.between(-360, 720) };
        const after = moved(five, which, to, harmony);
        say(`${harmony.id} moved ${which} ${written(after)}`);
        const other = HARMONIES[throws.whole(0, HARMONIES.length - 1)];
        const stood = standing(after, which, other);
        say(`${harmony.id} standing ${other.id} ${written(stood)}`);
        say(`${harmony.id} nearest ${nearest(after).id}`);
    }
    // The first two whole, and of the others what stands for them.
    console.log(time < 2 ? lines.join("\n") : `${lines.length} lines ${hashOf(lines.join("\n"))}`);
}
