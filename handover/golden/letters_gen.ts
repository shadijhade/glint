// Prints Rust tables of the code points that ECMAScript's `\p{…}` classes hold, as ranges.
const KINDS: [string, RegExp, string][] = [
    ["LETTERS", /\p{L}/u, "A letter of any script (Unicode's general category L)."],
    ["MARKS", /\p{M}/u, "A mark that goes on a letter (Unicode's general category M)."],
    ["CAPITALS", /\p{Lu}/u, "A capital letter (Unicode's general category Lu)."],
    ["FORMATS", /\p{Cf}/u, "What says how letters are laid out, and is not seen itself (Unicode's general category Cf)."],
    ["PICTURES", /\p{Extended_Pictographic}/u, "What is drawn as a picture, as an emoji is (Unicode's property Extended_Pictographic)."],
];
const out: string[] = [];
for (const [name, kind, doc] of KINDS) {
    const ranges: [number, number][] = [];
    for (let point = 0; point <= 0x10ffff; point += 1) {
        if (point >= 0xd800 && point <= 0xdfff) continue;
        if (!kind.test(String.fromCodePoint(point))) continue;
        const last = ranges[ranges.length - 1];
        if (last && (last[1] === point - 1 || (last[1] === 0xd7ff && point === 0xe000))) last[1] = point;
        else ranges.push([point, point]);
    }
    out.push(`/// ${doc}`);
    out.push(`static ${name}: [(u32, u32); ${ranges.length}] = [`);
    let line = "   ";
    for (const [from, to] of ranges) {
        const one = ` (0x${from.toString(16)}, 0x${to.toString(16)}),`;
        if (line.length + one.length > 118) {
            out.push(line);
            line = "   ";
        }
        line += one;
    }
    out.push(line, "];", "");
}
console.log(out.join("\n"));
