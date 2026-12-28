// The look of Glint's window in a test: what it is now, the themes there are, and what the person does with them. Nothing
// is drawn, and the colors that a theme says nothing of are those that Glint comes with.

import { Refused } from "../talk.js";

const SIGNS = { folder: "#f4b429", red: "#dc2626", orange: "#d9730d", yellow: "#b98900", green: "#16a34a" };
const MORE_SIGNS = { teal: "#0d9488", blue: "#2563eb", purple: "#7c3aed", pink: "#db2777" };

/** The colors that all other grounds, lines and texts of a side follow, and the signs. */
const LIGHT = {
    window: "#f1eef4",
    sheet: "#ffffff",
    text: "#1f1b24",
    quiet: "#6b6573",
    line: "#ddd8e3",
    accent: "#db2777",
};
const DARK = {
    window: "#1a181d",
    sheet: "#232127",
    text: "#f3f1f5",
    quiet: "#a39dab",
    line: "#38343e",
    accent: "#f472b6",
};

/** What the colors follow that a theme can have by themselves, by their names. */
const FOLLOW = {
    title: "window",
    sidebar: "window",
    head: "sheet",
    toolbar: "sheet",
    preview: "sheet",
    panel: "sheet",
    card: "sheet",
    selection: "line",
    driveBar: "quiet",
    glow: "accent",
    patternColor: "text",
    weatherColor: "text",
};

/** `look.now` and all else that is asked of the look. */
export class Looks {
    /**
     * What Glint looks like now, and the themes that are saved, that the plugin has had written to a file, and that it
     * has offered to everyone.
     */
    look;
    /** Whether Windows is dark. A look can go with that. */
    #isWindowsDark;
    #shared;
    #wallpaper;
    #options;
    #points;
    #may;

    constructor(
        may,
        { theme, isDark = false, saved = [], shared = [], wallpaper = [], options = [], points = [] } = {},
    ) {
        this.#may = may;
        theme ??= { glint: "theme", version: 1, name: "", style: {} };
        this.look = { theme, isDark, saved: [...saved], exported: [], offered: [] };
        this.#isWindowsDark = isDark;
        this.#shared = shared;
        this.#wallpaper = wallpaper;
        this.#options = options;
        this.#points = [...points];
    }

    now() {
        const { theme, isDark } = this.look;
        return this.#given({ theme, isDark });
    }

    wear({ theme, dark }) {
        this.#given();
        const sides = { light: false, dark: true, system: this.#isWindowsDark };
        Object.assign(this.look, { theme, isDark: dark ?? sides[theme.mode] ?? this.look.isDark });
    }

    colors({ theme, dark }) {
        const all = { ...(dark ? DARK : LIGHT), ...SIGNS, ...MORE_SIGNS, ...theme.style?.[dark ? "dark" : "light"] };
        const follow = Object.entries(FOLLOW).map(([name, other]) => [name, all[name] ?? all[other]]);
        return this.#given({ ...all, ...Object.fromEntries(follow) });
    }

    options() {
        return this.#given(this.#options);
    }

    saved() {
        return this.#given(this.look.saved);
    }

    save({ theme, over }) {
        this.#given();
        const { look } = this;
        const isTaken = (name) => look.saved.some((saved) => saved.name === name);
        const first = theme.name || "My look";
        let name = first;
        for (let number = 2; !over && isTaken(name); number += 1) name = `${first} ${number}`;
        look.saved = [...look.saved.filter((saved) => saved.name !== name), { ...theme, name }];
        return { answer: name };
    }

    forget({ name }) {
        this.#given();
        this.look.saved = this.look.saved.filter((saved) => saved.name !== name);
    }

    shared() {
        return this.#given(this.#shared);
    }

    ideas({ count = 6, seed = 1, dark }) {
        const isDark = dark ?? seed % 2 === 0;
        const accent = (number) => `#${((number * 0x35a7c1) % 0xffffff).toString(16).padStart(6, "0")}`;
        const idea = (_, at) => ({
            glint: "theme",
            version: 1,
            name: `Idea ${seed + at}`,
            mode: isDark ? "dark" : "light",
            style: { [isDark ? "dark" : "light"]: { accent: accent(seed + at) } },
        });
        return this.#given(Array.from({ length: Math.min(count, 24) }, idea));
    }

    read({ text }) {
        this.#given();
        const read = JSON.parse(text);
        if (read?.glint !== "theme") throw new Error("That is no theme");
        if (!read.name) throw new Error("The theme has no name");
        return { answer: read };
    }

    write({ theme }) {
        return this.#given(JSON.stringify(theme, undefined, 2));
    }

    export({ theme }, _, acts) {
        this.#given();
        acts();
        this.look.exported.push(theme);
    }

    share({ theme }, _, acts) {
        this.#given();
        acts();
        this.look.offered.push(theme);
    }

    wallpaper() {
        return this.#given(this.#wallpaper);
    }

    point(_, __, acts) {
        this.#given();
        acts();
        if (!this.#points.length)
            throw new Error("The plugin asks for a part of the window, and the test has no `points`");
        return { answer: this.#points.shift() };
    }

    /** What the plugin gets, if its plugin.json asks for that. */
    #given(answer) {
        if (!this.#may.some(({ looks }) => looks)) {
            throw new Refused('nothing in "may" lets the plugin have to do with the `looks` of Glint');
        }
        return { answer };
    }
}
