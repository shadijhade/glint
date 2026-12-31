// What is read as a pad: drawings as the pad writes them and as Glint writes them again, texts by other hands that are
// drawings of cells or are not, and drawings with a slip of the pen in them. Each text is here with what it gave.

import { dice } from "studio/making/chance.ts";
import {
    BEGINS,
    emptyPad,
    isAlike,
    type Pad,
    padIn,
    resized,
    svgOf,
} from "studio/making/pixels.ts";
import { markOf, noise, patched, plain, textOf } from "./pixels_help.ts";

const INKS = ["@text", "@accent", "#ffffff", "@teal"];
const SIDES = [8, 12, 16, 24, 32];

/** A drawing as Glint writes it again: with double quotes, and what a path says in another order. */
const rewritten = (svg: string): string =>
    svg
        .replace("<svg ", '<svg xmlns="http://www.w3.org/2000/svg" ')
        .replaceAll(/fill='([^']*)' (.*?)d='([^']*)'/g, 'd="$3" $2 fill="$1"');

/** A drawing as a look has it: its first path ends with moves to places of its own, where nothing is drawn. */
function named(svg: string, number: number): string {
    const moves = number
        .toString(8)
        .padStart(8, "0")
        .replace(/(.)(.)/g, "M$1 $2");
    return svg.replace("z'/>", `z${moves}'/>`);
}

// Drawings of pads, read again. The pads are thrown here and there in the same way, so only what was read is here.
for (let seed = 0; seed < 60; seed += 1) {
    const size = SIDES[seed % SIDES.length];
    const pad = patched(size, INKS.slice(0, 1 + (seed % 4)), seed);
    const svg = svgOf(pad);
    const read = [svg, rewritten(svg), named(svg, seed * 7919)].map(padIn);
    const alike = read.map((other) => (other && isAlike(other, pad) ? 1 : 0)).join("");
    console.log(`round ${seed} ${alike} ${read.map((other) => markOf(textOf(other))).join(" ")}`);
    if (seed < 3) console.log(rewritten(svg));
    if (seed < 3) console.log(named(svg, seed * 7919));
}
for (let seed = 0; seed < 20; seed += 1) {
    const pad = noise(SIDES[seed % SIDES.length], INKS.slice(0, 1 + (seed % 4)), seed);
    console.log(`noise ${seed} ${isAlike(padIn(svgOf(pad)) ?? emptyPad(0), pad) ? 1 : 0}`);
}
for (const pad of [BEGINS[0].pad, resized(BEGINS[0].pad, 32), emptyPad(8)]) {
    console.log(`again ${markOf(rewritten(svgOf(pad)))} ${markOf(textOf(padIn(rewritten(svgOf(pad)))))}`);
}

const HEAD = "<svg viewBox='0 0 8 8' shape-rendering='crispEdges'>";
const SQUARE = "<path fill='@a' d='M1 1h2v2h-2z'/>";
const whole = (paths: string, head = HEAD): string => `${head}${paths}</svg>`;
const path = (d: string, fill = "@a"): string => whole(`<path fill='${fill}' d='${d}'/>`);

/** Texts by hand: what the frame may be like. */
const FRAMES: readonly string[] = [
    whole(SQUARE),
    whole(SQUARE, "<svg viewBox='0 0 8 8'>"),
    whole(SQUARE, '<svg viewBox="0 0 8 8">'),
    whole(SQUARE, "<svg viewBox=\"0 0 8 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 8 8\">"),
    whole(SQUARE, "<svg  viewBox='0 0 8 8'>"),
    whole(SQUARE, "<svg\tviewBox='0 0 8 8'>"),
    whole(SQUARE, "<svg\nviewBox='0 0 8 8'>"),
    whole(SQUARE, "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 8 8' width='96' height='96'>"),
    whole(SQUARE, "<svg viewBox='0 0 8 8'\n  shape-rendering='crispEdges'\n>"),
    whole(SQUARE, "<svg id='viewBox=' viewBox='0 0 8 8'>"),
    whole(SQUARE, "<svg id=\"viewBox='0 0 12 12'\" viewBox='0 0 8 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 9 9' viewBox='0 0 8 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 8 9' viewBox='0 0 8 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 8 8' viewBox='0 0 9 9'>"),
    whole(SQUARE, "<svg myviewBox='0 0 12 12' viewBox='0 0 8 8'>"),
    whole(SQUARE, "<svgviewBox='0 0 8 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 8 8' >"),
    whole(SQUARE, "<svg viewBox='0 0 8 8'/>"),
    whole(SQUARE, "<svg viewBox='0 0 008 008'>"),
    whole(SQUARE, "<svg viewBox='0 0 08 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 8 08'>"),
    whole(SQUARE, "<svg viewBox='0 0 0000000000000000000000000000000016 0000000000000000000000000000000016'>"),
    whole(SQUARE, "<svg viewBox='0 0 99999999999999999999999 99999999999999999999999'>"),
    whole(SQUARE, "<svg viewBox='0 0 8 80'>"),
    whole(SQUARE, "<svg viewBox='0 0 80 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 8  8'>"),
    whole(SQUARE, "<svg viewBox=' 0 0 8 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 8 8 '>"),
    whole(SQUARE, "<svg viewBox='0,0,8,8'>"),
    whole(SQUARE, "<svg viewBox='0 0 8.0 8.0'>"),
    whole(SQUARE, "<svg viewBox='0 0 +8 +8'>"),
    whole(SQUARE, "<svg viewBox='1 1 8 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 10 10'>"),
    whole(SQUARE, "<svg viewBox='0 0 0 0'>"),
    whole(SQUARE, "<svg viewBox='0 0 1 1'>"),
    whole(SQUARE, "<svg viewBox='0 0 12 12'>"),
    whole(SQUARE, "<svg viewBox='0 0 16 16'>"),
    whole(SQUARE, "<svg viewBox='0 0 24 24'>"),
    whole(SQUARE, "<svg viewBox='0 0 32 32'>"),
    whole(SQUARE, "<svg viewBox='0 0 64 64'>"),
    whole(SQUARE, "<svg viewbox='0 0 8 8'>"),
    whole(SQUARE, "<svg viewBox = '0 0 8 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 \u0668 \u0668'>"),
    whole(SQUARE, "<svg title='a>b' viewBox='0 0 8 8'>"),
    whole(SQUARE, "<svg viewBox='0 0 8 8' title='a>b'>"),
    whole(SQUARE, "<SVG viewBox='0 0 8 8'>"),
    whole(SQUARE, " <svg viewBox='0 0 8 8'>"),
    `${whole(SQUARE)}\n`,
    `${whole(SQUARE)} `,
    `\n${whole(SQUARE)}`,
    `<?xml version='1.0'?>${whole(SQUARE)}`,
    whole(""),
    whole(" "),
    whole(`${SQUARE} `),
    whole(` ${SQUARE}`),
    whole(`${SQUARE}\n${SQUARE}`),
    whole(`${SQUARE}${SQUARE}`),
    whole(`${SQUARE}<circle r='4'/>`),
    whole(`<circle r='4'/>${SQUARE}`),
    whole(`<g>${SQUARE}</g>`),
    whole(`<!-- a square -->${SQUARE}`),
    whole("<path fill='@a' d='M1 1h2v2h-2z'></path>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z'>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' />"),
    whole("<path  fill='@a'  d='M1 1h2v2h-2z'/>"),
    whole("<path\tfill='@a' d='M1 1h2v2h-2z'/>"),
    whole("<path\nfill='@a' d='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a'\nd='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z'/ >"),
    whole("<path fill='@a' d='M1 1h2v2h-2z'//>"),
    whole("<Path fill='@a' d='M1 1h2v2h-2z'/>"),
    whole("<path/>"),
    whole("<path />"),
    whole("<path fill='@a'/>"),
    whole("<path d='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a' d=''/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z'/><path />"),
    whole("<path fill='@a' d='M1 1h2v2h-2z'/><path fill='@b' d='M0 0h8v8h-8z'/>"),
    whole("<path fill='@b' d='M0 0h8v8h-8z'/><path fill='@a' d='M1 1h2v2h-2z'/>"),
    "<svg viewBox='0 0 16 16'><circle r='4'/></svg>",
    "<svg viewBox='0 0 8 8'>",
    "<svg viewBox='0 0 8 8'></svg>",
    "<svg viewBox='0 0 8 8'/>",
    "<svg ",
    "<svg >",
    "<svg",
    "",
    "</svg>",
    `${whole(SQUARE)}</svg>`,
    `${whole(SQUARE)}${whole(SQUARE)}`,
    whole(SQUARE).replace("</svg>", "</SVG>"),
    whole(SQUARE).replace("</svg>", "</svg >"),
];

/** Texts by hand: what a path may say of itself. */
const SAID: readonly string[] = [
    whole("<path d='M1 1h2v2h-2z' fill='@a'/>"),
    whole('<path fill="@a" d="M1 1h2v2h-2z"/>'),
    whole("<path fill=\"@a\" d='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a\" d='M1 1h2v2h-2z'/>"),
    whole("<path fill=@a d='M1 1h2v2h-2z'/>"),
    whole("<path fill = '@a' d='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a'd='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a' fill='@b' d='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a' d='M0 0h1v1z' d='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' d=''/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' stroke='@b'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' stroke=''/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' id='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' data-of='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' _='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' 1='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' x:y='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' \u00e9='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' x\u00e9='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' __proto__='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' constructor='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' D='x'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' Fill='@b'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' title='it's'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' title=\"it's\"/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' title='say \"d\" x='1''/>"),
    whole("<path title=' d=\"M0 0h8v8h-8z\"' fill='@a' d='M1 1h2v2h-2z'/>"),
    whole("<path title=\" fill='@b'\" fill='@a' d='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' title='a\nb'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' title='a\rb'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' title='a\u2028b'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' title='a\u2029b'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' title='a\u0085b'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' title='a\tb'/>"),
    whole("<path fill='@a' d='M1 1h2\nv2h-2z'/>"),
    whole("<path fill='@a\n' d='M1 1h2v2h-2z'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' a='\n' fill='@b'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' a=' fill='@b'/>"),
    whole("<path fill='@a' d='M1 1h2v2h-2z' fill-opacity='.01'/>"),
    whole("<path fill='@sheet' fill-opacity='.01' d='M0 0h1v1z'/>"),
    whole("<path fill='@sheet' fill-opacity='.01' d='M0 0h1v1z'/><path fill='@a' d='M1 1h2v2h-2z'/>"),
    whole("<path fill='nothing at all' fill-opacity='.01' d='not a path' stroke='x'/>"),
    whole("<path fill-opacity='.01'/>"),
    whole("<path fill-opacity='.01' fill-opacity='1' fill='@a' d='M1 1h2v2h-2z'/>"),
    whole("<path fill-opacity='1' fill-opacity='.01' fill='@a' d='M1 1h2v2h-2z'/>"),
    ...[
        "0.01",
        "1e-2",
        "1E-2",
        "0.010",
        "00.01",
        "+.01",
        "-.01",
        " .01 ",
        "\t.01",
        ".01\u00a0",
        "\ufeff.01",
        ".01\ufeff",
        "\u0085.01",
        ".01\u0085",
        "\u2003.01\u3000",
        "\u180e.01",
        "\u200b.01",
        "\u001c.01",
        ".01e0",
        ".1e-1",
        "10e-3",
        "0.01000000000000000020816681711721685",
        "0.010000000000000001",
        "0.0100000000000000019",
        "0.009999999999999999",
        ".02",
        "1",
        "0",
        "",
        " ",
        "0.01px",
        "1%",
        ".01.",
        "0x.01",
        "0x1",
        ".0_1",
        "Infinity",
        "NaN",
        "1/100",
        "0,01",
        ".01f",
        "1e-2 ",
        "1 e-2",
        "1e -2",
        "..01",
    ].map((much) => whole(`<path fill='nothing' fill-opacity='${much}' d='nothing'/>${SQUARE}`)),
];

/** Texts by hand: what an ink may look like. */
const FILLS: readonly string[] = [
    "@a",
    "@accent",
    "@Accent",
    "@ACCENT",
    "@a-b",
    "@-",
    "@1",
    "@a_b",
    "@a b",
    "@",
    "@@a",
    "@\u00e9",
    "@a\u017f",
    "@\u212a",
    "#123456",
    "#abcdef",
    "#ABCDEF",
    "#AbCdEf",
    "#12345",
    "#1234567",
    "#12345g",
    "#fff",
    "#12345\u0661",
    "#\uff11\uff12\uff13\uff14\uff15\uff16",
    "123456",
    "red",
    "none",
    "",
    " @a",
    "@a ",
    "rgb(1,2,3)",
    "url(#a)",
    "currentColor",
].map((fill) => path("M1 1h2v2h-2z", fill));

/** Texts by hand: the ways that a path may go. */
const WAYS: readonly string[] = [
    "M1 1h2v2h-2z",
    "M1 1h2v2h-2v-2z",
    "M1 1h2v2h-2v-2",
    "M1 1h2v2h-2",
    "M1 1h2v2",
    "M1 1h2",
    "M1 1",
    "z",
    "h1",
    "v1",
    "h2v2h-2z",
    "M1 1v2h2v-2z",
    "M1 1v2h2v-2h-2z",
    "M3 3h-2v-2h2z",
    "m1 1h2v2h-2z",
    "m1 1h2v2h-2zm3 3h1v1h-1z",
    "M1 1h2v2h-2zM4 4h1v1h-1z",
    "M1 1h2v2h-2zm4 4h1v1h-1z",
    "M1 1h2v2h-2zh1v1h-1z",
    "M1 1h2v2h-2zz",
    "M1 1zh2v2h-2z",
    "M0 0h8v8h-8zM2 2h4v4h-4z",
    "M0 0h8v8h-8zM2 2v4h4v-4z",
    "M0 0h8v8h-8zM0 0h8v8h-8z",
    "M0 0h8v8h-8zM0 0v8h8v-8z",
    "M1 1h2v2h-2zM2 2h2v2h-2z",
    "M1 1h1v1h1v1h-2z",
    "M1 1h1v1h1v1h-1v-1h-1z",
    "M1 1h2v2z",
    "M1 1h2v2h-1z",
    "M1 1v2h2z",
    "M1 1h2v1h-1v1z",
    "M1 1h2v2h-2M5 5z",
    "M1 1h2v2h-2zM0 0",
    "M1 1h2v2h-2zM0 0M0 0M3 7M1 2",
    "M0 0M0 0M3 7M1 2M1 1h2v2h-2z",
    "M-1 -1h3v3h-3z",
    "M-5 -5h20v20h-20z",
    "M6 6h9v9h-9z",
    "M8 0h1v8h-1z",
    "M9 0h1v8h-1z",
    "M0 8h8v1h-8z",
    "M0 -1h8v1h-8z",
    "M-3 2h4v1h-4z",
    "M1 1h-0v2h2v-2z",
    "M1 1h+2v2h-2z",
    "M1 1h2 v2h-2z",
    "M1 1 h2v2h-2z",
    " M1 1h2v2h-2z",
    "M1 1h2v2h-2z ",
    "M1,1h2v2h-2z",
    "M 1 1h2v2h-2z",
    "M1  1h2v2h-2z",
    "M1 1h2v2h-2Z",
    "M1 1H3V3H1Z",
    "M1 1h2v2h-2zZ",
    "M1 1l2 0v2h-2z",
    "M1 1h2.0v2h-2z",
    "M1 1h2.5v2h-2.5z",
    "M1.5 1h2v2h-2z",
    "M1 1h2e0v2h-2z",
    "M1 1h02v002h-2z",
    "M01 01h2v2h-2z",
    "M1 1h--2v2h-2z",
    "M1 1h-v2h-2z",
    "M1 1hv2h-2z",
    "M1 1h2v2h-2zM",
    "M1 1h2v2h-2zM1",
    "M1 1h2v2h-2zM1 ",
    "M1h2v2h-2z",
    "M1 1 1h2v2h-2z",
    "M1 1h2 2v2h-2z",
    "M1 1h2v2h-2z1",
    "M1 1h2v2h-2z 1",
    "1 1h2v2h-2z",
    "M1 1h\u0662v2h-2z",
    "M1 1h2v2h\u22122z",
    "M1 1h99999999999999999999v2h-99999999999999999999z",
    "M1 1h9007199254740993v2h-9007199254740993z",
    "M99999999999999999999 1h2v2h-2z",
    "M1 99999999999999999999h2v2h-2z",
    "M1 1h2v99999999999999999999h-2z",
    "M1 1h2v-99999999999999999999h-2z",
    `M1 1h2v2h-2zM0 0v${"9".repeat(400)}h3v-${"9".repeat(400)}z`,
    `M0 0h${"9".repeat(400)}h-${"9".repeat(400)}v3h2v-3z`,
    `M${"9".repeat(400)} 0v-${"9".repeat(400)}v8z`,
    "M1 1h2v2h-2zM-0 -0h1v1h-1z",
    "M3 0v8h-3v-8zM8 0v8h-3v-8z",
    "M0 0v8h3v-8z",
    "M0 0h3v8h-3zM0 0h3v8h-3zM0 0v8h3v-8z",
    "M2 0v8M5 8v-8",
    "M2 0v8M5 8v-8z",
    "M2 0v8zM5 8v-8z",
    "M2 0v8h3v-8z",
    "M2 0v8h3v-8",
    "M2 0v8h3",
    "M2 0v4h3v-4zv8",
].map((d) => path(d));

for (const text of [...FRAMES, ...SAID, ...FILLS, ...WAYS]) {
    console.log(`in ${plain(text)}`);
    console.log(`out ${textOf(padIn(text))}`);
}

// Slips of the pen: a sign too few or too many, another one, or two that changed places.
const SIGNS = "Mmhvz0123456789- '\"/<>=@#.adfilptx\n";
for (let seed = 0; seed < 420; seed += 1) {
    const throws = dice(seed);
    const pad = patched(8, INKS.slice(0, 1 + (seed % 3)), throws.whole(0, 40));
    let text = seed % 6 === 5 ? rewritten(svgOf(pad)) : svgOf(pad);
    for (let slips = throws.whole(1, 3); slips > 0; slips -= 1) {
        const at = throws.whole(0, text.length - 1);
        const sign = SIGNS[throws.whole(0, SIGNS.length - 1)];
        const kind = throws.whole(0, 4);
        if (kind === 0) text = text.slice(0, at) + text.slice(at + 1);
        else if (kind === 1) text = text.slice(0, at) + sign + text.slice(at);
        else if (kind === 2) text = text.slice(0, at) + sign + text.slice(at + 1);
        else if (kind === 3) text = text.slice(0, at) + text.slice(at + 1, at + 2) + text[at] + text.slice(at + 2);
        else text = text.slice(0, at) + text.slice(at, at + 9) + text.slice(at);
    }
    console.log(`in ${plain(text)}`);
    console.log(`out ${textOf(padIn(text))}`);
}
