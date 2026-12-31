// The coats of arms of many names: for each, its plan, shape, lines and charge, and how long it is as JSON, with a
// number that stands for all of it.

const AT = "studio/making";
const { armsOf, foldOf } = await import(`${AT}/arms.ts`);
const { dice, hashOf } = await import(`${AT}/chance.ts`);
const { DECK, PLANS } = await import(`${AT}/arms/plans.ts`);
const { CHARGES } = await import(`${AT}/arms/charges.ts`);
const { SHAPES } = await import(`${AT}/arms/shields.ts`);
const { COLOURS, METALS } = await import(`${AT}/arms/tinctures.ts`);
const { CASES, write } = await import("./arms_names.ts");

/** The plan that a name has for one of its coats of arms. */
export function planOf(name: string, nth: number): string {
    const first = dice(foldOf(name));
    first.mixed(COLOURS);
    first.mixed(SHAPES);
    return first.mixed(DECK)[nth % DECK.length];
}

const counts = new Map<string, number>();
const count = (what: string) => counts.set(what, (counts.get(what) ?? 0) + 1);

const lines = CASES.map(([name, nth]: [string, number]) => {
    const arms = armsOf(name, nth);
    const plan = planOf(name, nth);
    const json = JSON.stringify(arms);
    for (const what of [
        `plan ${plan}`,
        `shape ${arms.shape}`,
        `edge ${arms.edge}`,
        `charge ${arms.charge}`,
        `metal ${arms.metal}`,
        `colour ${arms.colours[0]}`,
        `colours ${arms.colours.length}`,
        `parted ${arms.field.parted ?? "-"}`,
        `varied ${arms.field.varied ?? "-"}`,
        `ordinary ${arms.ordinary?.kind ?? "-"}`,
        `kinds of charges ${arms.charges.length}`,
        `plan and shape ${plan} ${arms.shape}`,
        `plan and edge ${plan} ${arms.edge}`,
        ...arms.charges.map(({ charge }: { charge: string }) => `laid ${charge}`),
    ]) {
        count(what);
    }
    return `${nth}\t${JSON.stringify(name)}\t${plan} ${arms.shape} ${arms.edge} ${arms.charge}\t${json.length}\t${hashOf(json).toString(36)}`;
});

const wanted = [
    ...Object.keys(PLANS).map((plan) => `plan ${plan}`),
    ...SHAPES.map((shape: string) => `shape ${shape}`),
    ...["straight", "wavy", "embattled", "indented"].map((edge) => `edge ${edge}`),
    ...CHARGES.map((charge: string) => `charge ${charge}`),
    ...METALS.map((metal: string) => `metal ${metal}`),
    ...COLOURS.map((colour: string) => `colour ${colour}`),
    ...["pale", "fess", "bend", "chevron", "saltire", "quarterly", "gyronny"].map((parted) => `parted ${parted}`),
    ...["barry", "paly", "bendy", "checky", "lozengy"].map((varied) => `varied ${varied}`),
    ...["chief", "fess", "pale", "bend", "chevron", "cross", "saltire", "bordure"].map((kind) => `ordinary ${kind}`),
    ...Object.keys(PLANS).flatMap((plan) => SHAPES.map((shape: string) => `plan and shape ${plan} ${shape}`)),
];
const missing = wanted.filter((what) => !counts.has(what) && !/^plan and shape (chief|varied) (swiss|english|round|kite)$/.test(what));
const said = [...counts].filter(([what]) => !what.startsWith("plan and") && !what.startsWith("laid")).map(([what, times]) => `${what}=${times}`);
console.error(`${CASES.length} cases\n${said.sort().join(", ")}`);
console.error(`plans with lines: ${[...counts].filter(([what]) => what.startsWith("plan and edge")).map(([what, times]) => `${what.slice(14)}=${times}`).sort().join(", ")}`);
console.error(`least of a plan on a shape: ${Math.min(...[...counts].filter(([what]) => what.startsWith("plan and shape")).map(([, times]) => times))}`);
if (missing.length > 0) throw new Error(`missing: ${missing.join(", ")}`);
if (import.meta.main) write(lines);
