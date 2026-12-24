// @ts-self-types="./glint.d.ts"
// The module `glint`: all that the code of a plugin has beside the language itself. `glint.d.ts` says what each part is
// for.

import { ask } from "./now.js";
import { page } from "./person.js";

export { agents } from "./agents.js";
export { find, itemAt, itemsAt, temporaryFolder } from "./files.js";
export { inflate } from "./inflate.js";
export { looks } from "./looks.js";
export { fetch, nearby } from "./net.js";
export { app, tidy } from "./now.js";
export { ui } from "./page.js";
export { files, folders, plan, secrets, servers } from "./person.js";
export { pictureOf } from "./picture.js";
export { Exited, canRun, run } from "./run.js";
export { Refused, isForPerson } from "./talk.js";
export { format, words } from "./words.js";

/** What a plugin is. It is as it was given: this tells an editor what belongs in it. */
export function plugin(plugin) {
    return plugin;
}

/** What the plugin keeps from one time to the next. */
export const store = {
    async get(key) {
        const { answer } = await ask("store.get", { key });
        return answer;
    },
    async set(key, value) {
        await ask("store.set", { key, value: value ?? null });
    },
};

/** Has all thumbnails drawn anew that Glint has from the plugin. */
export async function renewThumbnails() {
    await ask("renew", { page: page() });
}
