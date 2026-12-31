// Whole coats of arms as JSON: the first of each plan on each shape, of each plan with each kind of line, and of each
// charge.

const AT = "studio/making";
const { armsOf } = await import(`${AT}/arms.ts`);
const { planOf } = await import("./arms_made.ts");
const { CASES, write } = await import("./arms_names.ts");

const seen = new Set<string>();
const lines: string[] = [];
for (const [name, nth] of CASES as [string, number][]) {
    const arms = armsOf(name, nth);
    const plan = planOf(name, nth);
    const kinds = [`${plan} ${arms.shape}`, `${plan} ${arms.edge}`, arms.charge, `${plan} ${arms.field.parted ?? arms.field.varied ?? arms.ordinary?.kind}`];
    if (kinds.every((kind) => seen.has(kind))) continue;
    for (const kind of kinds) seen.add(kind);
    lines.push(`${nth}\t${JSON.stringify(name)}\t${JSON.stringify(arms)}`);
}
write(lines);
console.error(`${lines.length} whole coats of arms`);
