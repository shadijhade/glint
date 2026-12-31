// What the parts of the coats of arms make, one by one: the lists and their order, the charges, the tinctures, the
// shapes and the room on them, the lines of a field, how charges are fitted, and what is drawn and colored for a few
// houses.

const AT = "studio/making";
const { armsOf } = await import(`${AT}/arms.ts`);
const { dice, hashOf } = await import(`${AT}/chance.ts`);
const { rulesOf, sceneOf, stripOf } = await import(`${AT}/arms/behind.ts`);
const { CHARGES, PLAIN, nameOf, pathOf, sizeOf } = await import(`${AT}/arms/charges.ts`);
const { dayOf, deep, liveryOf, nightOf } = await import(`${AT}/arms/colors.ts`);
const { boxOf, partsOf, put } = await import(`${AT}/arms/draw.ts`);
const { awayFrom, ordinaryOf, partOf, rowsOf, topOf } = await import(`${AT}/arms/fields.ts`);
const { MANNERS } = await import(`${AT}/arms/manners.ts`);
const { ACROSS, DECK, PLANS, WITH_CHIEF, WITH_OTHER, WITH_SMALL } = await import(`${AT}/arms/plans.ts`);
const { fitted, reachAt } = await import(`${AT}/arms/room.ts`);
const { SHAPES, SHIELDS, STRAIGHT, pair } = await import(`${AT}/arms/shields.ts`);
const { COLOURS, METALS, isMetal, shadesOf } = await import(`${AT}/arms/tinctures.ts`);
const { write } = await import("./arms_names.ts");

const out: string[] = [];
const say = (what: string, value: unknown) => out.push(`${what}: ${typeof value === "string" ? value : JSON.stringify(value)}`);
const mark = (text: string) => `${text.length}:${hashOf(text).toString(36)}`;

const EDGES = ["straight", "wavy", "embattled", "indented"];
const PARTED = ["pale", "fess", "bend", "chevron", "saltire", "quarterly", "gyronny"];
const VARIED = ["barry", "paly", "bendy", "checky", "lozengy"];
const ORDINARIES = ["chief", "fess", "pale", "bend", "chevron", "cross", "saltire"];
const BESIDES = ["chief", "fess", "bend", "chevron", "cross", "saltire"];

// The lists, whose order counts.
say("charges", CHARGES.join(" "));
say("plain", PLAIN.join(" "));
say("metals", METALS.join(" "));
say("colours", COLOURS.join(" "));
say("shapes", SHAPES.join(" "));
say("straight", STRAIGHT.join(" "));
say("plans", Object.keys(PLANS).join(" "));
say("deck", DECK.join(" "));
say("with small", WITH_SMALL.join(" "));
say("with chief", WITH_CHIEF.join(" "));
say("with other", WITH_OTHER.join(" "));
say("across", ACROSS.join(" "));

// The charges.
for (const charge of CHARGES) say(`charge ${charge}`, `${nameOf({ charge })} | ${sizeOf(charge)} | ${mark(pathOf(charge))}`);

// The tinctures.
say("is metal", [...METALS, ...COLOURS].map((tincture) => `${tincture} ${isMetal(tincture)}`).join(", "));
for (let seed = 1; seed <= 24; seed += 1) say(`shades ${seed}`, shadesOf(dice(seed)));

// The shapes, and the room on them.
say("pair", pair(12.5, 40, 7));
for (const shape of SHAPES) {
    const shield = SHIELDS[shape];
    say(`shield ${shape}`, shield);
    say(`top ${shape}`, topOf(shield));
    const downs = Array.from({ length: shield.high + 9 }, (_, nth) => nth - 4);
    say(`reach ${shape}`, downs.map((down) => reachAt(shield, down)).join(" "));
    const between = [0.4, 0.5, 0.6, 1.5, 2.5, -0.5, -0.51, shield.high + 0.49, shield.high + 0.5, NaN, Infinity, -Infinity];
    say(`reach between ${shape}`, between.map((down) => reachAt(shield, down)).join(" "));
}

// The lines of a field, on each shape and on the field that is as large as a window.
const POINTS = [[100, 0], [100, 98], [30, 40], [170, 40], [60, 150], [140.5, 150.25], [100, 200], [0, 0], [200, 240], [12.75, 99.5], [100, 110], [155, 61]];
const ROOMS: Record<string, { high: number; middle: number }> = { ...SHIELDS, field: { high: 200, middle: 100 } };
for (const [name, room] of Object.entries(ROOMS)) {
    for (const parted of PARTED) {
        for (const edge of EDGES) say(`part ${name} ${parted} ${edge}`, mark(partOf(parted, room, edge)));
    }
    for (const kind of ORDINARIES) {
        for (const edge of EDGES) {
            for (const isWide of [true, false]) say(`ordinary ${name} ${kind} ${edge} ${isWide}`, mark(ordinaryOf(kind, room, edge, isWide)));
        }
    }
    for (const varied of VARIED) say(`rows ${name} ${varied}`, mark(rowsOf(varied, room)));
    for (const kind of BESIDES) {
        for (const edge of EDGES) say(`away ${name} ${kind} ${edge}`, POINTS.map((point) => awayFrom(kind, room, edge, point)).join(" "));
    }
}
for (const edge of EDGES) {
    say(`whole part ${edge}`, partOf("pale", SHIELDS.heater, edge));
    say(`whole fess ${edge}`, ordinaryOf("fess", SHIELDS.kite, edge, true));
    say(`whole bend ${edge}`, ordinaryOf("bend", SHIELDS.swiss, edge, false));
    say(`whole chief ${edge}`, ordinaryOf("chief", SHIELDS.french, edge, true));
}
for (const parted of PARTED) say(`whole parted ${parted}`, partOf(parted, SHIELDS.round, "straight"));
for (const kind of ORDINARIES) say(`whole ordinary ${kind}`, ordinaryOf(kind, SHIELDS.english, "straight", false));
for (const varied of VARIED) say(`whole rows ${varied}`, rowsOf(varied, SHIELDS.spanish));

// How charges are fitted.
const sizes = (places: readonly { size: number }[]) => places.map(({ size }) => size).join(",");
for (const charge of CHARGES) {
    for (const shape of SHAPES) {
        const shield = SHIELDS[shape];
        const turned = [
            { at: [100, shield.middle], size: 60, turn: 45 },
            { at: [60, 60], size: 30, turn: 45 },
        ];
        const all = [
            fitted(charge, shield, [shield.one]),
            fitted(charge, shield, shield.three),
            fitted(charge, shield, shield.quarters),
            fitted(charge, shield, [shield.below], (point: [number, number]) => awayFrom("chief", shield, "straight", point)),
            fitted(charge, shield, [shield.below], (point: [number, number]) => awayFrom("chief", shield, "wavy", point)),
            fitted(charge, shield, turned),
        ];
        say(`fitted ${charge} ${shape}`, all.map(sizes).join(" | "));
    }
}
say("fitted whole", fitted("lion", SHIELDS.kite, [{ at: [100, 96], turn: 45, size: 80 }, { at: [40.5, 30.25], size: 12 }, { at: [100, 96], turn: 45, size: 20 }]));
say("fitted none", fitted("star", SHIELDS.heater, []));

// A charge in its place.
say("put", put("lion", { at: [12.34, 56.789], size: 33.333 }));
say("put turned", put("oakLeaf", { at: [100, 98.25], size: 25, turn: 45 }));
say("put unturned", put("key", { at: [-0.5, 0.05], size: 0.024, turn: 0 }));
say("put said", put("star", { at: [1e21, 1e-7], size: 72.5, turn: -22.5 }, { opacity: "0.25", fill: "@accent" }));
say("put said again", put("bee", { at: [0, 0], size: 1 }, { href: "#other", id: "one" }));

// What is drawn and colored for a few houses.
for (let house = 0; house < 12; house += 1) {
    for (let nth = 0; nth < 6; nth += 1) {
        const arms = armsOf(`house ${house}`, nth);
        const livery = liveryOf(arms);
        const { wide, high } = boxOf(arms);
        const { defs, shield } = partsOf(arms);
        const at = `${house} ${nth}`;
        say(`box ${at}`, `${wide} ${high}`);
        say(`parts ${at}`, `${mark(defs)} ${mark(shield)}`);
        say(`strip ${at}`, mark(stripOf(arms)));
        say(`scene ${at}`, mark(sceneOf(arms)));
        say(`livery ${at}`, livery);
        for (const isDeep of [false, true]) {
            const [day, night] = [JSON.stringify(dayOf(livery, isDeep)), JSON.stringify(nightOf(livery, isDeep))];
            say(`day ${at} ${isDeep}`, nth === 0 ? day : mark(day));
            say(`night ${at} ${isDeep}`, nth === 0 ? night : mark(night));
        }
        MANNERS.forEach((manner: (arms: unknown, livery: unknown) => unknown, which: number) => {
            const made = JSON.stringify(manner(arms, livery));
            say(`manner ${at} ${which}`, house === 0 && nth === which ? made : mark(made));
        });
    }
}
say("rules", rulesOf());
say("strip", stripOf(armsOf("house 3", 0)));
say("scene", sceneOf(armsOf("house 3", 0)));
say("deep", [deep("#c6352d", 0.36), deep("#c6352d", 0.9), deep("#20539c", 0.3, 0.75), deep("#f6f3e8", 0.5, 0), deep("#000000", 0.4, 2)].join(" "));

write(out);
console.error(`${out.length} lines`);
