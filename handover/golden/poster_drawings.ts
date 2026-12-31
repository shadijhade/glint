// What drawings.ts makes of the drawings of themes, line by line: a tag, what was asked for as JSON, and what came of
// it as JSON.

import { dice, hashOf } from "studio/making/chance.ts";
import {
    drawingFor,
    placed,
    sizeOf,
} from "studio/making/poster/drawings.ts";
import { type Look, lookOf } from "studio/making/poster/look.ts";
import { plain, withColors, withStyle } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";
import { DRAWINGS, plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));

const MORE: Readonly<Record<string, string>> = {
    ...DRAWINGS,
    // Boxes of all kinds.
    box1: "<svg viewBox='0 0 1.5 2.25'/>",
    box2: "<svg viewBox=\"0 0 16 9'><svg viewBox='1 2 3 4'/>",
    box3: "<svg viewBox='0 0 1e3 20' viewBox='5 5 5 5'/>",
    box4: "<svg viewBox='0 0 1.2.3 - 4'/>",
    box5: "<svg viewBox='\n0\t0\u00a07,8 '/>",
    box6: "<svg viewbox='0 0 7 8'/>",
    box7: "<svg viewBox=''/><svg viewBox='0 0 5 6' />",
    box8: "<svg viewBox='0 0 0 0'/>",
    box9: "viewBox='0,,0,,12,,13'",
    // Roots of all kinds.
    root1: "<svg/>",
    root2: "<svg fill='red'/>",
    root3: "<svg fill='red' fill-opacity='.5' stroke-width = \"3\" strokes='1' opacity=1 opacity-x='1' filler='1'><g/></svg>",
    root4: "text before <svg stroke='@accent'><g/>",
    root5: "<?xml version='1.0'?><svg fill='red'><g/>",
    root6: "<svg:svg fill='red'><g/></svg:svg>",
    root7: "<svg-x fill='red'><g/></svg-x>",
    root8: "<SVG fill='red'><g/></SVG>",
    root9: "<svg fill='a>b'><g/></svg>",
    root10: "<svg fill='red'",
    // Tags and what they say.
    tag1: "<g><g ><g\n><g/><g /><g/ ></g></ g></g ></g/></g fill='x'>",
    tag2: "< g><<g/>><g<g/><g><<<path d='M0'/>",
    tag3: "<path d='a'fill='b'/><path d='a' fill='b'/><path  d  =  'a'   fill\t=\n\"b\" />",
    tag4: "<path d='' fill=\"\" x=''/><path d='it\"s' fill=\"it's\"/><path =x d='M1'/><path d='M1' =x/>",
    tag5: "<path d='1' d='2' d/><path 1='2' _='3' -='4' :='5' x:y='6' y='7'/>",
    tag6: "<path-x d='1'/><path1 d='1'/><path_ d='1'/><path:d='1'/><rect.x/>",
    tag7: "<linearGradient id='a'><stop offset='0' stop-color='@red'/></linearGradient><lineargradient/><CLIPPATH/><clipPath/>",
    tag8: "<!-- <g/> --><![CDATA[<g/>]]><!DOCTYPE g><g d='<g/>'/><g d='</g>'/>",
    // Marks.
    mark1: "<rect id='mark'/><g id='mark'>in it</g><path id=\"mark\" x='@accent' y='1e1' width='0x18' fill='@color'/>",
    mark2: "<rect id='mark ' x='1'/><rect id='Mark'/><rect id='amark'/><rect x='mark'/><rect id='mark' width=''/>",
    mark3: "<rect id='mark' width='-12' x='a' y='' fill='url(#a)'/><rect id='mark' width='7.123456789'/>",
    // Colors and where they come from.
    color1: "<g fill='@accent-50-20'/><g fill='@-50'/><g fill='@accent- 5'/><g fill='@@accent'/><g d='@d'/><g fill='@Accent'/>",
    color2: "<g fill='@window'/><g fill='@window-50'/><g fill='@line'/><g fill='@glow'/><g fill='@patternColor-33'/><g fill='@folder-1e1'/>",
    url1: "<g fill='url(#a)' mask='url(#b-c_d)' clip-path='url(#\u00e4)' stroke='url(#a' x='url( #a)' y='URL(#a)' rx='url(#a)url(#b)'/>",
    href1: "<use href='#a#b'/><use href='a#b'/><use xlink:href=\"#x y\"/><use xlink:href='http://a.b'/><use href='@accent'/><use XLINK:href='#a'/>",
};
const LOOKS = [
    withStyle(withColors(plain("One"), false, { accent: "#aa1155", window: "#eeeeff to #ffeecc" }), {}),
    withStyle(withColors(plain("Two"), false, { accent: "#aa1155 to #2277cc", glow: "#113355 to #774411" }), {}),
    withStyle(withColors(plain("Three"), true, { accent: "#aa1155", glow: "#113355 to #774411", folder: "#00ff00" }), {}),
];
const looks = LOOKS.map((theme, at) => lookOf(theme, seenOf(theme, at === 2)));
const fresh = (at: number): Look => ({ ...looks[at], defs: new Map() });
const USES = [
    { name: "file-image", color: "#12ab9f", sign: "M1 1h9", fit: "" },
    { name: "a b\u00e4_c.d", color: "#FF00FF", sign: "", fit: "xMidYMid slice" },
    { name: "x", color: "", sign: "M0 0", fit: "" },
];

LOOKS.forEach((theme, at) => say("look", at, theme));
for (const [name, drawing] of Object.entries(MORE)) {
    say("size", drawing, sizeOf(drawing).map(String));
    looks.forEach((_, at) => {
        const look = fresh(at);
        const { name: used, color, sign, fit } = USES[at];
        const room = { x: 1.005, y: -2, wide: 30.126, high: 7 };
        const drawn = placed(look, drawing, room, { name: used, color, sign: sign || undefined, fit: fit || undefined });
        // Once more in another room, and in another color.
        const again = placed(look, "<svg><g/></svg>", { x: 0, y: 0, wide: 1, high: 1 }, { name: used, color });
        const other = placed(look, "<svg><path/></svg>", room, { name: used, color: "#010203" });
        say("placed", [drawing, at], [drawn, again, other, ...look.defs]);
    });
}
THEMES.forEach((theme, at) => {
    const all = theme.style?.drawings;
    if (!all) return;
    for (const isDark of [false, true]) {
        const look = lookOf(theme, seenOf(theme, isDark));
        const names = ["scene", "pattern", "folder", "file", "file-image", "place", "head", "cat", "nobody", ""];
        const known = Object.entries(all);
        say("for", [at, isDark], names.map((name) => {
            const one = drawingFor(look, name);
            return one === undefined ? null : known.findIndex(([, drawing]) => drawing === one);
        }));
    }
});

// Drawings that chance puts together of what tags are made of, so many for each seed: all of them as one number.
const BITS = [
    "<", ">", "/", "<g", "<path", "<svg", "</g>", "/>", ">", " ", " ", "\n", "\t", "=", "=", "'", "'", '"', '"', "fill", "id", "d", "x",
    "viewBox=", "viewBox", "mark", "'mark'", "@accent", "@line-40", "@-", "#", "url(#a)", "url(", ")", "href", "xlink:href", "-", ":", "_",
    "0 0 4 4", "'0 0 12,34'", "12", ",", ".", "&", "\u00e4", "<rect", "width", "G", "clipPath", "<clipPath", " fill='red'", ' id="a"',
    " d='M0 0'", " id='mark'", " width='9'", "<!--", "-->", "\u00a0", "\u6771", "<use href='#b'/>", "<rect id='mark' x='3'/>",
];
say("bits", null, BITS);
for (let seed = 1; seed <= Number(Deno.args[0] ?? 150); seed += 1) {
    const { one, whole } = dice(seed);
    const all = Array.from({ length: 40 }, (_, at) => {
        const start = one(["", "<svg", "<svg viewBox='0 0 9 9' ", "<svg><g>"]);
        const drawing = start + Array.from({ length: whole(1, 40) }, () => one(BITS)).join("");
        const look = fresh(at % 3);
        const { name, color, sign } = USES[at % 3];
        const drawn = placed(look, drawing, { x: 0, y: 0, wide: 9, high: 9 }, { name, color, sign });
        return [...sizeOf(drawing), drawn, ...look.defs.values()].join("|");
    }).join("\n");
    say("any", seed, [all.length, hashOf(all)]);
}
