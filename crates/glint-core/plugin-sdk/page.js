// What a plugin shows. A page is a list of blocks, and a block a plain object, such as `{ note: "Nothing was changed"
// }`. It is what `glint_model::plugins::page` reads, but for functions, dates and pictures: they stand in it as they
// are here.

import { Buffer } from "node:buffer";
import { Item } from "./files.js";
import { Drawn } from "./looks.js";
import { pictureOf } from "./picture.js";
import { apart } from "./sides.js";

/** The most rows of a table and tiles that are shown, and the most of a text in `code`. */
const MOST_ROWS = 5_000;
const MOST_TILES = 2_000;
const MOST_CODE = 64 << 10;

/** The most that Glint takes of what else there is on a page: `glint_model::plugins::page` has the same. */
const MOST_BLOCKS = 200;
const MOST_TEXT = 256 << 10;
const MOST_COLUMNS = 100;
const MOST_BESIDE = 3;
const MOST_BARS = 1_000;
const MOST_FIELDS = 100;
const MOST_CHOICES = 1_000;
const MOST_TABS = 12;
const MOST_HANDLES = 50;
const MOST_ON_WHEEL = 8;
const MOST_ENTRIES = 20;

/** What a block can be, by the key that says so. */
const KINDS = [
    "text",
    "note",
    "facts",
    "table",
    "tiles",
    "bars",
    "form",
    "picture",
    "compare",
    "progress",
    "columns",
    "buttons",
    "tabs",
    "rows",
    "section",
    "surface",
    "changed",
    "dropped",
];

/** What a cell can have in it, by the key that says so. */
const VALUES = ["size", "date", "duration", "number", "code", "text", "chip", "file"];

const field = (kind, label, value, more) => ({ field: { kind, label, value, ...more } });

/** Makes the blocks of a page. */
export const ui = {
    page: (title, ...blocks) => ({ title, blocks }),
    text: (text, ...values) => ({ text: text?.raw ? woven(text, values) : String(text) }),
    plain: (text) => ({ text: String(text).split(/\r?\n/).map(asIs).join("  \n") }),
    code: (text, language = "") => ({ text: fenced(String(text), language) }),
    note: (note, tone) => ({ note, tone }),
    facts: (facts) => ({ facts: Array.isArray(facts) ? facts : Object.entries(facts) }),
    table: (columns, rows, { id, ...more } = {}) => ({ id, table: { columns, rows, ...more } }),
    tiles: (things, { id, ...more }) => ({ id, tiles: { things, ...more } }),
    bars: (bars, { most } = {}) => ({ bars, most }),
    picture: (picture, alt, more) => ({ ...more, picture, alt }),
    compare: (before, after, alt) => ({ compare: [before, after], alt }),
    progress: (...far) => ({ progress: howFar(...far) }),
    columns: (...columns) => ({ columns }),
    tabs: (open, each, change) => ({ tabs: { open, each, change } }),
    dropped: (label, press, { types } = {}) => ({ dropped: { label, press, types } }),
    button(label, press, { main, danger, ...more } = {}) {
        return { button: { label, press, kind: danger ? "danger" : main ? "main" : undefined, ...more } };
    },
    input: (label, value, more) => field("text", label, value, more),
    secret: (label, value, more) => field("secret", label, value, more),
    number: (label, value, more) => field("number", label, value, more),
    slider: (label, value, more) => field("slider", label, value, { min: 0, max: 100, ...more }),
    choice: (label, value, of, more) => field("choice", label, value, { of, ...more }),
    switch: (label, value, more) => field("switch", label, value, more),
    color: (label, value, more) => field("color", label, value, more),
};

/** What Glint presses when the person has filled in or ticked something: then all fields and lists are looked at. */
const CHANGE = "change";

/** How far something is, or only a text for what is under way. */
export function howFar(done, of = 1, text) {
    return typeof done === "string" ? { text: done } : { done, of, text };
}

/** The Markdown text of `parts` with `values` between them, each as it is, though there is a `*` or a `[` in it. */
function woven(parts, values) {
    const put = values.map((value, at) => {
        const text = String(value);
        const code = opens(parts.slice(0, at + 1).join(" "));
        // In code a backslash would be seen, and a ` ends it, so there is another sign for that.
        if (code) return (code.length < 3 ? oneLine(text) : text).replaceAll("`", "\u02cb");
        return apart(asIs(oneLine(text)));
    });
    return String.raw({ raw: parts }, ...put);
}

/** The Markdown text that shows this `text`, whatever signs are in it. */
const asIs = (text) => text.replace(/[!-/:-@[-`{-~]/g, "\\$&");

/** `text` as code in Markdown, whatever is in it: as many ` stand around it as none of its lines has. */
function fenced(text, language) {
    const cut = text.length > MOST_CODE ? `${text.slice(0, text.lastIndexOf("\n", MOST_CODE))}\n…` : text;
    const longest = [...cut.matchAll(/`+/g)].reduce((longest, [marks]) => Math.max(longest, marks.length), 2);
    const fence = "`".repeat(longest + 1);
    return `${fence}${language}\n${cut.replace(/\r?\n$/, "")}\n${fence}`;
}

/** What begins the code that the Markdown `text` ends in: ` or more of them. Nothing where it ends in none. */
function opens(text) {
    let open;
    for (const [marks] of text.matchAll(/`+/g)) open = open === undefined ? marks : open === marks ? undefined : open;
    return open;
}

const oneLine = (text) => text.replace(/\s*\n\s*/g, " ");

/** A page as it was shown once: what Glint draws of it, and what Glint can call there. */
export class Shown {
    /** What Glint reads. */
    json;
    /** The bytes of its pictures. In `json` each has its part of them. */
    pictures = [];
    /**
     * What its buttons, tables and pictures call, by the names that Glint has for that: `(filled, { row, order, by })
     * => …`.
     */
    functions = new Map();
    /**
     * Its fields, by their ids: what the plugin `says` is in it, the function for a `change`, and what `held` is there.
     */
    fields = new Map();
    /**
     * Its tables and its tiles, by their ids: the `rows` as the plugin has them, how they are `written` for Glint,
     * which of them the plugin `says` are ticked, whether only one can be, and the function for a `change` of that.
     */
    lists = new Map();
    /** Whether the person is moving what is in one of its pictures. */
    #isMoving;
    /** The ids of its blocks and the names of its functions. */
    #names = new Set();
    /** How many bytes the pictures have so far, how many the texts, and how many blocks there are. */
    #length = 0;
    #textLength = 0;
    #count = 0;
    /** Whether the blocks that are written now are in a column. */
    #isBeside = false;

    constructor(view, isMoving = false) {
        this.#isMoving = isMoving;
        const shown = typeof view === "function" ? view() : view;
        if (typeof shown?.then === "function") {
            throw new TypeError("What is shown can't wait: get it ready first, and then `show` it");
        }
        const page = Array.isArray(shown?.blocks) ? shown : { blocks: [shown] };
        this.json = JSON.stringify({ title: page.title, blocks: this.#blocks(page.blocks) });
    }

    /** Something newer is shown now. What the person did before they saw that is still to be told. */
    ages() {
        this.json = undefined;
        this.pictures = [];
    }

    /** Whether nobody can tell it from `other`. */
    isLike(other) {
        const { json, pictures } = this;
        const isSame = (picture, at) => Buffer.compare(picture, other.pictures[at]) === 0;
        return json === other?.json && pictures.length === other.pictures.length && pictures.every(isSame);
    }

    /** What the person filled in and ticked, as the plugin's functions get it. */
    filled({ fields, picked }, signal) {
        const known = Object.entries(fields).filter(([id]) => this.fields.has(id));
        return {
            fields: Object.fromEntries(known.map(([id, held]) => [id, this.fields.get(id).held(held)])),
            picked: Object.keys(picked).flatMap((id) => this.rowsAt(id, picked[id])),
            signal,
        };
    }

    /** The rows of the list `id` that have these `numbers`. */
    rowsAt(id, numbers = []) {
        const { rows = [] } = this.lists.get(id) ?? {};
        return numbers.filter((number) => number in rows).map((number) => rows[number]);
    }

    /**
     * The rows of the list `id` that have these `numbers`, as a text. It is the same for as long as they look the same.
     */
    looksOf(id, numbers) {
        if (!numbers?.length) return "";
        const isMeant = new Set(numbers);
        // Those that look the same are told apart by their order.
        const alike = new Map();
        const looks = this.lists.get(id).written.flatMap((row, number) => {
            const look = JSON.stringify(row);
            const before = alike.get(look) ?? 0;
            alike.set(look, before + 1);
            return isMeant.has(number) ? [`${look} ${before}`] : [];
        });
        return looks.sort().join("\n");
    }

    /** The blocks in `list`. There can be lists in it too, and `false` for what isn't there just now. */
    #blocks(list) {
        const blocks = [];
        // Fields one after another are one form, and buttons one line.
        let gathers;
        for (const block of list.flat(Infinity)) {
            if (!block || block === true) continue;
            const one = block.field ? "form" : block.button && "buttons";
            if (one && one !== gathers) blocks.push({ id: this.#name(one), [one]: [] });
            gathers = one;
            if (block.field) blocks.at(-1).form.push(this.#field(block.field));
            else if (block.button) blocks.at(-1).buttons.push(this.#button(block.button));
            else blocks.push(...this.#block(block));
            checkCount(blocks.at(-1)?.form?.length, MOST_FIELDS, "fields one after another");
        }
        this.#count += blocks.length;
        checkCount(this.#count, MOST_BLOCKS, "blocks on a page");
        return blocks;
    }

    /** The `block` as Glint reads it, unless there is nothing in it. */
    #block(block) {
        const written = this.#written(block);
        return (written.facts ?? written.columns)?.length === 0 ? [] : [written];
    }

    #written(block) {
        if (typeof block !== "object") block = { text: String(block) };
        const kind = KINDS.find((kind) => kind in block);
        if (!kind) throw new TypeError(`This is no block of a page: ${JSON.stringify(block)}`);
        const id = this.#name(kind, block.id);
        const what = block[kind];
        switch (kind) {
            case "text":
                this.#textLength += Buffer.byteLength(what);
                checkCount(this.#textLength, MOST_TEXT, "bytes of text on a page");
                return { id, text: what };
            case "facts": {
                // What isn't known isn't there.
                const facts = what.filter(([, value]) => value != null).map(([name, value]) => [name, cell(value)]);
                checkCount(facts.length, MOST_ROWS, "facts");
                return { id, facts };
            }
            case "table":
                return { id, table: this.#table(what, id) };
            case "tiles":
                return { id, tiles: this.#tiles(what, id) };
            case "bars":
                checkCount(what.length, MOST_BARS, "bars");
                return { id, bars: barsOf(what, block.most) };
            case "picture": {
                const picture = typeof what === "function" ? what({ isMoving: this.#isMoving }) : what;
                return { id, picture: { ...this.#picture(picture), alt: block.alt, ...this.#moves(block, id) } };
            }
            case "compare":
                return { id, compare: what.map((picture) => this.#picture(picture)), alt: block.alt };
            case "form":
                return { id, form: what.map((field) => this.#field(field)) };
            case "columns": {
                checkCount(what.length, MOST_BESIDE, "columns side by side");
                if (this.#isBeside) throw new RangeError("Columns can't be in others");
                this.#isBeside = true;
                const columns = what.map((blocks) => this.#blocks([blocks]));
                this.#isBeside = false;
                return { id, columns: columns.filter(({ length }) => length > 0) };
            }
            case "buttons":
                return { id, buttons: what.map((button) => this.#button(button)) };
            case "tabs":
                return { id, tabs: this.#tabs(what, id) };
            case "rows":
                checkCount(what.length, MOST_FIELDS, "options one after another");
                return { id, rows: what };
            case "surface":
                return { id, surface: this.#surface(what, id) };
            case "changed":
                return { id, changed: this.#function(id, what, what) };
            case "dropped":
                return { id, dropped: this.#dropped(what, id) };
            default:
                return { ...block, id };
        }
    }

    #tabs({ open, each, change }, id) {
        checkCount(each.length, MOST_TABS, "tabs");
        const at = each.findIndex(({ value }) => value === open);
        if (at < 0) throw new RangeError(`No tab has the value ${JSON.stringify(open)}, which is to be open`);
        const chosen = (filled, { row }) => change(each[row].value, filled);
        const written = each.map(({ label, icon }) => ({ label, icon }));
        return { open: at, each: written, change: this.#function(`tab ${id}`, change, chosen) };
    }

    /** What is called with the files that are dropped on the page. */
    #dropped({ label, types, press }, id) {
        const dropped = (filled, { items }) =>
            press(
                items.map((item) => new Item(item)),
                filled,
            );
        return { label, types, press: this.#function(id, press, dropped) };
    }

    #table({ columns, rows, total, group, item = ifItem, ...more }, id) {
        checkCount(columns.length, MOST_COLUMNS, "columns of a table");
        rows = Array.from(rows);
        const shown = rows.slice(0, MOST_ROWS);
        const heads = columns.map((column) => (typeof column === "string" ? { title: column } : column));
        const written = shown.map((row) => heads.map((head, at) => cell(valueOf(row, head, at))));
        const places = shown.map((row, number) => {
            const place = placeOf(item(row));
            // The first item in a row is what it stands for: that needn't be said twice.
            const first = written[number].find((value) => value?.path);
            return place?.path === first?.path ? undefined : place;
        });
        return {
            ...this.#list(shown, written, places, more, id),
            columns: heads.map(({ title, kind }) => ({ title, kind })),
            rows: written,
            groups: group && groupsOf(shown, group),
            total: total ?? (rows.length > MOST_ROWS ? rows.length : undefined),
        };
    }

    #tiles({ things, picture, title, detail, order, item, ...more }, id) {
        things = Array.from(things);
        const shown = things.slice(0, MOST_TILES);
        const places = [];
        const tile = (thing) => {
            const drawn = picture?.(thing);
            places.push(placeOf(item ? item(thing) : (ifItem(thing) ?? ifItem(drawn))));
            return { picture: drawn && this.#picture(drawn), title: title?.(thing), detail: detail?.(thing) };
        };
        const rest = things.slice(MOST_TILES);
        const moved = (filled, { order: places }) => order(places.map((place) => shown[place]).concat(rest), filled);
        const written = shown.map(tile);
        return {
            ...this.#list(shown, written, places, more, id),
            each: written,
            order: order && this.#function(`order ${id}`, order, moved),
            total: rest.length ? things.length : undefined,
        };
    }

    /**
     * What a table and tiles have in common: which of their `rows` can be ticked, and are, the `places` of the items
     * that they stand for, and what is called for them.
     */
    #list(rows, written, places, { pick, picked, change, open, menu, ...more }, id) {
        if (change && typeof change !== "function") throw notAFunction(change);
        const isPicked = picked && new Set(picked);
        const says = isPicked && [...rows.keys()].filter((number) => isPicked.has(rows[number]));
        this.lists.set(id, { rows, written, says, isOne: pick === "one", change });
        return {
            ...more,
            pick: pick === true ? "many" : pick || undefined,
            picked: says,
            change: change && CHANGE,
            open: open && this.#function(`open ${id}`, open, (filled, { row }) => open(rows[row], filled)),
            items: places.some(Boolean) ? places : undefined,
            menu: menu && this.#menu(rows, menu.filter(Boolean), id),
        };
    }

    /** The `entries` that the plugin has in the menu of each of the `rows`, or of some. */
    #menu(rows, entries, id) {
        checkCount(entries.length, MOST_ENTRIES, "entries of a menu");
        return entries.map(({ label, icon, danger, press, when }, number) => {
            const chosen = (filled, { row }) => press(rows[row], filled);
            return {
                label,
                icon,
                danger,
                press: this.#function(`menu ${number} ${id}`, press, chosen),
                without: when && [...rows.keys()].filter((row) => !when(rows[row])),
            };
        });
    }

    #field({ id, label = "", value, of, change, wrong, ...more }) {
        id = freeName(label, id, this.fields);
        if (change && typeof change !== "function") throw notAFunction(change);
        // The choices can be numbers, and then what is chosen is one too.
        const choices = of?.map((choice) => (Object(choice) === choice ? choice : { value: choice, label: choice }));
        if (choices?.length === 0) throw new RangeError(`There is nothing to choose from in "${label}"`);
        checkCount(choices?.length, MOST_CHOICES, "choices");
        const held = (held) => (choices ? choices.find((choice) => String(choice.value) === held)?.value : held);
        const says = saysOf(more.kind, value, more, choices);
        this.fields.set(id, { says, change, held });
        return {
            ...more,
            id,
            label,
            value: says,
            of: choices?.map(({ value, label }) => ({ value: String(value), label: String(label ?? value) })),
            wrong: wrong || undefined,
            change: change && CHANGE,
        };
    }

    /** What a look is made with by hand. Its functions get what the person did with it, as those of a picture do. */
    #surface({ move, relight, handles, ...more }, id) {
        checkCount(handles?.length, MOST_ON_WHEEL, "handles on a wheel");
        const moved = (filled, { by: { handle, across, down } }) => move(handle, across, down, filled);
        const relit = (filled, { by }) => relight(by, filled);
        return {
            ...more,
            handles: handles?.map(({ across, down, light, label, sets }) => ({ across, down, light, label, sets })),
            move: move && this.#function(`move ${id}`, move, moved),
            relight: relight && this.#function(`relight ${id}`, relight, relit),
        };
    }

    #button({ press, ...more }) {
        return { ...more, press: press ? this.#function(this.#name("press"), press, press) : undefined };
    }

    /** What is called when the person moves what is in a picture. */
    #moves({ drag, pan, zoom, handles, move, draw }, id) {
        checkCount(handles?.length, MOST_HANDLES, "handles on a picture");
        const dragged = (filled, { by: [across, down] }) => drag(across, down, filled);
        const panned = (filled, { by: [across, down] }) => pan(across, down, filled);
        const zoomed = (filled, { by: { times, across, down } }) => zoom(times, { ...filled, across, down });
        const moved = (filled, { by: { handle, across, down } }) => move(handle, across, down, filled);
        const drawn = (filled, { by: { line, begins, ends } }) => draw(line, { ...filled, begins, ends });
        return {
            drag: drag && this.#function(`drag ${id}`, drag, dragged),
            pan: pan && this.#function(`pan ${id}`, pan, panned),
            zoom: zoom && this.#function(`zoom ${id}`, zoom, zoomed),
            handles: handles?.map(({ across, down, label, color, step }) => ({ across, down, label, color, step })),
            move: move && this.#function(`move ${id}`, move, moved),
            draw: draw && this.#function(`draw ${id}`, draw, drawn),
        };
    }

    #picture(picture) {
        if (picture instanceof Drawn) return picture.written();
        return pictureOf(picture).written((data) => {
            // Copied, as the plugin can go on to draw in the same memory while this is on its way.
            const bytes = new Uint8Array(data);
            const at = this.#length;
            this.#length += bytes.length;
            this.pictures.push(bytes);
            return [at, bytes.length];
        });
    }

    /** Has Glint `call` the function that is `written` in the plugin by this `name`. */
    #function(name, written, call) {
        if (typeof written !== "function") throw notAFunction(written);
        this.functions.set(name, call);
        return name;
    }

    /** A name that nothing else on the page has: the `own` one that the plugin gave it, or else this `name`. */
    #name(name, own) {
        const free = freeName(name, own, this.#names);
        this.#names.add(free);
        return free;
    }
}

/** The `own` name that a plugin gave something, or `name`, with a number when it is among those that are `taken`. */
function freeName(name, own, taken) {
    if (own !== undefined) {
        if (taken.has(own)) throw new TypeError(`Two things on one page have the id "${own}"`);
        return own;
    }
    let free = name;
    for (let number = 2; taken.has(free); number += 1) free = `${name} ${number}`;
    return free;
}

/** Looks whether there are more of `what` than there can be. */
function checkCount(count, most, what) {
    if (count > most) throw new RangeError(`${count} ${what}: there can be ${most}`);
}

function notAFunction(written) {
    return new TypeError(`A function was expected, and not ${written}`);
}

/** What the `row` of a table has in the column that is number `at`. */
function valueOf(row, { title, value }, at) {
    if (typeof value === "function") return value(row);
    if (value !== undefined) return row[value];
    if (Array.isArray(row)) return row[at];
    throw new TypeError(`The column "${title}" needs a \`value\`, as the rows are no lists`);
}

/** `one`, if it is a file or a folder. */
const ifItem = (one) => (one instanceof Item ? one : undefined);

/** Where an item is, as Glint reads it. It `is` one, or the path of one. */
function placeOf(is) {
    if (!is) return undefined;
    const { path, isFolder } = typeof is === "string" ? { path: is } : is;
    if (!/^([a-z]:|\\)[\\/]/i.test(path)) {
        throw new TypeError(`An item or its whole path was expected, and not ${JSON.stringify(path ?? is)}`);
    }
    return { path, isFolder: isFolder || undefined };
}

/**
 * What is in a field of this `kind` when the plugin says `value`, in the way that Glint tells it. Where that can't be,
 * it is what Glint has in its place. Otherwise it would come back from there as something that the person changed.
 */
function saysOf(kind, value, { min = -Infinity, max = Infinity }, choices) {
    const within = (number) => Math.min(Math.max(number, min), max);
    switch (kind) {
        case "number":
            return Number.isFinite(value) ? within(value) : null;
        case "slider":
            return within(value);
        case "choice":
            return String((choices.find((choice) => String(choice.value) === String(value)) ?? choices[0]).value);
        case "switch":
            return Boolean(value);
        case "color":
            return colorOf(value);
        default:
            return String(value ?? "");
    }
}

/** The color that is `written` as Glint tells it: "#1d4ed8". */
function colorOf(written) {
    const [, digits] = /^#?([\da-f]{3}|[\da-f]{6})$/i.exec(written) ?? [];
    if (!digits) throw new TypeError(`A color is written like "#1d4ed8", and not ${JSON.stringify(written)}`);
    return `#${digits.length === 3 ? digits.replace(/./g, "$&$&") : digits}`.toLowerCase();
}

/** What the `rows` of a table are under, by the numbers of the first ones: a head for each `group` that begins. */
function groupsOf(rows, group) {
    const heads = [];
    let last;
    for (const [number, row] of rows.entries()) {
        const given = group(row);
        const { id, title } = Object(given) === given ? given : { id: given, title: given };
        if (!number || id !== last) heads.push([number, String(title)]);
        last = id;
    }
    return heads;
}

/** The `bars` with how long each of them is: a part of the longest, or of what is the `most` there can be. */
function barsOf(bars, most) {
    const lengths = bars.map(([, value]) => Number(value?.size ?? value?.duration ?? value?.number ?? value) || 0);
    const longest = most ?? lengths.reduce((longest, length) => Math.max(longest, length), 0);
    return bars.map(([name, value], number) => [name, cell(value), longest ? lengths[number] / longest : 0]);
}

/** What a cell has in it, as Glint reads it. */
export function cell(value) {
    if (value instanceof Date) return { date: value.getTime() };
    if (value instanceof Item) return { file: value.name, isFolder: value.isFolder, path: value.path };
    // One that no number is exact enough for is a text.
    if (typeof value === "bigint") return Number.isSafeInteger(Number(value)) ? Number(value) : String(value);
    if (!value || typeof value !== "object") return value;
    if ("folder" in value) return { file: String(value.folder), isFolder: true, path: placeOf(value.path)?.path };
    const kind = VALUES.find((kind) => kind in value);
    if (!kind) throw new TypeError(`Neither a text nor a number: ${JSON.stringify(value)}`);
    const what = value[kind];
    const path = kind === "file" ? placeOf(value.path)?.path : undefined;
    return { [kind]: what instanceof Date ? what.getTime() : what, tone: value.tone, path };
}
