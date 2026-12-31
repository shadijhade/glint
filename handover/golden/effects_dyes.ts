// The ways in which effects change a color: what the script makes of some colors with each of them.
import { awayFrom, made, nearest, only, tinted, to } from "studio/making/effects/dyes.ts";

const COLORS = ["#000000", "#ffffff", "#808080", "#ff0000", "#00ff00", "#0000ff", "#f4b429", "#12283a", "#db2777", "#7c3aed", "#0d9488"];
const INKS = ["#0078bf", "#ff48b0", "#ff5c4d", "#ff7a2f", "#f5c400", "#00a95c", "#00838a", "#765ba7"];

const DYES = [
    made(({ l }) => ({ l: l * 0.5 })),
    made(({ c, h }) => ({ c: c * 2, h: h + 90 })),
    to(0.5, 0.1, 200),
    to(0.9, 0.02, 80, 0.5),
    to(0.2, 0.15, 300, 0.75, 0.9),
    to(1, 0, 0, 1, 0),
    tinted(60, 0.075, 0.5),
    tinted(248, 0.16, 0.45),
    only("#123456"),
];

for (const color of COLORS) {
    const dyed = DYES.map((dye) => dye(color, "window"));
    // To nine places: the last digits of a place on the wheel are those of a cube root, which isn't the same everywhere.
    const away = [0, 200, 359.5].map((h) => awayFrom(color, h).toFixed(9));
    console.log([color, ...dyed, ...away, nearest(color, INKS), nearest(color, ["#abcdef"]), nearest(color, COLORS)].join(" "));
}
