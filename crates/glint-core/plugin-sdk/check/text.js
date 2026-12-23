// What a text file of a plugin can have in it: UTF-8, and nothing that a reader wouldn't see.

/**
 * What draws as nothing or turns the text around it, as Glint has it for what it shows (`hidden_in` in glint-model):
 * controls, spaces but the common one, what only shapes the letters beside it, and the braille sign without a dot.
 */
const HIDDEN = /[\p{C}\p{Z}\p{Default_Ignorable_Code_Point}\u2800]/gu;

/**
 * What of it is no surprise in a text for people: the spaces of French, the joiners of Persian and Hindi, and of emoji.
 */
const IN_PROSE = /[\u00A0\u202F\u200C\u200D\uFE0F]/u;

/** The first character of `text` that isn't seen, with the line it is in. Lines and indents are no such character. */
export function hiddenIn(text, { isProse = false } = {}) {
    for (const { 0: found, index } of text.matchAll(HIDDEN)) {
        if (" \t\n".includes(found) || (isProse && IN_PROSE.test(found))) continue;
        return {
            character: `U+${found.codePointAt(0).toString(16).toUpperCase().padStart(4, "0")}`,
            line: lineAt(text, index),
        };
    }
    return undefined;
}

/** The number of the line that has the character at `index`. */
export const lineAt = (text, index) => text.slice(0, index).split("\n").length;

/** `bytes` as a text with `\n` at the end of its lines. `undefined` when it isn't UTF-8. */
export function textOf(bytes) {
    try {
        return new TextDecoder("utf-8", { fatal: true }).decode(bytes).replaceAll("\r\n", "\n");
    } catch {
        return undefined;
    }
}

/** `text` in one line, with a single space where there was a gap. */
export const inOneLine = (text) => text.trim().split(/\s+/u).join(" ");

/** `text` with no more than `most` characters. */
export function shortened(text, most) {
    const characters = [...text];
    return characters.length <= most
        ? text
        : `${characters
              .slice(0, most - 1)
              .join("")
              .trimEnd()}…`;
}

/** A fault as a line for people: where it is, and what it is. */
export function said({ text, file, line }) {
    if (!file) return text;
    return `${file}${line ? `, line ${line}` : ""}: ${text}`;
}

/** What the JSON in `text` says, or the `fault` in it. */
export function readJson(text) {
    try {
        return { value: JSON.parse(text.replace(/^\uFEFF/, "")) };
    } catch (error) {
        const [, what, , at] = /^(.*?)( in JSON)?(?: at position (\d+).*)?$/s.exec(error.message);
        return {
            fault: { text: `It isn't JSON: ${what}`, line: lineAt(text, at === undefined ? text.length : Number(at)) },
        };
    }
}

/** The number of the line in which each value of the JSON in `text` stands, by its path: "commands[0].types". */
export function linesOf(text) {
    const lines = new Map();
    const tokens = text.matchAll(/"(?:[^"\\]|\\.)*"|[[\]{}:,]|[^\s[\]{}:,"]+/g);
    const next = () => tokens.next().value;
    const read = (path, first, begins = first) => {
        lines.set(path, lineAt(text, begins.index));
        if (first[0] === "{") {
            for (let key = next(); key[0] !== "}"; key = next()) {
                if (key[0] === ",") continue;
                next();
                const name = JSON.parse(key[0]);
                read(path === "" ? name : `${path}.${name}`, next(), key);
            }
        } else if (first[0] === "[") {
            let at = 0;
            for (let value = next(); value[0] !== "]"; value = next())
                if (value[0] !== ",") read(`${path}[${at++}]`, value);
        }
    };
    read("", next());
    return lines;
}
