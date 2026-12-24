// What only the person can give a plugin while it runs: folders, servers, secrets, and their word for what is done with
// their files. Glint asks for it, so a plugin can't make it up.

import { Item } from "./files.js";
import { ask, calls } from "./now.js";
import { unmarked } from "./sides.js";

/** The page that somebody looks at, or whose command they wait for. */
export function page() {
    const page = calls.getStore()?.page;
    if (page === undefined)
        throw new TypeError("Nobody can be asked now: that is for a command, or a button of its page");
    return page;
}

/** What the person picks for the plugin, by what Glint calls it. */
const picks = (what) => ({
    async pick(title, types) {
        const { answer } = await ask(`${what}.pick`, { page: page(), title, types });
        return answer && new Item(answer);
    },
    async all() {
        const { answer } = await ask(`${what}.all`);
        return answer.map((item) => new Item(item));
    },
    async forget(item) {
        await ask(`${what}.forget`, { path: item.path ?? item });
    },
});

export const folders = picks("folders");
export const files = picks("files");

/** The servers that the person lets the plugin reach. */
export const servers = {
    async add(address) {
        const { answer } = await ask("servers.add", { page: page(), address: new URL(address).origin });
        return answer;
    },
    async all() {
        const { answer } = await ask("servers.all");
        return answer;
    },
    async forget(address) {
        await ask("servers.forget", { address: new URL(address).origin });
    },
};

/** Passwords and keys, which Windows keeps for the plugin. */
export const secrets = {
    async get(key) {
        const { answer } = await ask("secret.get", { key });
        return answer;
    },
    async set(key, value) {
        await ask("secret.set", { key, value: value ?? null });
    },
};

/** Has Glint show the person what is to be done with their files, and do it once they agree. */
export async function plan(title, steps) {
    const pathOf = (item) => item?.path ?? item;
    const written = steps.map(({ recycle, move, copy, rename, to }) => {
        if (recycle) return { recycle: pathOf(recycle) };
        if (rename) return { rename: pathOf(rename), to: unmarked(to) };
        return move ? { move: pathOf(move), to: pathOf(to) } : { copy: pathOf(copy), to: pathOf(to) };
    });
    const { answer } = await ask("plan", { page: page(), title, steps: written });
    return answer.map((number) => steps[number]);
}
