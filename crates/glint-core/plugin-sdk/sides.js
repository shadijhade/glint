// Lines in a language that is read from the right, with names, numbers and units in them that are read from the left. How
// all that stands beside one another is up to marks that nobody sees. Unicode has newer ones than these, which set a part
// apart from what is around it. What draws a text in Windows leaves them out of account.

import { app } from "./now.js";

/** They begin a part that is read from the left or from the right, whatever is around it, and end it. */
const FROM_THE_LEFT = "\u202a";
const FROM_THE_RIGHT = "\u202b";
const PART_ENDS = "\u202c";

/** Letters without a shape: one of a language that is read from the left, and one from the right. */
const LEFT = "\u200e";
const RIGHT = "\u200f";

const MARK = /[\u200e\u200f\u202a-\u202e\u2066-\u2069]/;
const MARKS = new RegExp(MARK, "g");
const BEGINS = /[\u202a\u202b\u202d\u202e\u2066-\u2068]/;
const ENDS = /[\u202c\u2069]/;

/** A letter of Hebrew, Arabic or a script like them. */
const OF_THE_RIGHT = String.raw`(?:(?=\p{L})[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufeff\u{10800}-\u{10fff}\u{1e800}-\u{1efff}])`;
const RIGHT_LETTER = new RegExp(OF_THE_RIGHT, "u");

/** Whether `text` is one of a language that is read from the right: such a letter is in it, or such a comma. */
const isOfTheRight = (text) => RIGHT_LETTER.test(text) || /[،؛؟]/.test(text);

/** Whether `text` has marks that begin a part or end it, and not one for the other. */
function reachesBeyond(text) {
    let open = 0;
    for (const sign of text) {
        if (BEGINS.test(sign)) open += 1;
        else if (ENDS.test(sign)) open -= 1;
        if (open < 0) return true;
    }
    return open > 0;
}

/** What of `text` is in none of the parts in it. */
function ownOf(text) {
    if (!MARK.test(text)) return text;
    let open = 0;
    let own = "";
    for (const sign of text) {
        if (BEGINS.test(sign)) open += 1;
        else if (ENDS.test(sign)) open -= 1;
        else if (open === 0) own += sign;
    }
    return own;
}

/** Whether the first letter of `text` is one that is read from the right. A part in it says nothing about the rest. */
function isFromTheRight(text) {
    const [first] = /[\p{L}\u200f]/u.exec(ownOf(text)) ?? [];
    return first !== undefined && (first === RIGHT || RIGHT_LETTER.test(first));
}

/** `text` as a part of a sentence. In one that is read from the right it keeps its own direction. */
export function apart(text) {
    text = String(text);
    if (!app.isRightToLeft || text === "") return text;
    // Some names have such marks to deceive. In a sentence they would turn around what comes after them as well.
    if (MARK.test(text) && reachesBeyond(text)) text = text.replace(MARKS, "");
    return `${isFromTheRight(text) ? FROM_THE_RIGHT : FROM_THE_LEFT}${text}${PART_ENDS}`;
}

/** `name` without the marks that a sentence has. Nobody sees them, and a file with them is called something else. */
export function unmarked(name) {
    return app.isRightToLeft ? String(name).replace(MARKS, "") : String(name);
}

/** A number, or what stands for one in a sentence. */
const NUMBER = String.raw`(?:(?<![\p{L}\p{N}])[-+])?(?:\d(?:[\d.,]*\d)?|\{\w+\})`;
const UNIT = String.raw`(?: (?:[KMGT]?B|k?Hz|[kM]bps|LUFS|dpi|fps|px|[mc]?m|m?s)(?![\p{L}\p{N}])| ?%)`;

/** Numbers that are read from the left with what is behind them: "16 KB", "5-10 MB", "95 %", "{width} × {height}". */
const MEASURES = new RegExp(`${NUMBER}(?:[-–]${NUMBER})?(?: × ${NUMBER})*${UNIT}|${NUMBER}(?: × ${NUMBER})+`, "gu");

/**
 * The sign that a Latin word begins with: ".gitignore", "*.tmp". It would stand at the word's other side. Before it can be
 * a bracket, a quotation mark, an Arabic word of one letter, or a Hebrew one with the hyphen that joins it to the next.
 */
const SIGNS_BEFORE = new RegExp(
    String.raw`(^|[\s([«“"])(${OF_THE_RIGHT}+-|${OF_THE_RIGHT}(?!-))?([!#$&*+\-./:<=>@\\^|~]+)(?=[A-Za-z0-9{])`,
    "gu",
);

/** The sign that one ends with: "Ctrl+=", "C++". After it can be what closes a bracket or a sentence. */
const SIGNS_AFTER = /([A-Za-z])([+=\-/*\\#]+)(?=[)\]»”".,:;?!،؛؟…]*(?:\s|$))/g;

/**
 * Mere signs with a space among them, as ", " and " (", and then something else that is read from the left. An Arabic part
 * can begin with such a thing as well: "30 إطار/ث".
 */
const SIGN = String.raw`[^\s\p{L}\p{N}\p{M}\p{Cf}]`;
const OF_THE_LEFT = String.raw`(?:(?!${OF_THE_RIGHT})[\p{L}\p{N}]|${FROM_THE_RIGHT}*${FROM_THE_LEFT})`;
const THEN_ANOTHER = new RegExp(String.raw`^(?=\s+${SIGN}|${SIGN}+\s)(?:\s|${SIGN})+${OF_THE_LEFT}`, "u");

/** Code, as it stands in a sentence. */
const CODE = /(`[^`]+`)/;

/** A `sentence` as a language has it, with the Latin words and the numbers in it as they are read. */
export function inOrder(sentence) {
    if (!isOfTheRight(sentence)) return sentence;
    const parts = sentence.split(CODE).map((part, at) => {
        // Whoever copies the code would have the marks in it too, and it would do something else.
        if (at % 2 === 1) return `${FROM_THE_LEFT}${part}${PART_ENDS}`;
        return part
            .replace(MEASURES, `${FROM_THE_LEFT}$&${PART_ENDS}`)
            .replace(SIGNS_BEFORE, `$1$2${LEFT}$3`)
            .replace(SIGNS_AFTER, `$1$2${LEFT}`);
    });
    return parts.join("");
}

/** A `sentence` with what `put` gives for each name in it, "{n}". `isCode` says whether the name stands in code. */
export function filled(sentence, put) {
    const parts = sentence.split(CODE).map((part, at) => {
        return part.replace(/\{(\w+)\}/g, (whole, name) => put(name, at % 2 === 1) ?? whole);
    });
    return parts.join("");
}

/**
 * `line` with a mark behind each part that only signs set apart from the next. Without it what stands at both sides of
 * the signs is read from the left as if it were one, so "first, second" is shown the wrong way round.
 */
function inTurn(line) {
    const open = [];
    let last;
    return line.replace(MARKS, (mark, at) => {
        if (BEGINS.test(mark)) {
            open.push(mark);
        } else if (ENDS.test(mark)) {
            // The side of what stands right before the end. That can be a part of this part, which ends here too.
            if (!ENDS.test(line[at - 1])) last = open.at(-1);
            open.pop();
            const isApart = open.length === 0 && last === FROM_THE_LEFT && THEN_ANOTHER.test(line.slice(at + 1));
            if (isApart) return `${mark}${RIGHT}`;
        }
        return mark;
    });
}

/**
 * A whole `line`, read from the side that its language is written from. It is drawn from that of its first letter, so one
 * that begins with a Latin word needs a mark. What makes a heading or a list of it in Markdown stays in front.
 */
export function fromItsSide(line) {
    if (!app.isRightToLeft) return line;
    const own = ownOf(line);
    // One without a word of its own, as "{name}: {value}", has the side of its parts.
    if (!isOfTheRight(/\p{L}/u.test(own) ? own : line)) return line;
    const begins = isFromTheRight(line) ? "" : RIGHT;
    return inTurn(line).replace(/^(?:(?:#{1,6}|[-*+>]|\d+[.)]) )*/, `$&${begins}`);
}
