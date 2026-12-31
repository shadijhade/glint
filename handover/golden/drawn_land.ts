// What the makers of landscapes and the sky draw: one line for each maker, use, seed and setting of the sliders,
// with the drawing's length and its hash. With a folder as argument, each whole drawing is written into it too.
const AT = "studio/making";
const { dice, hashOf } = await import(`${AT}/chance.ts`);
const { MAKERS } = await import(`${AT}/drawn/index.ts`);

interface Slider {
    id: string;
    least: number;
    most: number;
    usual: number;
}

const MINE = ["lights", "mountains", "hills", "dunes", "waves", "reeds", "leaves", "rain", "sand", "stars", "orbits"];
const SEEDS = [1, 7, 42, 12345];
const [folder] = Deno.args;

const out: string[] = [];
for (const id of MINE) {
    const maker = MAKERS.find((one: { id: string }) => one.id === id);
    for (const use of maker.uses) {
        for (const seed of SEEDS) {
            const throws = dice(seed + 1000);
            const valuesOf = (of: (slider: Slider) => number): Record<string, number> => {
                const all: Record<string, number> = {};
                for (const slider of maker.sliders) all[slider.id] = of(slider);
                return all;
            };
            const settings: [string, Record<string, number>][] = [
                ["usual", valuesOf(({ usual }) => usual)],
                ["least", valuesOf(({ least }) => least)],
                ["most", valuesOf(({ most }) => most)],
                ["thrown1", valuesOf(({ least, most }) => throws.between(least, most))],
                ["thrown2", valuesOf(({ least, most }) => throws.between(least, most))],
            ];
            for (const [name, values] of settings) {
                const svg: string = maker.draw({ use, seed, values });
                out.push(`${id} ${use} ${seed} ${name}: ${svg.length} ${hashOf(svg)}`);
                if (folder) Deno.writeTextFileSync(`${folder}/${id}_${use}_${seed}_${name}.svg`, svg);
            }
        }
    }
}
console.log(out.join("\n"));
