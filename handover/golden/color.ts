import { dice } from "studio/making/chance.ts";
import { changed, colorOf, hexOf, mixed, readable } from "studio/making/color.ts";
const throws = dice(11);
for (let time = 0; time < 12; time += 1) {
    const color = hexOf([throws.next(), throws.next(), throws.next()]);
    const other = colorOf({ l: throws.next(), c: throws.between(0, 0.4), h: throws.between(-90, 720) });
    const between = mixed(color, other, throws.next());
    console.log(`${color} ${other} ${between} ${readable(color, [other])} ${changed(other, (lch) => ({ h: lch.h + 137.5, c: lch.c * 0.5 }))}`);
}
