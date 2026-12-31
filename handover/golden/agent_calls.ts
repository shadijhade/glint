// What an agent hears of its tools, what it sees, and what becomes of the look: whole talks, call by call, with what the
// person does meanwhile. "all" as an argument has all themes go through it.

import { type Desk, type Look, type Reply, type Shown, toolsFor } from "studio/making/agent.ts";
import { RAILWAY } from "studio/making/agent/guide/railway.ts";
import { STATION } from "studio/making/agent/guide/station.ts";
import { hashOf } from "studio/making/chance.ts";
import { added, begun, type History, hereIn, withHere, wentTo } from "studio/making/history.ts";
import { isSame, plain, type Theme, withColors } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";
import { type Call, callsFor, filled, spotted } from "./agent_deeds.ts";
import { asRead, plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown): void =>
    console.log([tag, plainly(asked), plainly(made)].join("\t"));

const isAll = process.argv.includes("all");
const printOf = (text: string): unknown => (text.length < 200 ? text : [text.length, hashOf(text)]);
const sidesOf = (theme: Theme) => ({ light: seenOf(theme, false), dark: seenOf(theme, true) });

class Hands {
    theme: Theme;
    isDark: boolean;
    sides;
    history: History;
    constructor(theme: Theme, isDark: boolean) {
        [this.theme, this.isDark, this.sides] = [theme, isDark, sidesOf(theme)];
        this.history = begun({ theme, isDark, label: "As it was", at: 0 });
    }
    catchUp = () => Promise.resolve();
    change(label: string, make: (theme: Theme) => Theme, { isDark = this.isDark } = {}): Promise<void> {
        this.#wear(make(this.theme), isDark);
        const here = hereIn(this.history);
        if (!isSame(here.theme, this.theme) || here.isDark !== isDark)
            this.history = added(this.history, { theme: this.theme, isDark, label, at: 0 });
        return Promise.resolve();
    }
    turn(isDark: boolean): Promise<void> {
        this.#wear(this.theme, isDark);
        this.history = withHere(this.history, { isDark });
        return Promise.resolve();
    }
    call(words: Partial<Theme>): void {
        this.theme = { ...this.theme, ...words };
        this.history = withHere(this.history, { theme: this.theme });
    }
    goTo(id: number): Promise<void> {
        this.history = wentTo(this.history, id);
        const { theme, isDark } = hereIn(this.history);
        this.#wear(theme, isDark);
        return Promise.resolve();
    }
    #wear(theme: Theme, isDark: boolean): void {
        [this.theme, this.isDark, this.sides] = [theme, isDark, sidesOf(theme)];
    }
}

/**
 * The places of the themes that an agent can get. Some of the others say what no theme says any more once Glint has read
 * it, such as a number as a word.
 */
const READ = THEMES.flatMap((theme, nth) =>
    plainly(asRead(theme)) === plainly(theme) && theme.style?.stickers !== null ? [nth] : [],
);

/** One talk about a theme. */
async function talks(at: number, theme: Theme, isDark: boolean, calls: readonly Call[]): Promise<void> {
    const work = new Hands(theme, isDark);
    const from = Math.max(0, READ.indexOf(at));
    const thought = READ.slice(from, from + 3);
    say("begin", [at, isDark, thought], hashOf(JSON.stringify(theme)));
    let reply: Reply = {};
    let asked: readonly Look[] = [];
    let isDone = false;
    const shown: Shown[] = [
        { name: "bay.jpg", data: new Uint8Array([1]), colors: [{ color: "#264653", share: 0.634 }, { color: "#aabbcc", share: 0.005 }] },
        { name: "wall.png", data: new Uint8Array([2]), colors: [] },
    ];
    const desk: Desk = {
        work,
        pictures: () => (at % 2 ? shown : []),
        sidesOf: (theme) => Promise.resolve(sidesOf(theme)),
        read: (text) => Promise.resolve(JSON.parse(text)),
        ideas: ({ count, isDark, words, colors }) => {
            asked = [];
            const made = thought.map((nth) => ({ ...THEMES[nth], name: `${count} ${isDark} ${words} ${colors}` }));
            return Promise.resolve(made);
        },
        png: (svg) => Promise.resolve(new TextEncoder().encode(`${svg.length} ${hashOf(svg)}`)),
        pixels: (svg) => Promise.resolve(spotted(svg, 520, 330)),
        asks: (question, looks) => {
            asked = looks;
            return Promise.resolve({ ...reply });
        },
        done: () => void (isDone = true),
        say: (text) => text,
    };
    const tools = new Map(toolsFor(desk).map((tool) => [tool.name, tool]));
    for (const [name, input, answered] of calls) {
        reply = answered ?? {};
        asked = [];
        isDone = false;
        let told: unknown = null;
        if (name === "I turn") await work.turn(!work.isDark);
        else if (name === "I paint") await work.change("My folders", (theme) => withColors(theme, work.isDark, input as Record<string, string>));
        else if (name === "I go back") await work.goTo(work.history.moments[0].id);
        else {
            const { text, pictures } = await tools.get(name)!.does(filled(input), { signal: new AbortController().signal });
            told = [printOf(text), (pictures ?? []).map((picture) => (picture.length < 3 ? [...picture] : new TextDecoder().decode(picture)))];
        }
        const { history } = work;
        const looks = asked.map(({ name, theme, isDark }) => [name, hashOf(JSON.stringify(theme)), isDark ?? null]);
        say("call", [name, input, answered ?? null], [
            told,
            hashOf(JSON.stringify(work.theme)),
            work.isDark,
            [history.here, history.moments.length, hereIn(history).label],
            looks,
            isDone,
        ]);
    }
}

const steps = (all: typeof RAILWAY): Call[] => [
    ...all.map(({ tool, input }): Call => [tool, input as object]),
    ["check_theme", {}],
    ["see_theme", { side: "both" }],
    ["see_theme", { side: "both", what: "icons" }],
    ["get_theme", {}],
];
await talks(-1, plain(), false, steps(RAILWAY));
await talks(-1, plain(), true, steps(STATION));
for (const nth of READ) if (isAll || nth % 19 === 4) await talks(nth, THEMES[nth], nth % 2 === 0, callsFor(nth));
