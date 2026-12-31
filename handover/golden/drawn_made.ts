// What twelve of the makers draw: for each use, four seeds and five settings of the sliders, one line with the
// drawing's length and its hash. With a folder as the first argument, each whole drawing is written there too.
const AT = "studio/making";
const { dice, hashOf } = await import(`${AT}/chance.ts`);
const { MAKERS } = await import(`${AT}/drawn/index.ts`);

const MINE = [
    "city",
    "metro",
    "tiles",
    "glass",
    "stitches",
    "weave",
    "terrazzo",
    "paper",
    "bauhaus",
    "flow",
    "paths",
    "halftone",
];
const SEEDS = [1, 7, 42, 12345];
const [whole] = Deno.args;

interface Slider {
    id: string;
    least: number;
    most: number;
    usual: number;
}

const out: string[] = [];
for (const id of MINE) {
    const maker = MAKERS.find((one: { id: string }) => one.id === id);
    const sliders: Slider[] = maker.sliders;
    const valuesOf = (of: (slider: Slider) => number) => Object.fromEntries(sliders.map((slider) => [slider.id, of(slider)]));
    for (const use of maker.uses) {
        for (const seed of SEEDS) {
            const throws = dice(seed + 1000);
            const settings: [string, Record<string, number>][] = [];
            settings.push(["usual", valuesOf(({ usual }) => usual)]);
            settings.push(["least", valuesOf(({ least }) => least)]);
            settings.push(["most", valuesOf(({ most }) => most)]);
            settings.push(["thrown1", valuesOf(({ least, most }) => throws.between(least, most))]);
            settings.push(["thrown2", valuesOf(({ least, most }) => throws.between(least, most))]);
            for (const [name, values] of settings) {
                const svg: string = maker.draw({ use, seed, values });
                out.push(`${id} ${use} ${seed} ${name}: ${svg.length} ${hashOf(svg)}`);
                if (whole) Deno.writeTextFileSync(`${whole}/${id}_${use}_${seed}_${name}.svg`, svg);
            }
        }
    }
}
console.log(out.join("\n"));
