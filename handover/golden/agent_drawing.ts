// What is wrong with a drawing that an agent has written, how large it is, how many shapes it has, and whether all of its
// colors are its own: of good ones, of odd ones, and of such as chance has damaged.

import { checked, INKS, isFixed, shapesIn, sizeOf } from "studio/making/agent/drawing.ts";
import { type Dice, dice, hashOf } from "studio/making/chance.ts";
import { DRAWINGS, plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown): void =>
    console.log([tag, plainly(asked), plainly(made)].join("\t"));

/** A drawing without its text where nothing was taken off it. */
const seen = (text: string) => {
    const { svg, wrong, notes } = checked(text);
    const said = [svg === text ? 0 : svg.length > 400 ? hashOf(svg) : svg, wrong, notes];
    return [said, sizeOf(text), shapesIn(text), isFixed(text)];
};

say("inks", [], INKS);
const box = (inside: string, more = "") => `<svg viewBox='0 0 48 48'${more}>${inside}</svg>`;
const ODD = [
    ...Object.values(DRAWINGS),
    "",
    " ",
    "<svg",
    "<svg>",
    "</svg><svg>",
    "<svg></svg>",
    "<svg/>",
    "<svgs viewBox='0 0 1 1'><path/></svgs>",
    "Here it is:\n```svg\n<svg viewBox='0 0 48 48'><path d='M0 0h9'/></svg>\n```\nI hope you like it.",
    "<svg viewBox='0 0 48 48'><path d='M0 0h9'/></svg> and <svg viewBox='0 0 9 9'><rect width='4'/></svg>",
    "<svgx/><svg viewBox='0 0 48 48'><path d='M0 0h9'/></svg>",
    "<svg\tviewBox='0 0 48 48'><path d='M0 0h9'/></svg>",
    "<svg width='20' height='10'><path d='M0 0h9'/></svg>",
    "<svg width='20px' height='1.5em'><path d='M0 0h9'/></svg>",
    "<svg width='+3e1x' height='-.5'><path d='M0 0h9'/></svg>",
    "<svg width='0' height='abc'><path d='M0 0h9'/></svg>",
    "<svg width='1e' height='1e+'><path d='M0 0h9'/></svg>",
    "<svg width='Infinite' height='0x10'><path d='M0 0h9'/></svg>",
    "<svg width='.' height='..5'><path d='M0 0h9'/></svg>",
    "<svg width='20'><path d='M0 0h9'/></svg>",
    "<svg xwidth='20' xheight='20'><path d='M0 0h9'/></svg>",
    "<svg viewBox='0 0 48 48' width='1' height='2'><path stroke-width = '4' d='M0 0h9'/></svg>",
    "<svg viewBox='0 0 0 48' width='3' height='4'><path d='M0 0h9'/></svg>",
    "<svg viewBox=''  width='3' height='4'><path d='M0 0h9'/></svg>",
    "<svg viewBox=\"0 0 '1' 2\"><path d='M0 0h9'/></svg>",
    "<svg viewbox='0 0 48 48'><path d='M0 0h9'/></svg>",
    "<svg xviewBox='0 0 48 48'><path d='M0 0h9'/></svg>",
    "<svg x-viewBox='0 0 48 48'><path d='M0 0h9'/></svg>",
    "<svg data='viewBox=1'><path d='M0 0h9'/></svg>",
    "<svg viewBox='1,2,3,4,5'><path d='M0 0h9'/></svg>",
    "<svg viewBox='0 0 1e2 0x10'><path d='M0 0h9'/></svg>",
    box(""),
    box("<g/>"),
    box("<g><path/></g>"),
    box("<g><path/>"),
    box("<path/></g>"),
    box("<g><path/></G>"),
    box("<svg viewBox='0 0 1 1'><path/></svg>"),
    box("<paths/><path-x/><path:x/>"),
    box("<path/>", " onload='x'"),
    box("<path onclick='x' On='y' once='z' son='w'/>"),
    box("<path/>", " xmlns:xlink='http://www.w3.org/1999/xlink'"),
    box("<path fill='#12345' stroke='#1234567'/><path fill='#xyz'/><path fill='#ABC' stroke='#abcd'/><path fill='#aabbccdd'/>"),
    box("<path fill='@acent' stroke='@Accent'/><path fill='@accent-0'/><path fill='@accent-00' stroke='@accent-100'/>"),
    box("<path fill='@' stroke='@-40'/><path fill='@accent-5' stroke='@ACCENT-05'/><path fill='@ accent'/>"),
    box("<path fill=' @accent ' stroke=\" #ffffff \"/>"),
    box("<path fill='red' stroke='currentColor'/>"),
    box("<path style='fill:#fff;stroke:@nobody'/>"),
    box("<path style='fill : @teal ; stroke : #12'/>"),
    box("<path style=\"fill:'#12'\"/>"),
    box("<path nofill='#12' my-fill='#12' fill-opacity='#12' xfill='#12'/>"),
    box("<path fill='url(#a)'/>"),
    box("<path fill='url(#a)'/><linearGradient id='a'/>"),
    box("<path fill='url( \"#a\" )'/><path fill=\"url('#b' )\"/><path fill='url(#)'/><path fill='url(a#b)'/>"),
    box("<path fill='url(#a) #12'/>"),
    box("<use href='#a'/><use xlink:href='#b'/><use xhref='#c'/><use href=' #d'/><use href='x'/>"),
    box("<use href='#a'/><g id='a'/><g id=\"a b\"/><use href='#a b'/>"),
    box("<path filter='url(#f)'/><filter id='f'><feGaussianBlur stdDeviation='3'/></filter>"),
    box("<filter id='f'><feGaussianBlur stdDeviation='3'/></filter><feFlood/><path/>"),
    box("<style>path { fill: #12 }</style><path/>"),
    box("<marker id='m'><path/></marker><path marker-end='url(#m)'/>"),
    box("<text>a</text><tspan/><image/><pattern/><foreignObject/><animate/><animateTransform/><script/>"),
    box("<title>A</title><desc>B</desc><metadata/><sodipodi:namedview/><path/>"),
    box("<path d='M0 0' hidden/>"),
    box("<path d=M0 fill=red/>"),
    box("<path d='M0 0' fill/>"),
    box("<path 1='2' -a='3' a.b='4' a:b='5' _='6'/>"),
    box("<path a='1'b='2'/>"),
    box("<path a = '1'  b\n=\t\"2\"/>"),
    box("<path d='a>b'/><path d=\"a<b\"/>"),
    box("<path d='a/><path/>"),
    box("<path d=\"it's\"/>"),
    box("< path/><1/><path/>"),
    box("a < b <path/>"),
    box("<path/><"),
    box("<!-- <path> --><path/>"),
    box("<!-- a --><!-- b"),
    box("<!-- a -- > --><path/>"),
    box("<path/ ><path //><path / >"),
    box("<é/><path é='1'/>"),
    box("<path d='é🦊'/>é🦊<é"),
    box("<path/>", " fill='#abcdef'"),
    box("<path fill='#abc'/>"),
    box("<path fill='#abcdef' stroke='@accent'/>"),
    box("<path fill='#abcdef'/>x@y"),
    box("<path fill='#abcdef'/>x@1"),
    box("<path fill='#ABCDEF'/>"),
    box(`<path d='${"M0 0h9".repeat(11000)}'/>`),
    box(`<path d='${"M0 0h9".repeat(10900)}'/>`),
];
for (const text of ODD) say("odd", text, seen(text));

const GOOD = THEMES.flatMap(({ style }) => Object.values<string>(style?.drawings ?? {})).filter(
    (svg) => typeof svg === "string" && svg.length < 1500,
);
const ALL = [...new Set([...Object.values(DRAWINGS), ...GOOD])];
say("many", [], ALL.length);
for (const svg of ALL) say("whole", svg, seen(svg));

/** `text` with something in it that isn't as it was. */
function damaged(text: string, chance: Dice): string {
    const at = Math.floor(chance.next() * text.length);
    const far = at + 1 + Math.floor(chance.next() * 12);
    const signs = "<>/='\"@#:;- \n-->x";
    const sign = signs[Math.floor(chance.next() * signs.length)];
    const way = Math.floor(chance.next() * 4);
    if (way === 0) return text.slice(0, at) + text.slice(far);
    if (way === 1) return text.slice(0, at) + sign + text.slice(at);
    if (way === 2) return text.slice(0, at) + sign + text.slice(at + 1);
    return text.slice(0, at) + text.slice(at, far) + text.slice(at);
}
const chance = dice("damaged");
const SHORT = ALL.filter((svg) => svg.length > 40 && svg.length < 900);
for (let nth = 0; nth < 400; nth += 1) {
    let text = SHORT[Math.floor(chance.next() * SHORT.length)];
    for (let left = 1 + Math.floor(chance.next() * 3); left > 0; left -= 1) text = damaged(text, chance);
    // Half of a sign is none that a Rust text could have.
    if (text.isWellFormed()) say("damaged", text, seen(text));
}
