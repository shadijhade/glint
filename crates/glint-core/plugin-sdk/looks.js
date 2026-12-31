// The look of Glint's window: what a plugin knows of it, how it changes that, and what of it stands on a page.

import { ask } from "./now.js";
import { page } from "./person.js";

/** What only Glint can draw, where else a picture would be. */
export class Drawn {
    #written;

    constructor(written) {
        this.#written = written;
    }

    /** As Glint gets it. There are no bytes of it. */
    written() {
        return this.#written;
    }
}

/** What Glint says to `what`, which is for the page that somebody looks at. */
async function said(what, params) {
    const { answer } = await ask(`look.${what}`, { page: page(), ...params });
    return answer;
}

export const looks = {
    now: () => said("now"),
    async wear(theme, { isDark } = {}) {
        await said("wear", { theme, dark: isDark });
    },
    colors: (theme, isDark) => said("colors", { theme, dark: Boolean(isDark) }),
    options: () => said("options"),

    saved: () => said("saved"),
    save: (theme, { over } = {}) => said("save", { theme, over }),
    async forget(name) {
        await said("forget", { name });
    },
    shared: () => said("shared"),

    ideas: ({ isDark, ...wanted } = {}) => said("ideas", { ...wanted, dark: isDark }),
    read: (text, name) => said("read", { text, name }),
    write: (theme) => said("write", { theme }),
    async export(theme) {
        await said("export", { theme });
    },
    async share(theme) {
        await said("share", { theme });
    },
    wallpaper: () => said("wallpaper"),
    point: () => said("point"),

    picture: (theme, { isDark, shows } = {}) => new Drawn({ look: theme, dark: isDark, shows }),
    sign: (sign, { color, theme } = {}) => new Drawn({ sign, color, look: theme }),
    rows: (options) => ({ rows: [...options] }),
    section: (section) => ({ section }),
    wheel: (handles, { id, ...more } = {}) => ({ id, surface: { kind: "wheel", handles: [...handles], ...more } }),
    fill: (of) => ({ surface: { kind: "fill", of } }),
    readings: () => ({ surface: { kind: "contrast" } }),
    blocks: () => ({ surface: { kind: "blocks" } }),
    specks: () => ({ surface: { kind: "specks" } }),
    day: () => ({ surface: { kind: "day" } }),
    places: () => ({ surface: { kind: "places" } }),
    handles: (of) => ({ surface: { kind: "handles", of } }),
    pad: (of) => ({ surface: { kind: "pad", of } }),
    changed: (change) => ({ changed: change }),
};
