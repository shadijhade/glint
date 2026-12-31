import { dice, hashOf } from "studio/making/chance.ts";
import { schemeIn } from "studio/making/schemes.ts";

/** What a scheme needs, as Kitty writes it. Each case below stands before it, so that what it gives is seen. */
const NEEDED = "\nbackground #010101\nforeground #020202\ncolor1 #111111\ncolor3 #131313\ncolor4 #141414";

const kitty = `## name: Mocha
background            #1e1e2e
foreground            #CDD6F4
selection_foreground  #1e1e2e
active_tab_background #cba6f7
color1  #f38ba8
color3  #f9e2af
color4  #89b4fa
color12 #74c7ec`;

const ghostty = `palette = 1=#f38ba8
palette = 3=#f9e2af
palette = 4=#89b4fa
palette = 12=#74c7ec
background = 1e1e2e
foreground = cdd6f4
selection-background = 585b70`;

const foot = `[colors-dark]
background=1e1e2e
foreground=cdd6f4
regular1=f38ba8
regular3=f9e2af
regular4=89b4fa
bright4=74c7ec
[colors-light]
background=eff1f5`;

const alacritty = `[colors.primary]
background = "#1e1e2e"
foreground = "#cdd6f4"
[colors.search.matches]
background = "#a6adc8"
[colors.selection]
background = "#585b70"
text = "#aabbcc"
[colors.cursor]
cursor = "#f5e0dc"
text = "#111111"
[colors.normal]
black = "#45475a"
red = "#f38ba8"
green = "#a6e3a1"
yellow = "#f9e2af"
blue = "#89b4fa"
magenta = "#f5c2e7"
cyan = "#94e2d5"
white = "#bac2de"
[colors.bright]
black = "#585b70"
blue = "#74c7ec"
magenta = "#f5c2e8"`;

const yaml = `colors:
  primary:
    background: '0x1e1e2e'
    foreground: '0xcdd6f4'
  selection:
    background: '0x585b70'
  normal:
    red: '0xf38ba8'
    yellow: '0xf9e2af'
    blue: '0x89b4fa'
  bright:
    blue: '0x74c7ec'`;

const wezterm = `[colors]
background = "#1e1e2e"
foreground = "#cdd6f4"
cursor_bg = "#f5e0dc"
selection_bg = "#585b70"
ansi = [
    "#45475a", "#f38ba8", "#a6e3a1", "#f9e2af",
    "#89b4fa", "#f5c2e7", "#94e2d5", "#bac2de",
]
brights = ["#585b70", "#f38ba8", "#a6e3a1", "#f9e2af", "#74c7ec", "#f5c2e7", "#94e2d5", "#a6adc8"]
[metadata]
name = "Mocha"`;

function iterm(colors: Record<string, readonly (number | string)[]>): string {
    const all = Object.entries(colors).map(([key, rgb]) => {
        const says = ["Red", "Green", "Blue"].map((part, at) => {
            const much = typeof rgb[at] === "number" ? Number(rgb[at]) / 255 : rgb[at];
            return much === undefined ? "" : `<key>${part} Component</key>\n<real>${much}</real>`;
        });
        return `<key>${key} Color</key>\n<dict>\n${says.join("\n")}\n</dict>`;
    });
    return `<plist version="1.0"><dict>${all.join("\n")}</dict></plist>`;
}

const plist = {
    Background: [30, 30, 46],
    Foreground: [205, 214, 244],
    "Ansi 1": [243, 139, 168],
    "Ansi 3": [249, 226, 175],
    "Ansi 4": [137, 180, 250],
    "Ansi 12": [116, 199, 236],
};

const texts: string[] = [
    kitty,
    ghostty,
    foot,
    alacritty,
    yaml,
    wezterm,
    iterm(plist),
    kitty.replaceAll("\n", "\r\n"),
    alacritty.replaceAll("\n", "\r\n"),
    wezterm.replaceAll("\n", "\r\n"),
    yaml.replaceAll("\n", "\r"),
    kitty.replaceAll("\n", "\u2028"),
    foot.toUpperCase(),
    alacritty.replaceAll("[colors.", "[Colors-Dark."),
    alacritty.replaceAll("[colors.", "[colors-light."),
    alacritty.replaceAll("[colors.", "[colors"),
    alacritty.replaceAll("[colors.", "  [").replaceAll("]", "]  \t"),
    alacritty.replaceAll("[colors.", "[colors.").replaceAll("]", "] # the colors"),
    yaml.replaceAll("colors:", "Colors-dark:").replaceAll("'", '"'),
    yaml.replaceAll("0x", "0X").replaceAll(":", " :"),
    yaml.replaceAll("0x", "").replaceAll("'", ""),
    yaml.replaceAll("bright:", "bright: # those"),
    wezterm.replaceAll("[", "{").replaceAll("]", "}"),
    wezterm.replaceAll("ansi", "Ansi"),
    wezterm.replaceAll("ansi = ", "xansi = "),
    wezterm.replaceAll("ansi = ", "the.ansi="),
    wezterm.replaceAll("brights = ", "brights\n=\n"),
    wezterm.replaceAll('"#45475a", ', '"#45475a", "#0000001", "#00000g", #AbCdEf, '),
    wezterm.replaceAll("]\nbrights", "\nbrights"),
    wezterm.replaceAll('name = "Mocha"', "name = 'Mocha Latte'  "),
    wezterm.replaceAll('name = "Mocha"', 'name = ""'),
    wezterm.replaceAll('name = "Mocha"', "name ="),
    wezterm.replaceAll('name = "Mocha"', "name =   "),
    wezterm.replaceAll('name = "Mocha"', "name = \t\r\n"),
    wezterm.replaceAll('name = "Mocha"', "name:\n\n  next line\nmore"),
    wezterm.replaceAll('name = "Mocha"', "name: '\nthe line after'"),
    wezterm.replaceAll('name = "Mocha"', "name = \"'x"),
    wezterm.replaceAll('name = "Mocha"', "rename = No\nname_of = No\nnames = No\n-- Name : Sí, \u00e9t\u00e9 \u2603\ttab"),
    wezterm.replaceAll('name = "Mocha"', "name = one\nname = two"),
    wezterm.replaceAll('name = "Mocha"', "\n\n ;; \n // NAME=A\u2028B\u2029C\rD"),
    wezterm.replaceAll('name = "Mocha"', "name = \u00a0\ufeff padded \u3000"),
    `name\u2028=\u2028"split"${NEEDED}`,
    `1name = no\n_name = no\n.name = yes${NEEDED}`,
    `name == twice${NEEDED}`,
    `name = \\ "back\\slash"${NEEDED}`,
    iterm({ ...plist, Cursor: [1, 2, 3], Selection: [4, 5, 6], "Cursor Text": [7, 8, 9], Bold: [9, 9, 9] }),
    iterm({ ...plist, "Ansi 0": [0, 0, 0], "Ansi 15": [255, 255, 255], "Ansi 16": [1, 1, 1], "Ansi 007": [7, 7, 7] }),
    iterm({ ...plist, "Selected Text": [1, 1, 1], "Background Color": [9, 9, 9], " ": [1, 1, 1], Magenta: [5, 5, 5] }),
    iterm({ ...plist, "Ansi 2": ["1e-1", "2.5", "-0.5"], "Ansi 5": [".5", "5.", "1e0"], "Ansi 6": ["0.25"] }),
    iterm({ ...plist, "Ansi 2": ["1E-1", "0.5", "0.5"], "Ansi 5": ["0.5 ", "0.5", "0.5"], "Ansi 6": [] }),
    // Parts that are no numbers.
    iterm({ ...plist, "Ansi 2": ["1.2.3", "0.5", "0.5"], "Ansi 5": ["0.5", "--", "1e"], "Ansi 6": ["e", ".", "-"] }),
    iterm({ ...plist, "Ansi 1": ["1e400", "-1e400", "1-1"], "Ansi 3": ["0.5", "e5", "0.25"], "Ansi 4": ["-.5e-1", "1.e1", "-e"] }),
    iterm({ ...plist, Cursor: ["..", "0.5", "1e-"], Selection: ["5e", "1", "0-"], "Ansi 9": ["0.5", "1e+1", "0.5"] }),
    iterm({ ...plist, "Ansi 0": ["1e5", ".e1", "0e0"], "Ansi 2": ["00.5", "-0", "1e-400"], "Ansi 5": ["--1", "1--1", "-1-"] }),
    iterm({ ...plist, "Ansi 6": ["e-1", "1ee1", "1e1e1"], "Ansi 7": ["1.5e", "-.", "-.e"], "Ansi 8": ["1.-", ".5.", "5.e-1"] }),
    iterm({ ...plist, "Ansi 10": ["-5.e-1", ".5e1", "000"], "Ansi 11": ["0.5e", "1e1.5", "1e-1.5"], "Ansi 13": ["-e-", "0.50", "5e-1"] }),
    iterm(plist).replaceAll("</key>\n<dict>", "</key><dict>").replaceAll("</key>\n<real>", "</key> \t <real>"),
    iterm(plist).replaceAll("<key>Ansi 4 Color</key>", "<key>Ansi 4 Color</key><string>x</string>"),
    iterm(plist).replaceAll("Ansi 12 Color", "Ansi 12 Color Color"),
    iterm(plist).replaceAll("Ansi 12 Color", "Bright Ansi 4 color"),
    iterm(plist).replaceAll("Red Component", "red Component"),
    `${iterm(plist)}<key>Ansi 1 Color</key><dict><key>Red Component</key><real>1</real></dict>`,
    `${iterm(plist)}<key>Ansi 2 Color</key><dict><key>Red Component</key><real>1</real>`,
    `<key>Ansi 9 Color</key><key>Ansi 2 Color</key><dict><key>Green Component</key><real>1</real></dict>${iterm(plist)}`,
    `${kitty}\n${wezterm}\n${iterm({ "Ansi 1": [1, 2, 3], Background: [4, 5, 6] })}`,
    `color1 #aaaaaa\ncolor1 #bbbbbb\nCOLOR3: "#CCCCCC"\ncolor4='0XDDDDDD'\ncolor_5 0xeeeeee\ncolor.6\t#abcdef${NEEDED}`,
    `ansi1 #aaaaaa\nansi_2 #bbbbbb\nregular3 #cccccc\nbright3 #dddddd\npalette12 #eeeeee\nbright8 #ffffff${NEEDED}`,
    `color16 #aaaaaa\ncolor99999999999999999999999 #bbbbbb\ncolor007 #cccccc\nbright07 #dddddd\ncolor-1 #eeeeee${NEEDED}`,
    `palette = 2 = #aaaaaa\npalette=5=#bbbbbb\npalette  =  6  =  #cccccc\npalette = 7 #dddddd\npalette = x=#eeeeee${NEEDED}`,
    `palette = 9=#aaaaaa junk\npalette = 10 = "#bbbbbb"\npalette = 11 123456\ncolor = 123456\nx = 1 123456${NEEDED}`,
    `black #aaaaaa\nMagenta #bbbbbb\npurple #cccccc\ncyan: #dddddd\nwhite=#eeeeee\ngreen\u00a0#abcabc${NEEDED}`,
    `cursor #aaaaaa\ncursor_color #bbbbbb\nselection #cccccc\nbg #dddddd\nfg #eeeeee${NEEDED}`,
    `cursor_bg #aaaaaa\nselection-bg #bbbbbb\nselection.background #cccccc\nselection_background_color #dddddd${NEEDED}`,
    `cursor-color #aaaaaa\ncursorColor #bbbbbb\ncursor color #cccccc\ncolorcolor #dddddd\nbluecolor #eeeeee${NEEDED}`,
    `background #aaaaaaa\nforeground #aaaaa\nred #aaaaaa_\nyellow #aaaaaa-b\nblue #aaaaaa.${NEEDED}`,
    `background ##aaaaaa\nforeground "'#aaaaaa\nred 0x#aaaaaa\nyellow #0xaaaaaa\nblue \u00a0\u2003=\u3000#bbbbbb${NEEDED}`,
    `background = = #aaaaaa\nforeground := #aaaaaa\nred :#aaaaaa\nyellow\t\t#abcdef\nblue=#fedcba!${NEEDED}`,
    `  // background #aaaaaa\n-- foreground: #bbbbbb\n# red=#cccccc\n; yellow = "#dddddd"\n\t* blue #eeeeee${NEEDED}`,
    `1background #aaaaaa\n_foreground #bbbbbb\n9 red #cccccc\n(yellow) #dddddd\n"blue" #eeeeee${NEEDED}`,
    `"blue": "#eeeeee",\n'red':'#cccccc'\n{yellow:#dddddd}\nbackground.color: #abcdef\nforeground-color = #fedcba${NEEDED}`,
    `[selection]\nbackground #aaaaaa\nforeground #bbbbbb\nred #cccccc\ncolor2 #dddddd\n[other]\nblue #eeeeee${NEEDED}`,
    `[bright]\nred #aaaaaa\ncolor1 #bbbbbb\nbackground #cccccc\nmagenta #dddddd\n[normal]\nred #eeeeee\n[colors]${NEEDED}`,
    `bright:\nred #aaaaaa\nnormal :\nblue #bbbbbb\nprimary:   \nbackground #cccccc\ncursor:\ncursor #dddddd\n[colors]${NEEDED}`,
    `[colors.dark.primary]\nbackground #aaaaaa\n[colors-darker]\nforeground #bbbbbb\n[colors-dark]\nred #cccccc${NEEDED}`,
    `[COLORS.NORMAL]\nRED #AAAAAA\n[colors.]\nblue #bbbbbb\n[.normal]\nyellow #cccccc\n[colors]${NEEDED}`,
    `[a b]\nred #aaaaaa\n[]\nblue #bbbbbb\n[x] y\nyellow #cccccc\nfoo: bar\ngreen #dddddd${NEEDED}`,
    `[tab\u00e9]\nred #aaaaaa\nprimary:\u00a0\ncolor2 #bbbbbb\n-dash-:\ncolor5 #cccccc\n[colors]${NEEDED}`,
    `ansi = [#aaaaaa]\nbrights = {#bbbbbb, #cccccc}\nansi=[]\nbrights = [#dddddd${NEEDED}`,
    `ansi = [#aaaaaa} brights=[#bbbbbb]${NEEDED}`,
    `ansi = [\n#a1a1a1 #a2a2a2,#a3a3a3;#a4a4a4\t#a5a5a5\n#a6a6a6 #a7a7a7 #a8a8a8 #a9a9a9 #a0a0a0]${NEEDED}`,
    `ansi ansi = [#aaaaaa]ansi=[#bbbbbb, "#cccccc"]9ansi=[#dddddd]_brights=[#eeeeee]-brights=[#ffffff]${NEEDED}`,
    `constants = 5\nansi\u00a0=\u2028[\u3000#aaaaaa\u3000]${NEEDED}`,
    "",
    "background: #1e1e2e; color: #cdd6f4",
    "red #f38ba8, blue #89b4fa",
    '{ "background": 1 }',
    NEEDED,
    NEEDED.replaceAll("\n", " "),
    NEEDED.replaceAll("color4", "color5"),
    NEEDED.replaceAll("#", ""),
    NEEDED.replaceAll(" #", "\u2028#"),
    `name: only a name${NEEDED.replaceAll("background", "back")}`,
];

for (const text of texts) {
    console.log(JSON.stringify(text));
    console.log(schemeIn(text, "Pasted") ?? "none");
}

/** What lines of a terminal's colors are made of, and what else can stand in one. */
const LEADS = ["", "", "", "  ", "\t", "# ", "// ", "-- ", "; ", '"', "- ", "(", "1", "_", "\u00e9 "];
const KEYS = [
    "background", "foreground", "red", "yellow", "blue", "magenta", "color", "color1", "color12", "ansi", "ansi3",
    "palette", "palette = 4", "palette=12", "regular2", "bright", "bright5", "cursor", "cursor_bg", "cursor_color",
    "selection", "selection-background", "bg", "fg", "Color7", "x", "\u00e9", "name", "Name", "black", "white",
    "BLUE", "the.red", "9red", "_blue", "green-", "text", "color16", "palette = 15", "bright07", "constructors",
];
const SEPS = [" ", "  ", "\t", "=", " = ", ": ", ":", " : ", "", " == ", "\u00a0", "=\u2028", " :="];
const OPENS = ["", "", '"', "'", "\"'", "#", "0x", "0X", '"#', "'0x", "##", "# "];
const HEXES = [
    "1e1e2e", "CDD6F4", "f38ba8", "00ff7f", "123456", "abcde", "abcdefg", "1234567", "12345", "zzzzzz", "ABCDEF",
    "0a0b0c",
];
const TRAILS = ["", "", '"', "'", " ", " # more", ";", ",", "_", "-x", ".5", "g", "0"];
const HEADS = [
    "[colors]", "[colors.primary]", "[colors.normal]", "[colors.bright]", "[colors.cursor]", "[colors.selection]",
    "[colors-dark]", "[colors-light]", "[other]", "bright:", "normal:", "selection:", "primary:", "colors:",
    "  [colors.bright]  ", "[Colors.Bright]", "[colors.bright] # x", "x: y", "[]", "[a b]", "cursor :",
    "[colors-dark.normal]", "[colors.search.matches]", "\u00e9:",
];
const LISTS = [
    "ansi = [#a1a1a1, #a2a2a2, #a3a3a3]",
    "brights = {\"#b1b1b1\", '#b2b2b2'}",
    "ansi=[#c1c1c1 #c2c2c2 #c3c3c3 #c4c4c4 #c5c5c5 #c6c6c6 #c7c7c7 #c8c8c8 #c9c9c9]",
    "ansi = [",
    "brights = []",
    "Ansi = [#d1d1d1]",
    "xansi = [#d2d2d2]",
    "x.brights\n=\n[#d3d3d3, #D4D4D4x, #d5d5d5]",
    "ansi = [#e1e1e1}",
    "ansi == [#e2e2e2]",
];
const NAMES = [
    'name = "A"', "name: B b ", "# name: C", "Name='D'", 'name = ""', "name =", "name:   ", "rename = E",
    "name_f = F", "  // NAME : G\u2028H", "name = 'I\"J", "name\n=\nK", "name = \u00a0", ".name=L\rM",
];
const ITERMS = [
    "<key>Ansi 1 Color</key><dict><key>Red Component</key><real>0.5</real></dict>",
    "<key>Background Color</key>\n<dict><key>Blue Component</key> <real>1e-1</real><key>Green Component</key><real>.25</real></dict>",
    "<key>Ansi 4 Color</key><dict><key>Red Component</key><real>2</real>",
    "<key>Cursor Color</key> <dict></dict>",
    "<key>Ansi 12 Color Color</key><dict><key>Green Component</key><real>1</real></dict>",
    "<key>ansi 3 Color</key><dict><key>Red Component</key><real>1</real><key>Red Component</key><real>0</real></dict>",
    "<key> Color</key><dict></dict>",
    "<key>Selection Color</key><string/><dict></dict>",
    "<key>Foreground Color</key><dict><key>Green Component</key><real>-1</real><key>Blue Component</key><real>0.999</real></dict>",
    "<key>Ansi 2 Color</key><dict><key>Red Component</key><real>1.2.3</real><key>Blue Component</key><real>-</real></dict>",
    "<key>Selection Color</key><dict><key>Green Component</key><real>e</real><key>Blue Component</key><real>.5</real></dict>",
    "<key>Ansi 9 Color</key><dict><key>Blue Component</key><real>1e</real><key>Red Component</key><real>1-1</real></dict>",
];
const ENDS = ["\n", "\n", "\n", "\r\n", "\r", "\u2028", "\n\n", " "];

/** A scheme that has every color, under a head that begins it anew. */
const WHOLE = [
    "\n[colors]\nbackground #010101\nforeground #020202\ncursor #030303\nselection #040404\n",
    "color0 #101010\ncolor1 #111111\ncolor2 #121212\ncolor3 #131313\ncolor4 #141414\ncolor5 #151515\n",
    "color6 #161616\ncolor7 #171717\ncolor8 #181818\ncolor9 #191919\ncolor10 #1a1a1a\ncolor11 #1b1b1b\n",
    "color12 #1c1c1c\ncolor13 #1d1d1d\ncolor14 #1e1e1e\ncolor15 #1f1f1f",
].join("");

// Texts thrown together of these words, a hundred at a time: what stands for all that is found in them.
console.log("by chance");
console.log(JSON.stringify([LEADS, KEYS, SEPS, OPENS, HEXES, TRAILS, HEADS, LISTS, NAMES, ITERMS, ENDS, [WHOLE]]));
const throws = dice(77);
const base = schemeIn(WHOLE, "Pasted");
let others = 0;
for (let round = 0; round < 60; round += 1) {
    const all: string[] = [];
    for (let time = 0; time < 100; time += 1) {
        let text = "";
        const count = throws.whole(1, 8);
        for (let line = 0; line < count; line += 1) {
            const kind = throws.whole(0, 9);
            if (kind <= 5) {
                for (const words of [LEADS, KEYS, SEPS, OPENS, HEXES, TRAILS]) text += throws.one(words);
            } else {
                text += throws.one([HEADS, LISTS, NAMES, ITERMS][kind - 6]);
            }
            text += throws.one(ENDS);
        }
        text += WHOLE;
        const found = schemeIn(text, "Pasted") ?? "none";
        if (found !== base) others += 1;
        all.push(found);
    }
    console.log(hashOf(all.join("\n")));
}
console.error(`${others} of 6000 are not the scheme alone`);
