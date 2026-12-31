// What the lines round the heights of a land are, with all their digits: for a few lands, their heights, how low and
// how high they get, where they are highest, and the lines at seven levels. With `saddles` as argument it counts
// instead how often two higher corners face each other, with a higher middle and with a lower one.
const AT = "studio/making";
const { dice, hashOf } = await import(`${AT}/chance.ts`);
const { inRound } = await import(`${AT}/drawn/noise.ts`);
const { heightsOf, highestOf, rangeOf, roundsAt } = await import(`${AT}/drawn/rounds.ts`);

type Point = [number, number];

/** How many corners of thrown heights a land has each way, before it begins anew. */
const CORNERS = 16;

/**
 * Land of thrown heights at the corners of squares so `wide`, and soft between them. It is made of sums and products
 * only, which every language reckons the same to the last digit; a sine is not.
 */
function landOf(seed: number, wide: number): (x: number, y: number) => number {
    const throws = dice(seed);
    const corners = Array.from({ length: CORNERS * CORNERS }, () => throws.between(-1, 1));
    const at = (column: number, row: number): number =>
        corners[inRound(row, CORNERS) * CORNERS + inRound(column, CORNERS)];
    return (x, y) => {
        const [column, row] = [Math.floor(x / wide), Math.floor(y / wide)];
        const [right, below] = [x / wide - column, y / wide - row];
        const [far, down] = [right * right * (3 - 2 * right), below * below * (3 - 2 * below)];
        const over = at(column, row) + (at(column + 1, row) - at(column, row)) * far;
        const under = at(column, row + 1) + (at(column + 1, row + 1) - at(column, row + 1)) * far;
        return over + (under - over) * down;
    };
}

const CASES = [
    [1, 1600, 1000, 30.4, 140],
    [7, 1000, 100, 11, 60],
    [42, 480, 480, 16, 75],
    [12345, 640, 360, 8, 50],
];

const out: string[] = [];
let [joined, apart] = [0, 0];
for (const [seed, wide, high, step, square] of CASES) {
    const heights = heightsOf(landOf(seed, square), wide, high, step);
    const [least, most] = rangeOf(heights);
    out.push(`${seed} heights: ${heights.across} ${heights.down} ${heights.step} ${hashOf(heights.high.join(" "))}`);
    out.push(`${seed} range: ${least} ${most}`);
    out.push(`${seed} highest: ${highestOf(heights, () => true).join(" ")}`);
    out.push(`${seed} highest at the right: ${highestOf(heights, (x: number) => x > wide / 2).join(" ")}`);
    for (let nth = 1; nth <= 7; nth += 1) {
        const level = least + ((most - least) * nth) / 8;
        const rounds: Point[][] = roundsAt(heights, level);
        const places = rounds.map((round) => round.map(([x, y]) => `${x} ${y}`).join(" ")).join("\n");
        const counts = rounds.map((round) => round.length).join(" ");
        out.push(`${seed} rounds at ${level}: ${rounds.length} of ${counts}: ${hashOf(places)}`);
        const { across, down, high: all } = heights;
        for (let row = 0; row < down - 1; row += 1) {
            for (let column = 0; column < across - 1; column += 1) {
                const at = row * across + column;
                const corners = [all[at], all[at + 1], all[at + across + 1], all[at + across]];
                const which = corners.reduce((sum: number, corner: number) => sum * 2 + (corner > level ? 1 : 0), 0);
                if (which !== 5 && which !== 10) continue;
                if (corners[0] + corners[1] + corners[2] + corners[3] > level * 4) joined += 1;
                else apart += 1;
            }
        }
    }
}
console.log(Deno.args[0] === "saddles" ? `joined ${joined}, apart ${apart}` : out.join("\n"));
