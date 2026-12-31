// Hashes of what Math's functions give here, one line per function and family of inputs: the golden of the Rust
// module `making/math.rs`, whose tests feed the same inputs. `deno run -A math_gold.ts` prints the lines;
// `deno run -A math_gold.ts dump "atan2 tiny" out.txt` writes every input and result of one line as bits.
const dice = (await import("studio/making/chance.ts")).dice;
const view = new DataView(new ArrayBuffer(8));
let throws = dice(7);

/// 32 bits from the dice.
const half = () => Math.floor(throws.next() * 2 ** 32);
/// The float of these two halves.
const float = (high: number, low: number) => {
    view.setUint32(0, high >>> 0);
    view.setUint32(4, low >>> 0);
    return view.getFloat64(0);
};
/// Any bits at all: every size, the endless and the unknown ones too.
const any = () => {
    const high = half();
    return float(high, half());
};
/// Either sign, any digits, and a power of two from `least` to `most`.
const scaled = (least: number, most: number) => {
    const power = least + Math.floor(throws.next() * (most - least + 1));
    const high = half();
    return float((high & 0x800fffff) | ((power + 1023) << 20), half());
};
/// A float without its leading one: below 2^-1022.
const tiny = () => {
    const high = half();
    return float(high & 0x800fffff, half());
};
/// Tiny ones and small ones in turn.
const faint = (nth: number) => (nth % 2 === 1 ? tiny() : scaled(-1022, -61));
/// Every power of two there is with the digits at their ends, by number: 16384 of them.
const edge = (nth: number) => {
    const [top, low] = [[0, 0], [0, 1], [0xfffff, 0xffffffff], [0x80000, 0]][(nth >> 1) & 3];
    return float(((nth & 1) << 31) | (((nth >> 3) & 0x7ff) << 20) | top, low);
};
const EDGES = 16384;
/// The edge that goes with the `nth` one in a pair.
const other = (nth: number) => edge((nth * 37 + 11) % EDGES);
/// A whole number of quarter turns, or a float or two beside it.
const turns = () => {
    const most = 2 ** (1 + Math.floor(throws.next() * 30));
    const count = Math.floor(throws.next() * most) - most / 2;
    view.setFloat64(0, count * (Math.PI / 2));
    const nudge = Math.floor(throws.next() * 5) - 2;
    view.setUint32(4, (view.getUint32(4) + nudge) >>> 0);
    return view.getFloat64(0);
};
/// A number that is 1 or -1 but for a small part.
const nearOne = (least: number) => {
    const off = scaled(least, -8);
    return off < 0 ? -1 - off : 1 - off;
};
const SPECIAL = [0, -0, 1, -1, 0.5, 2, -2, 3, -3, Infinity, -Infinity, NaN, 5e-324, 1.7976931348623157e308, 1 / 3];
const AXES = [0, -0, Infinity, -Infinity, NaN, 1, -1];
const POWERS = [0.35, 0.4, 1.5, 1.6, 2.4, 1 / 2.4, 3, 2, 0.5, -1, -2, 4];
const pick = (all: number[]) => all[Math.floor(throws.next() * all.length)];
/// The float of these bits.
const bits = (text: string) => {
    view.setBigUint64(0, BigInt("0x" + text));
    return view.getFloat64(0);
};
/// Slopes whose angle the engine gives as the float beside the nearest one.
const MISSED_SLOPES = [
    "4023ea07a8811350",
    "403889881d98117c",
    "4032d3f46f459194",
    "bf88057456737000",
    "4042b0238434e2d4",
    "4031bb4bfb983f2c",
    "c027613ae172d4c2",
    "bfe5454e0e1c2fc0",
    "3fdb7816e1ed254c",
    "bfa36bf2d934e9b0",
    "bfcaf19d4e7da52c",
    "3fbe3339b259bd60",
    "bfa457d3c6d43bc0",
    "bf7ded1365b0fd80",
    "3f7d681bbedc4000",
    "bfa3391ce0dbe570",
    "bf7b12cd25ab87fc",
    "bfba1d299fc50a19",
    "bf7fada0b7e329c8",
    "3f7a243dc62e1a50",
    "3f7d682eb94f5b80",
    "3fa4d7505e854d6a",
    "bf656d6a8b8046fc",
    "3f819044617a9554",
];
/// Points whose angle the engine gives as the float beside the nearest one: how high each is, and how far across.
const MISSED_POINTS = [
    ["bf9396bc49b867e0", "3fdecfb371bc9374"],
    ["bf6b28d35ad61000", "3feea3cafa386daa"],
    ["bfce942594a10fa8", "3fea844899c17a44"],
    ["bf97503b4be89ca0", "3fefb4d4bc014b84"],
    ["3f90a4bae078e7c0", "3fceeebc5965d2a8"],
    ["3f81cea4696d0a80", "3fef901ad6a59042"],
    ["bf66a33c05a91e00", "3fd5ef9d026fb60c"],
    ["3f5a227d0ee58c00", "3fc33b953ed21898"],
    ["c0612a90154e5f4f", "4027e4d2aadb8500"],
    ["c05480a2fef23227", "402320a4f53316e0"],
    ["405918cd2bcb43c2", "c04ae0c30e0e2fd8"],
    ["40374d1858669160", "40619f83e65a32a4"],
    ["4006cd215502f080", "405def55e41b1264"],
    ["403147fcc74f8560", "40626c472ce486aa"],
    ["c0372944983b3828", "405b39144df41778"],
    ["405b18c7c620633c", "405a782a9bf0042c"],
    ["c0dd0c4100af5a3f", "4148d1144e715160"],
    ["3dea51e0b60ea352", "3e7606d96048723a"],
    ["3ee202d813c91626", "3f5b92d9c795ef1c"],
    ["418e7fe531b9fba0", "41f8e944ddde2c68"],
    ["bd84557f94b0a7b4", "bddb76976a451fa8"],
    ["3fd3d85401d25666", "4028d6389127aa00"],
    ["41adbe708ae64a04", "c21691f4ced6f400"],
    ["c1e1e336976ed150", "423a2c18c97f97a0"],
    ["80000000115a86f2", "0000000d9c6ec2ee"],
    ["03a56d31492cdba2", "041a0b5997c856df"],
    ["802bf7346c7e217b", "00a0a4bb650d4608"],
    ["81a33cca564e3b51", "020ff8a0eb7052bc"],
    ["000000000561b325", "00000002e62a985b"],
    ["800e9083e051fbf2", "009843a56987af67"],
    ["800000538c262426", "00009959b28d37e5"],
    ["80133d1d46abc216", "00810af090f4f148"],
];

type Family = [name: string, count: number, make: (nth: number) => number[]];

const ANGLES: Family[] = [
    ["studio", 300000, () => [throws.between(-40, 40)]],
    ["wide", 300000, () => [throws.between(-1e6, 1e6)]],
    ["small", 120000, () => [scaled(-60, -1)]],
    ["large", 120000, () => [scaled(0, 1023)]],
    ["faint", 60000, (nth) => [faint(nth)]],
    ["quarter turns", 30000, () => [turns()]],
    ["edges", EDGES, (nth) => [edge(nth)]],
    ["any", 100000, () => [any()]],
    ["degrees", 360001, (nth) => [(nth - 180000) / 100 * (Math.PI / 180)]],
];
const SINES: Family[] = [
    ["unit", 500000, () => [throws.between(-1, 1)]],
    ["small", 150000, () => [scaled(-60, -1)]],
    ["faint", 50000, (nth) => [faint(nth)]],
    ["near one", 150000, () => [nearOne(-53)]],
    ["around", 100000, () => [throws.between(-2, 2)]],
    ["edges", EDGES, (nth) => [edge(nth)]],
    ["any", 50000, () => [any()]],
    ["steps", 8193, (nth) => [(nth - 4096) / 4096]],
];
const FAMILIES: Array<[name: string, made: (...all: number[]) => number, families: Family[]]> = [
    ["sin", Math.sin, ANGLES],
    ["cos", Math.cos, ANGLES],
    ["tan", Math.tan, ANGLES],
    ["asin", Math.asin, SINES],
    ["acos", Math.acos, SINES],
    ["atan", Math.atan, [
        ["studio", 300000, () => [throws.between(-40, 40)]],
        ["wide", 400000, () => [scaled(-60, 60)]],
        ["faint", 100000, (nth) => [faint(nth)]],
        ["huge", 100000, () => [scaled(61, 1023)]],
        ["edges", EDGES, (nth) => [edge(nth)]],
        ["any", 100000, () => [any()]],
        ["ratios", 400400, (nth) => [(nth % 1001 - 500) / (1 + Math.floor(nth / 1001))]],
        ["misses", MISSED_SLOPES.length, (nth) => [bits(MISSED_SLOPES[nth])]],
    ]],
    ["atan2", Math.atan2, [
        ["square", 300000, () => [throws.between(-1, 1), throws.between(-1, 1)]],
        ["colors", 150000, () => [throws.between(-150, 150), throws.between(-150, 150)]],
        ["axes", 100000, (nth) => {
            const free = scaled(-30, 30);
            const axis = pick(AXES);
            return nth % 2 === 1 ? [axis, free] : [free, axis];
        }],
        ["scales", 200000, () => [scaled(-300, 300), scaled(-300, 300)]],
        ["ratios", 200000, () => {
            const y = scaled(-20, 20);
            const apart = Math.floor(throws.next() * 121) - 60;
            const x = y * 2 ** apart * (1 + throws.next());
            return [y, throws.next() < 0.5 ? -x : x];
        }],
        ["faint", 50000, (nth) => (nth % 2 === 1 ? [tiny(), tiny()] : [tiny(), scaled(-1022, -960)])],
        ["edges", EDGES, (nth) => [edge(nth), other(nth)]],
        ["any", 50000, () => [any(), any()]],
        ["pixels", 641601, (nth) => [(Math.floor(nth / 801) - 400) / 2, (nth % 801 - 400) / 2]],
        ["ties", 6144, (nth) => {
            const field = 1 + Math.floor(nth / 12) * 167 % 1990;
            const wide = field + 52 + (nth >> 2) % 3;
            return [float(((nth & 1) << 31) | (field << 20), 0), float(((nth & 2) << 30) | (wide << 20) | 0xfffff, 0xffffffff)];
        }],
        ["misses", MISSED_POINTS.length, (nth) => MISSED_POINTS[nth].map(bits)],
    ]],
    ["exp", Math.exp, [
        ["studio", 400000, () => [throws.between(-40, 40)]],
        ["wide", 200000, () => [throws.between(-750, 720)]],
        ["small", 150000, () => [scaled(-60, -1)]],
        ["faint", 50000, (nth) => [faint(nth)]],
        ["ends", 100000, (nth) => [nth % 3 === 0 ? throws.between(-746, -744) : nth % 3 === 1 ? throws.between(709.5, 710) : throws.between(-708.5, -707.5)]],
        ["edges", EDGES, (nth) => [edge(nth)]],
        ["any", 100000, () => [any()]],
        ["steps", 163841, (nth) => [(nth - 81920) / 2048]],
    ]],
    ["ln", Math.log, [
        ["unit", 250000, () => [throws.between(0, 1)]],
        ["studio", 250000, () => [throws.between(0, 1e9)]],
        ["scales", 250000, () => [Math.abs(scaled(-1022, 1023))]],
        ["near one", 150000, () => [1 - scaled(-53, -5)]],
        ["faint", 50000, () => [Math.abs(tiny())]],
        ["edges", EDGES, (nth) => [edge(nth)]],
        ["any", 50000, () => [any()]],
        ["steps", 262144, (nth) => [(nth + 1) / 256]],
    ]],
    ["cbrt", Math.cbrt, [
        ["unit", 300000, () => [throws.between(0, 1)]],
        ["colors", 300000, () => [throws.between(0, 1e4)]],
        ["signed", 100000, () => [throws.between(-1e6, 1e6)]],
        ["scales", 200000, () => [scaled(-1022, 1023)]],
        ["faint", 50000, () => [tiny()]],
        ["cubes", 50000, () => {
            const root = Math.floor(throws.between(-1e5, 1e5));
            return [root * root * root];
        }],
        ["edges", EDGES, (nth) => [edge(nth)]],
        ["any", 50000, () => [any()]],
    ]],
    ["tanh", Math.tanh, [
        ["studio", 400000, () => [throws.between(-3, 3)]],
        ["wide", 200000, () => [throws.between(-40, 40)]],
        ["small", 200000, () => [scaled(-60, -1)]],
        ["faint", 100000, (nth) => [faint(nth)]],
        ["edges", EDGES, (nth) => [edge(nth)]],
        ["any", 100000, () => [any()]],
    ]],
    ["pow", Math.pow, [
        ["studio", 400000, () => [throws.between(0, 1), pick(POWERS)]],
        ["powers", 200000, () => [throws.between(0, 2), throws.between(-8, 8)]],
        ["scales", 150000, () => [Math.abs(scaled(-8, 8)), scaled(-3, 5)]],
        ["below", 100000, (nth) => [throws.between(-10, 0), nth % 2 === 1 ? Math.floor(throws.between(-9, 10)) : throws.between(-3, 3)]],
        ["large", 100000, () => [Math.abs(scaled(-1022, 1023)), scaled(-10, 10)]],
        ["special", SPECIAL.length ** 2, (nth) => [SPECIAL[Math.floor(nth / SPECIAL.length)], SPECIAL[nth % SPECIAL.length]]],
        ["edges", EDGES, (nth) => [edge(nth), other(nth)]],
        ["any", 50000, () => [any(), any()]],
    ]],
    ["hypot", Math.hypot, [
        ["pair", 300000, () => [throws.between(-1, 1), throws.between(-1, 1)]],
        ["colors", 200000, () => [throws.between(0, 1e4), throws.between(0, 1e4)]],
        ["three", 200000, () => [throws.between(-100, 100), throws.between(-100, 100), throws.between(-100, 100)]],
        ["four", 100000, () => [scaled(-30, 30), scaled(-30, 30), scaled(-30, 30), scaled(-30, 30)]],
        ["one", 50000, () => [any()]],
        ["scales", 100000, () => [scaled(-1022, 1023), scaled(-1022, 1023)]],
        ["faint", 30000, () => [tiny(), tiny(), tiny()]],
        ["special", SPECIAL.length ** 3, (nth) => [SPECIAL[Math.floor(nth / SPECIAL.length ** 2)], SPECIAL[Math.floor(nth / SPECIAL.length) % SPECIAL.length], SPECIAL[nth % SPECIAL.length]]],
        ["edges", EDGES, (nth) => [edge(nth), other(nth)]],
        ["any", 50000, (nth) => (nth % 2 === 1 ? [any(), any()] : [any(), any(), any()])],
        ["none", 1, () => []],
    ]],
];

const hex = (value: number) => {
    view.setFloat64(0, value);
    return view.getBigUint64(0).toString(16).padStart(16, "0");
};
function hashed(hash: number, value: number): number {
    // An unknown result is the same one whatever bits the engine gave it.
    view.setFloat64(0, Number.isNaN(value) ? NaN : value);
    if (Number.isNaN(value)) view.setBigUint64(0, 0x7ff8000000000000n);
    hash = Math.imul(hash ^ view.getUint32(0), 0x01000193) >>> 0;
    return Math.imul(hash ^ view.getUint32(4), 0x01000193) >>> 0;
}

const [mode, which, path] = Deno.args;
const lines: string[] = [];
const dumped: string[] = [];
for (const [name, made, families] of FAMILIES) {
    let inputs = 0;
    for (const [family, count, make] of families) {
        throws = dice(7);
        let hash = 0x811c9dc5;
        const dumping = mode === "dump" && which === `${name} ${family}`;
        for (let nth = 0; nth < count; nth += 1) {
            const all = make(nth);
            const value = made(...all);
            // The inputs are read before the result is hashed: the view is shared.
            if (dumping) dumped.push(`${name} ${all.map(hex).join(" ")} ${hex(value)}`);
            hash = hashed(hash, value);
        }
        inputs += count;
        lines.push(`${name} ${family}: ${hash}`);
    }
    if (mode !== "dump") console.error(`${name}: ${inputs} inputs`);
}
if (mode === "dump") Deno.writeTextFileSync(path, dumped.join("\n") + "\n");
else console.log(lines.join("\n"));
