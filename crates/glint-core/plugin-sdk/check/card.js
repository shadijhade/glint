// What a plugin needs for its card in the marketplace: a line that fits there, and a picture.

import { picturesOf } from "./folder.js";
import { inOneLine, linesOf, textOf } from "./text.js";

/** So many characters take two or three lines on a card. */
const [SHORTEST, LONGEST] = [60, 140];

const NO_PICTURE =
    "It has no picture. Put a screenshot of the plugin at work into the folder `pictures`: PNG, JPEG or WebP, with 1 MB at most";

/** What the card of a plugin with this `manifest` and these `files` lacks. */
export function cardFaults({ manifest, files }) {
    const faults = [];
    const text = lengthFault(manifest?.description);
    if (text) {
        const line = linesOf(textOf(files.get("plugin.json"))).get("description");
        faults.push({ text, file: "plugin.json", line });
    }
    if (picturesOf(files).length === 0) faults.push({ text: NO_PICTURE });
    return faults;
}

/** What is wrong with how long `description` is. The check of plugin.json says that there is none. */
function lengthFault(description) {
    if (typeof description !== "string" || description.trim() === "") return undefined;
    const length = [...inOneLine(description)].length;
    const has = `\`description\` has ${length} characters, and`;
    if (length < SHORTEST) {
        return `${has} needs at least ${SHORTEST}. Say what the plugin does, and what it is good for`;
    }
    return length > LONGEST ? `${has} there is room for ${LONGEST} on its card` : undefined;
}
