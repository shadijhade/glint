// What other programs look like in the colors of a theme, line by line: a tag, what was asked for as JSON, and what came
// of it as JSON.

import { dice, hashOf } from "studio/making/chance.ts";
import { screenOf } from "studio/making/screens.ts";
import { FORMS } from "studio/making/take.ts";
import { seenOf } from "studio/test/seen.ts";
import { plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));

THEMES.forEach((theme, at) => {
    for (const isDark of [false, true]) {
        const [seen, other] = [seenOf(theme, isDark), seenOf(theme, !isDark)];
        const drawn = FORMS.map((form, nth) => screenOf(form.id, form.write(theme, seen, isDark, (at + nth) % 2 ? other : undefined), seen));
        say("screens", [at, isDark], drawn.flatMap((svg) => [svg.length, hashOf(svg)]));
        if (at === 3 && isDark) FORMS.forEach((form, nth) => say("whole", [at, isDark, form.id, (at + nth) % 2 === 1], drawn[nth]));
    }
});
// Files that nobody would make.
const TEXTS: readonly (readonly [form: string, text: string])[] = [
    ["terminal", ""],
    ["terminal", 'background: "#112233"\nforeground="#445566" red #778899, green:#AABBCC; blue = "#ddeeff'],
    ["terminal", "--red: #111111; ----green: #222222; red: #333333; a.b-c: #444444 yellow:#5555555 yellow:#66666g yellow:#777777"],
    ["alacritty", "magenta = '#123456'\nmagenta = \"#123456\"\npurple = \"#654321\""],
    ["alacritty", " magenta = \"#123456\"\npurple = \"#654321\""],
    ["alacritty", "x\u2028magenta = \"#123456\"\u2029purple = \"#654321\""],
    ["alacritty", "x\rmagenta = \"#123456\"\r\npurple = \"#654321\" cyan\u00a0:\n\n\u3000#abcabc-white:#fefefe.black=#010101"],
    ["terminal", "\u00e4red: #101010 r\u00e4ed: #202020 \"green\" : \"#303030\" 'blue': '#404040' white\"\":#505050"],
    ["obsidian", ".theme-light { --background-primary: #ffffff; --text-normal: #111111 }\n.theme-dark { --background-primary: #232127; --text-normal: #eeeeee; --h1-color: #ff00ff }"],
    ["obsidian", "a .theme-dark { --background-primary: #232127; }\r.theme-x { --h1-color:#010203;--background-primary: #232127;}"],
    ["obsidian", "--text-normal: #111111"],
    ["css", "nothing in it is read"],
    ["gimp", "GIMP Palette\nName: x\n#\n255   0  12\tone\n  1 2 3\ttwo\n\n \n 4\t5\n6\t\n999 0 0\t\n7 8 9 ten\n 10 11 12"],
    ["gimp", "1 2 3\t4 5 6\t\n7\n8\n9\t10\t11 12\t#aabbcc #AABBCC #aabbcc #ddeeff0 #ddeef"],
    ["base16", ""],
    ["tokens", "#111111#222222 ##333333 #44444 4 #555555_ #666666- #77777g #88888888 \u00e4#999999\u00e4"],
    ["nobody", Array.from({ length: 40 }, (_, at) => `#${String(at + 10).repeat(3)}`).join(" ")],
    ["nobody", Array.from({ length: 16 }, (_, at) => `#${String(at + 10).repeat(3)}`).join(" ")],
    ["nobody", Array.from({ length: 17 }, (_, at) => `#${String(at + 10).repeat(3)}`).join(" ")],
];
const [LIGHT, DARK] = [seenOf(THEMES[3], false), seenOf(THEMES[0], true)];
TEXTS.forEach(([form, text], at) => say("odd", [form, text, at], at % 2 ? screenOf(form, text, LIGHT) : screenOf(form, text, DARK)));

// Files that chance puts together, so many for each seed: all that is drawn of them as one number.
const BITS = [
    "background", "foreground", "red", "green", "magenta", "purple", "magenta = ", "\nmagenta = ", "--", "-", ".", "text-normal", "h1-color",
    "background-primary", "--background-primary: #232127;", "\n.theme-", ".theme-", "\r", "\n", "\n", "\u2028", " ", " ", "\t", "\t", ":", ":", "=", "= ",
    '"', '"', "'", "#112233", "#AbCdEf", "#778899", "#12345", "#1234567", "#", "\u00e4", "_", "1", "255", "12", "300", ";", "{", "}", "\u00a0",
];
say("bits", null, BITS);
for (let seed = 1; seed <= Number(Deno.args[0] ?? 150); seed += 1) {
    const { one, whole } = dice(seed);
    const all = Array.from({ length: 24 }, (_, at) => {
        const text = Array.from({ length: whole(1, 60) }, () => one(BITS)).join("");
        return screenOf(["terminal", "obsidian", "gimp"][at % 3], text, at % 2 ? LIGHT : DARK);
    }).join("\n");
    say("any", seed, [all.length, hashOf(all)]);
}
