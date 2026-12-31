import { dice, hashOf } from "studio/making/chance.ts";
import { colorOf, strongest } from "studio/making/color.ts";
import { colorAt, drawnWheel, placeOf } from "studio/making/wheel.ts";

const throws = dice(31);
for (let time = 0; time < 200; time += 1) {
    const [l, h] = [throws.between(0.05, 0.98), throws.between(-360, 720)];
    const c = strongest(l, h) * throws.between(0, 1.2);
    const { across, down } = placeOf({ l, c, h });
    console.log(`place ${across.toFixed(12)} ${down.toFixed(12)}`);
    const [x, y] = [throws.between(-0.3, 1.3), throws.between(-0.3, 1.3)];
    const at = colorAt(x, y, l);
    console.log(`color ${colorOf(at)} ${at.l} ${at.c.toFixed(12)} ${at.h.toFixed(9)}`);
}
const places = [
    [0.5, 0.5],
    [1, 0.5],
    [0.5, 0],
    [0, 0.5],
    [0.5, 1],
    [0, 0],
    [1, 1],
    [0.75, 0.25],
    [NaN, 0.5],
    [Infinity, 0.5],
    [0.5, -Infinity],
];
for (const [x, y] of places) {
    const at = colorAt(x, y, 0.6);
    console.log(`at ${at.l} ${at.c} ${at.h}`);
}
const wheels = [
    [1, 0.5],
    [2, 0.5],
    [3, 0.7],
    [7, 0.61],
    [16, 0.2],
    [61, 0.9],
    [120, 0.7],
    [200, 0.45],
];
for (const [size, l] of wheels) {
    const { data, width, height } = drawnWheel(size, l);
    const text = Array.from(data).join(",");
    console.log(`wheel ${size} ${l} ${width} ${height} ${data.length} ${hashOf(text)}`);
    if (size <= 7) console.log(text);
}
