// What an agent's words for an option are taken as, or why they aren't: words, colors, fonts, signs and stickers, and
// what the options are told to be.

import { MOST_STICKERS, stickerIn } from "studio/making/agent/stickers.ts";
import { allOptions, keysOf, valuesOf } from "studio/making/agent/told.ts";
import { BAR_PARTS, BESIDE, COLORS, motif, nearest, OF_SIDES, read, readFill } from "studio/making/agent/values.ts";
import { hashOf } from "studio/making/chance.ts";
import { OPTIONS } from "studio/making/options.ts";
import { plainly } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown): void =>
    console.log([tag, plainly(asked), plainly(made)].join("\t"));

say("lists", [], [COLORS, OF_SIDES, BAR_PARTS, MOST_STICKERS]);

const LISTS = [
    COLORS,
    Object.keys(OPTIONS),
    ["still", "floats", "drifts", "glows", "passes"],
    ["folder", "folder-music", "folder-pictures", "file", "file-image"],
    ["", "a", "ab"],
    [],
];
const WORDS = [
    "", "a", "acent", "Accent", "ACCENT!", "accents", "acc", "window color", "side bar", "sidebarr", "tool-bar",
    "glowstrength", "glow", "strength", "corner", "round corners", "float", "glow!", "gloww", "driftss", "fold",
    "folder-musik", "folder-musics", "file-images", "xyz", "ünïcode", "Fußnote", "İstanbul", "K", "🦊", "123", "tab",
    "tabs", "tabmark", "stiker", "stickers", "te", "blu", "bleu", "perple", "grean", "head font", "headfont",
];
for (const [nth, list] of LISTS.entries()) {
    for (const word of WORDS) say("nearest", [nth, word], nearest(word, list) ?? null);
}

const COLOR_WORDS = [
    "#102030", "#ABCDEF", " #abcdef ", "#abc", "#abcd", "#ABCD", "#aabbccdd", "#abcde", "#1234567", "#", "", " ", "white",
    "Black", "red", "rgb(1, 2, 3)", "rgb(1 2 3)", "rgb( 1,2 ,3)", "rgba(10, 20, 30, .5)", "RGB(255,255,255)",
    "rgb(256, 300, 999)", "rgb(1, 2)", "rgb(1, 2, 3", "rgb(1, 2, 3px)", "rgb(1, 2, 3 )", "rgb (1, 2, 3)", "rgb(1234, 2, 3)",
    "rgb(1, 2, 3333)", "rgb(10%, 20%, 30%)", "rgb(-1, 2, 3)", "rgb(1.5, 2, 3)", "rgb(,1,2,3)", "rgbb(1, 2, 3)",
    "#102030 to #405060", "#102030 to #405060 at 90", "#102030 to #405060 at 90deg", "#102030 to #405060 at 90 deg",
    "#102030 to #405060 at 90°", "#102030 TO #405060 AT 45", "#102030  to  #405060  at  -45", "#102030 to #405060 at 725",
    "#102030 to #405060 at -725", "#102030 to #405060 at -0", "#102030 to #405060 at 360", "#102030 to #405060 at 90.5",
    "#102030 to #405060 at", "#102030 to", "to #405060", " to #405060", "#102030 to blue", "blue to #102030",
    "#102030to#405060", "#102030 to #405060 to #708090", "#102030 to #405060 at 90 at 45", "white to black at 180",
    "rgb(1, 2, 3) to rgb(4, 5, 6) at 10", "#102030\tto\n#405060", "#102030 to #405060 at 99999999999999999999999",
    "#102030 to #405060 at 007", "at 90", "to", "to to to", "#102030 at 90", "\u00a0#102030\u3000", "#102030 to #405060 at 90 °",
    "#102030 to #405060 at ٣", "midnight", "transparent", "none", "#10２030",
];
const ODD = [null, true, false, 0, 12, -3.5, 1e300, [], ["#102030"], {}, { a: 1 }];
for (const key of ["window", "accent", "text", "line", "folder", "selection"]) {
    for (const value of [...COLOR_WORDS, ...ODD]) say("fill", [key, value], readFill(key, value));
}

const DRAWN = [[], ["moon"], ["moon", "lamp", "scene", "scene-dark", "tall-ship"]];
const MOTIFS = [
    "", " ", "own:moon", "own:mon", "own:", "own:Moon", "moon", "lamp", "words:Hello", "words:", `words:${"x".repeat(40)}`,
    `words:${"x".repeat(41)}`, `words:${"🦊".repeat(40)}`, `words:${"🦊".repeat(41)}`, "art:lighthouse", "art:Light", "art:",
    "art:a b", "star", "star-half", "star half", "Star", "sTar", "s1-", "-star", "1star", "1", "12", "🦊", "🦊🦊", "🦊 🦊", "★",
    "é", "é1", "!", "…", "\u0301", "你好", "own:scene", "own:tall ship", "tall-ship", "Est. 1924",
    "A rather long text that nobody would take for the name of a sign", "words", "a\n", "a\u00a0b", "ª", "²", "①", "😀b",
];
for (const [nth, drawings] of DRAWN.entries()) {
    for (const value of [...MOTIFS, ...ODD]) say("motif", [nth, value], motif(value, drawings));
}

const LONG = "a value that is so long that nobody would read it to its end, whoever wrote it";
const VALUES = [
    "", " ", "true", "false", "True", "yes", "0", "50", "50.4", "50.5", " 50 ", "-1", "101", "1e2", "0x10", "Infinity", "NaN",
    "50%", "round", "rounded", "Round", "ROUND", "none", "non", "own", "own:moon", "moon", "mica", "Mica", "acrylic", "bold",
    "Bold!", "Georgia", "'Georgia', serif", '"Segoe UI"', "Georgia,serif", ",x", " Georgia", "x".repeat(64), "x".repeat(65),
    "new, paste", "new paste", "new,,paste", "new, pasta", "new,", ",new", "Tools views", LONG, "🦊".repeat(40), "top", "start",
    "strip", "floating", "huge", "large", "small", "paper", "neon", "line", "all", "accent", "folder",
    ...ODD, 100, 100.4, 100.5, 99.5, 0.49, -0.4, 1e-9, ["new"], ["new", "past"], ["new", 1], ["New", "TOOLS"], [["new"]],
];
const FLAG = Object.keys(OPTIONS).find((key) => !OPTIONS[key].of && !OPTIONS[key].isLevel);
/** One option of each kind, and a few that have their own words. */
const KINDS = ["corners", "tabMarks", "head", "icons", "scene", "glowStrength", FLAG, "emblem", "folderSign", "barHides"];
for (const key of [...KINDS, ...Object.keys(BESIDE)]) {
    for (const value of VALUES) say("read", [key, value], read(key, value, ["moon", "scene-dark"]));
}

for (const key of Object.keys(OPTIONS)) say("told", key, valuesOf(key));
say("keys", [], (["colors", "background", "shapes", "files", "bars", "text", "stickers"] as const).map((part) => keysOf(part)));
say("all", [], [allOptions().length, hashOf(allOptions())]);

const STICKERS = [
    {},
    { draw: null },
    { draw: "own:moon" },
    { draw: "moon", at: "top-end", on: "head", x: 40, y: 0, size: 90 },
    { draw: "own:sun" },
    { draw: "sun", at: "top right", on: "header", moves: "float" },
    { draw: "own:moon", at: "TOP", on: "Files", moves: "Still" },
    { draw: "own:moon", x: "40", y: "", size: "big", turn: " 12.5 ", strength: null, room: "1e3" },
    { draw: "own:moon", x: -4001, y: 4001, size: 11, turn: 361, strength: 101, room: -1 },
    { draw: "own:moon", x: 12.5, y: -12.5, size: 99.49, turn: -0.4, strength: 0.5, room: 0 },
    { draw: "own:moon", x: true, y: false, size: [], turn: {}, strength: [50], room: ["a"] },
    { draw: "own:moon", flip: true, mirrors: false, keepsClear: true },
    { draw: "own:moon", flip: "true", mirrors: 0, keepsClear: "no" },
    { draw: "own:moon", color: "accent" },
    { draw: "own:moon", color: "@accent" },
    { draw: "own:moon", color: "@@accent" },
    { draw: "own:moon", color: "#ABCDEF" },
    { draw: "own:moon", color: "@#abcdef" },
    { draw: "own:moon", color: "light" },
    { draw: "own:moon", color: "color" },
    { draw: "own:moon", color: 12 },
    { draw: "own:moon", colour: "accent", opacity: 50, "": 1 },
    { at: "top" },
    { at: ["top"], draw: "own:moon", on: 3, moves: true },
    { draw: 3, at: "nowhere at all" },
    { draw: "🦊", size: 1e300 },
];
for (const given of STICKERS) say("sticker", given, stickerIn(given, ["moon", "lamp"]));
