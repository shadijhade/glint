// The signs that a plugin can name for its commands, places, buttons, tabs and menus: those of Lucide, as `signs.json`
// has them. Glint passes over a name that it doesn't know, as the plugin can be for a later version. Nobody would notice a
// slip of the pen, so whoever makes the plugin hears of it here.

import signs from "../signs.json" with { type: "json" };

/** The most names that are suggested for a wrong one, and how long that can be. */
const MOST_NAMES = 3;
const LONGEST_NAME = 50;

/** All names that work, each with what the sign is called today. */
const today = new Map([...Object.keys(signs.names).map((name) => [name, name]), ...Object.entries(signs.before)]);

/** Whether there is a sign that has the name `name`, or had it once. */
export const isSign = (name) => today.has(name);

/**
 * What stands at the end of the sentence that no sign is called `name`: `. Did you mean "trash"?`, or nothing.
 *
 * @param {unknown} name
 */
export function perhaps(name) {
    if (typeof name !== "string" || name.length > LONGEST_NAME) return "";
    // Others write "file-text" as "FileText" or "file_text".
    const spaced = name.replace(/(?<=[a-z0-9])(?=[A-Z])/g, " ").toLowerCase();
    const words = spaced.match(/[a-z0-9]+/g) ?? [];
    const names = [...new Set(nearest(words))].slice(0, MOST_NAMES).map((name) => `"${name}"`);
    if (names.length === 0) return "";
    return `. Did you mean ${new Intl.ListFormat("en", { type: "disjunction" }).format(names)}?`;
}

/** The names of today that come nearest to one of these `words`: written nearly as it is, or else for what they show. */
function nearest(words) {
    const name = words.join("-");
    const written = [...today].map(([each, now]) => ({ now, edits: editsBetween(name, each) }));
    const fewest = Math.min(...written.map(({ edits }) => edits));
    if (fewest <= name.length / 5) return written.filter(({ edits }) => edits === fewest).map(({ now }) => now);

    const each = [...today].map(([name, now]) => {
        const own = name.split("-");
        const all = new Set([...own, ...signs.names[now].flatMap((words) => words.split(/[^a-z0-9]+/i))]);
        const hits = words.filter((word) => all.has(word)).length;
        // First those that say nothing else, then those that have most of the words. A short name is that of a plain sign.
        const isMore = own.some((word) => !words.includes(word));
        return { now, hits, order: [isMore, -hits, own[0] !== words[0], name.length] };
    });
    const compare = (one, other) => one.order.reduce((so, first, at) => so || first - other.order[at], 0);
    const near = each.filter(({ hits }) => hits > 0 && hits >= words.length / 2);
    return near.sort(compare).map(({ now }) => now);
}

/** How many letters have to come, go or change until `one` is `other`. */
function editsBetween(one, other) {
    let before = Array.from({ length: other.length + 1 }, (_, count) => count);
    for (const [row, letter] of [...one].entries()) {
        const now = [row + 1];
        for (const [column, its] of [...other].entries()) {
            const changed = before[column] + (letter === its ? 0 : 1);
            now.push(Math.min(changed, before[column + 1] + 1, now[column] + 1));
        }
        before = now;
    }
    return before.at(-1);
}
