// Each plan with each charge on each shape, laid out for houses that stand for all that its dice can choose. A line
// has the plan, the charge and the shape, then the houses (the first letter of what their lines look like, and the
// seed of their dice), and then how long all their layouts are as JSON, with a number that stands for all of them.

const AT = "studio/making";
const { PLANS } = await import(`${AT}/arms/plans.ts`);
const { CHARGES, sizeOf } = await import(`${AT}/arms/charges.ts`);
const { SHAPES, SHIELDS } = await import(`${AT}/arms/shields.ts`);
const { COLOURS, METALS } = await import(`${AT}/arms/tinctures.ts`);
const { dice, hashOf } = await import(`${AT}/chance.ts`);
const { write } = await import("./arms_names.ts");

const EDGES = ["straight", "wavy", "embattled", "indented"];

/** The plans whose layout goes by the lines of the field. */
const LINED = ["between", "chief"];

/** How many seeds are tried for what the dice can choose. */
const TRIED = 80;

interface Laid {
    charge: string;
    places: { size: number }[];
}
interface Layout {
    ordinary?: { kind: string };
    charges: Laid[];
}

/** The house that a seed stands for: its dice, and tinctures that go by the seed too. */
function houseOf(charge: string, shape: string, edge: string, seed: number) {
    const metal = METALS[seed % 2];
    const colour = COLOURS[seed % 5];
    const other = COLOURS[(seed + 1 + (seed % 4)) % 5];
    const [ground, figure] = seed % 3 === 0 ? [metal, colour] : [colour, metal];
    return { throws: dice(seed), shield: SHIELDS[shape], edge, charge, metal, colour, other, ground, figure };
}

const laidOut = (plan: string, charge: string, shape: string, edge: string, seed: number): Layout =>
    PLANS[plan](houseOf(charge, shape, edge, seed));

/** What the dice chose for a layout, whatever its tinctures are. */
const chosen = (layout: Layout): string =>
    JSON.stringify(layout, (key, value) => (["tincture", "second", "on"].includes(key) ? undefined : value));

/** The second charges that were seen on each shape, for the plans that have one. */
const seconds = new Set<string>();

/** The seeds of the houses that stand for all that the dice of a plan can choose. */
function seedsFor(plan: string, charge: string, shape: string, edge: string): number[] {
    const [kept, seen] = [new Set<number>([1, 3]), new Set<string>()];
    for (let seed = 1; seed <= TRIED; seed += 1) {
        const layout = laidOut(plan, charge, shape, edge, seed);
        const second = layout.charges[1]?.charge;
        if (plan === "quartered" || plan === "chief") {
            // The second charge only goes by itself and the shape: each is seen once on each shape, with whatever charge.
            const [had, key] = [second ? "two" : "one", `${plan} ${second} ${shape}`];
            if (second && !seconds.has(key)) kept.add(seed);
            if (!seen.has(had)) kept.add(seed);
            seen.add(had);
            if (second) seconds.add(key);
            continue;
        }
        const key = chosen(layout);
        if (!seen.has(key)) kept.add(seed);
        seen.add(key);
    }
    return [...kept].sort((one, other) => one - other);
}

const lines: string[] = [];
let [houses, narrow] = [0, 0];
const kinds = new Map<string, number>();
for (const plan of Object.keys(PLANS)) {
    for (const charge of CHARGES as string[]) {
        for (const shape of SHAPES as string[]) {
            const [said, made]: [string[], string[]] = [[], []];
            for (const edge of LINED.includes(plan) ? EDGES : ["straight"]) {
                for (const seed of seedsFor(plan, charge, shape, edge)) {
                    const layout = laidOut(plan, charge, shape, edge, seed);
                    said.push(`${edge[0]}${seed}`);
                    made.push(JSON.stringify(layout));
                    houses += 1;
                    if (plan === "banded" || plan === "between") {
                        const kind = `${plan} ${layout.ordinary?.kind} ${shape}${plan === "between" ? ` ${edge}` : ""}`;
                        kinds.set(kind, (kinds.get(kind) ?? 0) + 1);
                    }
                    const least = 19 * sizeOf(layout.charges[0].charge);
                    if (plan === "between" && layout.charges[0].places.some(({ size }) => size < least)) narrow += 1;
                }
            }
            const all = made.join("\n");
            lines.push(`${plan} ${charge} ${shape}\t${said.join(" ")}\t${all.length}:${hashOf(all).toString(36)}`);
        }
    }
}
write(lines);
const banded = [...kinds.keys()].filter((kind) => kind.startsWith("banded")).length;
const between = [...kinds.keys()].filter((kind) => kind.startsWith("between")).length;
console.error(`${lines.length} lines, ${houses} houses; bands on shapes: ${banded} of 21; bands between charges on`);
console.error(`shapes with lines: ${between} of 140; second charges on shapes: ${seconds.size}; between charges that`);
console.error(`are smaller than is clear: ${narrow}`);
