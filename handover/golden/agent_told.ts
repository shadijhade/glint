// All that an agent is told before it does anything: the guide, the wish, the tools and what they take. And what the
// person reads of it: what an agent is at, and what a program has to be told.

import { ABOUT, type Desk, toolsFor, wishOf } from "studio/making/agent.ts";
import { deedOf } from "studio/making/agent/deeds.ts";
import { GUIDE } from "studio/making/agent/guide.ts";
import { PROGRAMS } from "studio/making/agent/programs.ts";
import { hashOf } from "studio/making/chance.ts";
import { plainly } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown): void =>
    console.log([tag, plainly(asked), plainly(made)].join("\t"));

for (const [name, { when, text }] of Object.entries(GUIDE)) {
    const parts = text().split("\n\n");
    say("topic", name, [when, text().length, hashOf(text()), parts.map(hashOf)]);
}
say("about", [], ABOUT);

const languages = "ar cs de en en-GB en-US es fa fr he hi id it ja ko nl pl pt-BR pt-PT ru sv tr uk vi zh-CN zh-TW";
for (const language of languages.split(" ")) {
    const around = { language, isDark: false, goesOn: false, hasLook: false, name: "" };
    say("wish", ["Warmer", around], wishOf("Warmer", around));
}
const flags = [false, true];
for (const isDark of flags)
    for (const goesOn of flags)
        for (const hasLook of flags)
            for (const hasPictures of flags)
                for (const isLong of flags) {
                    const [name, before] = [isDark ? "Harbor" : "", goesOn !== isLong ? ["A quiet port", "Rain"] : []];
                    const around = { language: "en", isDark, goesOn, hasLook, name, before, hasPictures, isLong };
                    say("wish", ["  Warmer,\n and “soft” \n", around], wishOf("  Warmer,\n and “soft” \n", around));
                }

const WAYS = [
    { command: "C:\\Program Files\\Glint\\Glint.exe", args: ["agent", "theme-studio"] },
    { command: 'D:\\a "b"\\ü\\glint.exe', args: [] },
];
for (const { id, name, file, menu, language, write } of PROGRAMS) {
    const facts = [name, file, menu, language].map((fact) => fact ?? null);
    for (const way of WAYS) say("program", [id, way], [facts, write(way)]);
}

const tools = toolsFor({ work: {} } as unknown as Desk);
for (const { name, about, reads, takes } of tools) say("tool", name, [about, reads ?? false, takes ?? null]);

const GIVEN = [
    {},
    { name: "scene" },
    { name: "head-dark" },
    { name: "folder-music", for: "sticker" },
    { name: "moon", for: "emblem" },
    { name: "moon", for: "folder_sign" },
    { name: "moon", for: "later" },
    { name: "file" },
    { name: "place-home-light" },
    { name: "pattern" },
    { what: "head", side: "dark" },
    { what: "icons" },
    { what: "window", side: "dark" },
    { what: "tiles", side: "both" },
    { what: "pattern", side: "light" },
    { take: 2, from: "dark", mend: true },
    { from: "light", mend: false },
];
for (const tool of [...tools.map(({ name }) => name), "no_such_tool"]) {
    for (const given of GIVEN) for (const seen of ["light", "dark"] as const) {
        say("deed", [tool, given, seen], deedOf(tool, given as object, seen));
    }
}
