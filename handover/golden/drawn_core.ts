const AT = "studio/making";
const { dice } = await import(`${AT}/chance.ts`);
const { pen, short, tag, path, graded, radiant, glow, drawing, blend } = await import(`${AT}/drawn/svg.ts`);
const { behindName, behindWindow, tiled, repeated, oftenOf } = await import(`${AT}/drawn/maker.ts`);
const { field, rough, inRound, within, along } = await import(`${AT}/drawn/noise.ts`);
const { dressed } = await import(`${AT}/drawn/dressed.ts`);
const { plain } = await import(`${AT}/theme.ts`);

const out: string[] = [];
const say = (name: string, value: unknown) => out.push(`${name}: ${typeof value === "string" ? value : JSON.stringify(value)}`);

const NUMBERS = [0, -0, 0.04, -0.04, 0.05, -0.05, 0.5, -0.5, 1, -1, 12.345, -12.345, 0.0004, 1e21, 123456.789, 0.15, 0.25, 0.35, 2.5, -2.5, 0.949, 0.95, 99.95];
NUMBERS.forEach((value, at) => say(`short ${at}`, [0, 1, 2, 3].map((decimals) => short(value, decimals)).join(" ")));

for (let seed = 1; seed <= 12; seed += 1) {
    const throws = dice(seed);
    const drawn = pen();
    const number = () => throws.whole(-40, 40) / 4;
    const points = (count: number) => {
        const all: [number, number][] = [];
        for (let nth = 0; nth < count; nth += 1) {
            const x = number();
            const y = number();
            all.push([x, y]);
        }
        return all;
    };
    let [lastX, lastY] = [0, 0];
    for (let step = 0; step < 40; step += 1) {
        const kind = throws.whole(0, 12);
        if (kind >= 8 && kind <= 10) {
            if (kind === 8) drawn.close();
            else {
                const count = throws.whole(1, 6);
                const all = points(count);
                const isClosed = throws.does(0.5);
                if (kind === 9) drawn.soft(all, isClosed);
                else drawn.straight(all, isClosed);
            }
            continue;
        }
        const x = kind === 3 || kind === 4 ? lastX : number();
        const y = kind === 2 || kind === 4 ? lastY : number();
        if (kind === 0) drawn.move(x, y);
        else if (kind <= 4) drawn.line(x, y);
        else if (kind === 5) {
            const [by] = points(1);
            drawn.bend(by, x, y);
        } else if (kind === 6) {
            const [first, second] = points(2);
            drawn.curve(first, second, x, y);
        } else if (kind === 7) {
            const radius = throws.whole(1, 20) / 2;
            const isClockwise = throws.does(0.5);
            const isLong = throws.does(0.5);
            drawn.arc(radius, x, y, isClockwise, isLong);
        } else if (kind === 11) drawn.circle(x, y, throws.whole(1, 20) / 4);
        else drawn.dot(x, y);
        [lastX, lastY] = [x, y];
    }
    say(`pen ${seed}`, drawn.text);
    say(`path ${seed}`, path(drawn, { fill: "@accent", "stroke-width": 1.5, opacity: undefined, d: "x" }));
}
say("path of nothing", path(pen(), { fill: "@text" }));

say("tag 1", tag("rect", { x: 0, y: -0.00049, width: 12.3456, height: 1e3, fill: "@text", rx: undefined }));
say("tag 2", tag("g", { opacity: 0.3333333, id: "a" }, tag("circle", { r: 0.0005, cx: -0.5 })));
say("tag 3", tag("defs", {}, ""));
say("blend", graded("b", blend("@accent", "#ffffff")));
say("graded 1", graded("way", [[0, "#000000", 0], [0.333, "@glow", 0.25], [1, "#ffffff"]], [0, 12.5], [100.25, -3]));
say("graded 2", graded("way", [[0.5, "@text"]], [1, 2]));
say("radiant 1", radiant("r", [[0, "@accent", 1], [1, "@accent", 0]], [10, 20.5], 33.3333));
say("radiant 2", radiant("r", [[0.125, "@accent"]], [10, 20.5]));
say("radiant 3", radiant("r", [[0.125, "@accent"]]));
say("glow", glow("shine", "@glow", 0.7));
say("drawing", drawing(12.5, 1e3, "<a/>", "", "<b/>"));
say("behind name", behindName("<d/>", "<a fill='@text'/>", "<b/>"));
say("behind window", behindWindow("", "<a/>"));
say("tiled 1", tiled(40, 30.5, 0.35, "", "<a fill='@text' stroke='@text'/>", "<b fill=\"@text\"/>"));
say("tiled 2", tiled(64, 64, 1, "<d/>"));
[[5, 5, 2, 40, 40], [1, 39, 3, 40, 40], [0, 0, 0, 10, 20], [-1, 21, 4, 10, 20], [9.5, 0.5, 1, 10, 30]].forEach(
    ([x, y, reach, wide, high], at) => say(`repeated ${at}`, repeated(x, y, reach, wide, high)),
);
for (let seed = 1; seed <= 6; seed += 1) {
    const throws = dice(seed);
    const all = [[8, 4, 2, 1], [1], [0, 0, 5], [3, 3, 3, 3, 3, 3]].map((often) =>
        [0, 1, 2, 3, 4].map(() => oftenOf(throws, often.map((one) => ({ often: one })))),
    );
    say(`often ${seed}`, all);
}
for (const [seed, across, down] of [[1, 64, 64], [2, 8, 4], [3, 3, 5]]) {
    const land = field(dice(seed), across, down);
    const hills = rough(land, 4, 0.5);
    const finer = rough(hills, 2, 0.75);
    const throws = dice(seed + 100);
    const seen: string[] = [];
    for (let nth = 0; nth < 30; nth += 1) {
        const x = throws.between(-20, 80);
        const y = throws.between(-20, 80);
        seen.push([land(x, y), hills(x, y), finer(x, y)].map((value) => value.toFixed(9)).join(","));
    }
    say(`field ${seed}`, seen.join(" "));
}
say("in round", [[5, 4], [-1, 4], [-9.5, 4], [8, 8], [0, 3], [2.25, 0.5]].map(([value, long]) => inRound(value, long)));
say("within", [[5, 0, 1], [-1, 0, 1], [0.25, 0, 1], [7, 8, 9], [10, 8, 9], [3, 5, 2]].map(([value, least, most]) => within(value, least, most)));
say("along", [[5, 0, 10], [-1, 0, 10], [11, 0, 10], [2.5, 0, 10], [7, 10, 0], [1, 1, 3]].map(([value, from, to]) => along(value, from, to)));

const THEMES = [
    plain("Plain"),
    { glint: "theme", version: 1, name: "Cover", style: { headCover: "scene", head: "hidden", scene: "hills", sceneStrength: 0, pattern: "dots", patternStrength: 30,
        drawings: { scene: "<svg a/>", "head-dark": "<svg b/>", "pattern-light": "<svg c/>", "scene-dark": "<svg d/>" },
        light: { scene: "own", window: "#ffffff" }, dark: { pattern: "waves" } } },
    { glint: "theme", version: 1, name: "Head", style: { headCover: "color", head: "huge", patternStrength: 0,
        drawings: { head: "<svg h/>", "head-light": "<svg i/>" }, dark: { scene: "none" } } },
    { glint: "theme", version: 1, name: "Scene", style: { headCover: "scene", drawings: { head: "" } } },
];
THEMES.forEach((theme, at) => {
    for (const use of ["scene", "pattern", "head"]) {
        for (const side of [undefined, "light", "dark"]) {
            say(`dressed ${at} ${use} ${side ?? "both"}`, dressed(theme, use, "<svg new/>", side));
        }
    }
});
console.log(out.join("\n"));
