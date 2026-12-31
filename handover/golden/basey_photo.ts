import { dice, hashOf } from "studio/making/chance.ts";
import { colorOf } from "studio/making/color.ts";
import {
    type Main,
    mainColors,
    type Pixels,
    READINGS,
} from "studio/making/photo.ts";

type Pixel = readonly number[];

/** A picture of so many pixels, each as `paint` says. */
function picture(width: number, height: number, paint: (x: number, y: number) => Pixel): Pixels {
    const data = new Uint8ClampedArray(width * height * 4);
    for (let at = 0; at < width * height; at += 1) data.set(paint(at % width, Math.floor(at / width)), at * 4);
    return { data, width, height };
}

const AIR: Pixel = [255, 0, 255, 0];
const RED: Pixel = [214, 32, 24, 255];

const isBoat = (x: number, y: number) => x >= 56 && x < 64 && y >= 50 && y < 54;
const sea = picture(120, 90, (x, y) => (isBoat(x, y) ? RED : [150 - y, 156 - y, 160 - y, 255]));
const poster = picture(120, 90, (x, y) =>
    y < 20 ? AIR : x < 60 ? [240, 232, 214, 255] : x < 100 ? [30, 78, 156, 255] : RED,
);
const noise = () => {
    const { whole } = dice(3);
    return picture(120, 90, () => [whole(0, 255), whole(0, 255), whole(0, 255), 255]);
};

/** A picture that the dice make: its size, its kind and its colors, and then each pixel from the top left. */
function thrown(seed: number): Pixels {
    const throws = dice(seed);
    const [width, height] = [throws.whole(1, 48), throws.whole(1, 40)];
    const [kind, count] = [throws.whole(0, 5), throws.whole(1, 6)];
    const colors: number[][] = [];
    for (let nth = 0; nth < count; nth += 1) {
        colors.push([throws.whole(0, 255), throws.whole(0, 255), throws.whole(0, 255)]);
    }
    const band = (at: number, all: number) => colors[Math.floor((at * count) / all)];
    return picture(width, height, (x, y) => {
        if (kind === 0) return [throws.whole(0, 255), throws.whole(0, 255), throws.whole(0, 255), 255];
        if (kind === 1) return [...band(x, width), 255];
        if (kind === 2) {
            // From the first color to the second across, and to the third down.
            const [one, two, three] = [colors[0], colors[1 % count], colors[2 % count]];
            const part = (part: number) => {
                const across = Math.floor((one[part] * (width - x) + two[part] * x) / width);
                return Math.floor((across * (height - y) + three[part] * y) / height);
            };
            return [part(0), part(1), part(2), 255];
        }
        if (kind === 3) return [...band(y, height).map((part) => part + throws.whole(-4, 4)), 255];
        if (kind === 4) {
            // Bands with a soft edge from each to the next.
            const far = Math.floor((x * count * 8) / width);
            const [from, to] = [colors[Math.floor(far / 8) % count], colors[(Math.floor(far / 8) + 1) % count]];
            const step = Math.max(0, (far % 8) - 4);
            const part = (part: number) => Math.floor((from[part] * (4 - step) + to[part] * step) / 4);
            return [part(0), part(1), part(2), 255];
        }
        return [...band(x, width), throws.one([0, 127, 128, 255])];
    });
}

const textOf = (make: (colors: readonly Main[], name: string) => unknown, colors: readonly Main[], name: string) =>
    JSON.stringify(make(colors, name));

/** How long each way's theme of these colors is as a text, and what stands for it. */
function marks(colors: readonly Main[], name: string): string {
    return READINGS.map(({ make }) => {
        const text = textOf(make, colors, name);
        return `${text.length} ${hashOf(text)}`;
    }).join(" ");
}

function report(name: string, pixels: Pixels): void {
    for (const most of [6, 3, 1, 0, 12]) console.log(`${name} ${most} ${JSON.stringify(mainColors(pixels, most))}`);
    console.log(`${name} ${marks(mainColors(pixels), name)}`);
}

/** Up to six colors, some of them grays, black or white. */
function anyColors(seed: number): Main[] {
    const { next, whole, does } = dice(seed);
    return Array.from({ length: whole(0, 6) }, () => ({
        color: colorOf({ l: next() * 1.2 - 0.1, c: does(0.3) ? 0 : next() * 0.3, h: next() * 360 }),
        share: next(),
    }));
}

/** Lists of colors that a picture could hardly have. */
const ODD: Main[][] = [
    [],
    [{ color: "#8a8a8a", share: 0 }],
    [{ color: "#000000", share: 1 }],
    [{ color: "#ffffff", share: 1 }],
    [
        { color: "#ff0000", share: 0.5 },
        { color: "#00ff00", share: 0.5 },
        { color: "#0000ff", share: 0.5 },
    ],
    [
        { color: "#d4b106", share: 0.7 },
        { color: "#806000", share: 0.3 },
    ],
    [
        { color: "#f5e6a8", share: 0.2 },
        { color: "#e0a030", share: 0.2 },
        { color: "#402810", share: 0.6 },
    ],
    [
        { color: "#102040", share: 0 },
        { color: "#f0f0f0", share: 0 },
    ],
    [
        { color: "#e5484d", share: 0.05 },
        { color: "#f76b15", share: 0.1 },
        { color: "#f5b400", share: 0.15 },
        { color: "#30a46c", share: 0.2 },
        { color: "#0d9b8a", share: 0.05 },
        { color: "#1c7ed6", share: 0.1 },
        { color: "#8e4ec6", share: 0.1 },
        { color: "#e93d82", share: 0.05 },
        { color: "#a07553", share: 0.1 },
        { color: "#7c828a", share: 0.1 },
    ],
];

report("sea", sea);
report("poster", poster);
report("noise", noise());
report("air", picture(120, 90, () => AIR));
report("dot", picture(1, 1, () => [10, 200, 30, 255]));
// Pictures that have fewer pixels than they say, or none at all.
const flat = picture(4, 2, (x) => (x < 2 ? [200, 40, 40, 255] : [40, 90, 200, 255]));
for (const bytes of [16, 31, 29, 5, 0, 30, 26]) report(`short${bytes}`, { ...flat, data: flat.data.slice(0, bytes) });
report("flat", { data: new Uint8ClampedArray(0), width: 0, height: 7 });
for (let seed = 0; seed < 90; seed += 1) {
    const pixels = thrown(seed);
    report(`thrown${seed}`, pixels);
    if (seed < 4) {
        const colors = mainColors(pixels);
        for (const { make } of READINGS) console.log(textOf(make, colors, "Thrown"));
    }
}
for (let seed = 0; seed < 150; seed += 1) {
    const colors = anyColors(seed);
    console.log(`any${seed} ${JSON.stringify(colors)} ${marks(colors, "Any")}`);
    if (seed >= 1 && seed < 4) for (const { make } of READINGS) console.log(textOf(make, colors, "Any"));
}
for (const [nth, colors] of ODD.entries()) {
    console.log(`odd${nth} ${marks(colors, "Odd")}`);
    for (const { make } of READINGS) console.log(textOf(make, colors, "Odd"));
}
