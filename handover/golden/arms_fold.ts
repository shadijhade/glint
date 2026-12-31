// How names are folded: each as it is written, and what `foldOf` makes of it.

const AT = "studio/making";
const { foldOf } = await import(`${AT}/arms.ts`);
const { NAMES, write } = await import("./arms_names.ts");

write(NAMES.map((name: string) => `${JSON.stringify(name)}\t${JSON.stringify(foldOf(name))}`));
console.error(`${NAMES.length} names`);
