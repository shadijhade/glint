// Reads a plugin.json. Glint reads it too, and passes over what it doesn't know, so that a plugin can be for a later
// version. Here it is all looked at: a slip of the pen would be noticed by nobody.
//
// `test/manifests.json` has what both have to agree on.

import { isSign, perhaps } from "./signs.js";
import { hiddenIn, inOneLine, linesOf, readJson } from "./text.js";

export const CATEGORIES = ["pictures", "documents", "media", "developer", "places", "order", "looks"];

/** The languages of Glint. */
export const LANGUAGES = ["ar", "de", "en", "es", "he", "pl", "pt", "pt-BR", "ru", "tr", "uk", "vi", "zh-CN"];

/** Licenses that let anybody read, change and pass on the code. */
export const LICENSES = [
    "0BSD",
    "AGPL-3.0-only",
    "AGPL-3.0-or-later",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "GPL-2.0-only",
    "GPL-2.0-or-later",
    "GPL-3.0-only",
    "GPL-3.0-or-later",
    "ISC",
    "LGPL-2.1-only",
    "LGPL-2.1-or-later",
    "LGPL-3.0-only",
    "LGPL-3.0-or-later",
    "MIT",
    "MIT-0",
    "MPL-2.0",
    "Unlicense",
    "Zlib",
];

const LONGEST_NAME = 80;
const LONGEST_DESCRIPTION = 200;
const LONGEST_SIGNATURE = 1024;
const LONGEST_REASON = 100;
const LONGEST_KEYWORD = 20;
const MOST_ENTRIES = 20;
/** The most names in the `within` of a command, and the most items it can ask for. */
const MOST_NAMES = 10;
const MOST_ITEMS = 1000;

/** The most of each that a plugin adds to Glint. */
const MOST = { commands: 50, previews: 20, thumbnails: 5, columns: 20, marks: 5, search: 5, places: 10 };

/** What the values of a column can be. */
export const COLUMN_KINDS = ["text", "number", "size", "date", "duration", "yesno", "code"];

/** The rights that an entry of `may` can have, each with its words. A list is for names of its kind. */
export const RIGHTS = {
    read: {
        words: ["chosen", "beside", "shown", "picked"],
        isName: isPlace,
        names: "places, such as %APPDATA%/Code/storage.json",
    },
    write: { words: ["beside", "chosen", "picked"] },
    plan: { words: [true] },
    reach: { words: ["added", "nearby"], isName: isHost, names: "hosts, such as api.github.com" },
    run: { words: [], isName: isProgram, names: "names of programs, such as git" },
    looks: { words: [true] },
    agents: { words: [true] },
};

const KEYS = new Set([
    "$schema",
    "glint",
    "name",
    "version",
    "description",
    "author",
    "license",
    "categories",
    "main",
    "native",
    "may",
    ...Object.keys(MOST),
    "words",
]);

/** What there can be in each of those that a plugin adds. */
export const PART_KEYS = {
    commands: ["label", "call", "types", "scope", "kinds", "within", "atLeast", "atMost", "icon", "beside", "run"],
    previews: ["label", "call", "types"],
    thumbnails: ["call", "types"],
    columns: ["label", "call", "types", "kind"],
    marks: ["call"],
    search: ["label", "call", "keyword"],
    places: ["label", "call", "icon", "beside"],
};

/** What each of them has to say with its label. */
const LABELS = {
    commands: "Say what the command is called in the menu",
    previews: "Say what the view is called, beside Glint's own",
    columns: "Say what stands above the column",
    search: "Say what it is that you find, as a heading for it",
    places: "Say what the place is called in the sidebar",
};

const isText = (value) => typeof value === "string";
const isObject = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
const quoted = (value) => JSON.stringify(value) ?? "nothing";
const lengthOf = (text) => [...text].length;

/** The three numbers of a version, or `undefined` when `text` is none. */
export function versionOf(text) {
    const parts = isText(text) ? text.split(".") : [];
    const isNumber = (part) => /^(0|[1-9][0-9]*)$/.test(part) && Number(part) < 2 ** 32;
    return parts.length === 3 && parts.every(isNumber) ? parts.map(Number) : undefined;
}

/** How the versions `a` and `b` stand to each other: below 0 when `a` comes before `b`. */
export function compareVersions(a, b) {
    const [first, second] = [versionOf(a), versionOf(b)];
    const at = first.findIndex((number, place) => number !== second[place]);
    return at === -1 ? 0 : first[at] - second[at];
}

/** Whether a folder can be called `id`: small letters, digits and single dashes. */
export function isId(id) {
    return /^[a-z0-9]+(-[a-z0-9]+)*$/.test(id) && id.length >= 2 && id.length <= 40;
}

function isPlace(place) {
    const [, root, inside] = /^%([^%]*)%[/\\](.*)$/s.exec(place) ?? [];
    const roots = ["APPDATA", "LOCALAPPDATA", "USERPROFILE", "PROGRAMDATA", "PROGRAMFILES"];
    const isName = (name) => name !== "" && !/[. ]$/.test(name) && !/[%:"<>|?]/.test(name) && !hiddenIn(name);
    return roots.includes(root) && lengthOf(place) <= 200 && inside.split(/[/\\]/).every(isName);
}

function isHost(host) {
    const labels = host.split(".");
    const isLabel = (label) => /^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$/.test(label);
    return host.length <= 200 && labels.length > 1 && labels.every(isLabel) && !/^[0-9]+$/.test(labels.at(-1));
}

/** Whether a file or a folder can be called `name`, and whoever reads it sees what it is. */
function isFileName(name) {
    const [stem] = name.split(".");
    const isDevice = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/i.test(stem.trimEnd());
    return name !== "" && !/[. ]$/.test(name) && !/[:*?"<>|\\/\p{Cc}]/u.test(name) && !isDevice && !hiddenIn(name);
}

function isProgram(program) {
    return /^[A-Za-z0-9_+][A-Za-z0-9._+-]{0,63}$/.test(program) && !program.endsWith(".");
}

/**
 * Reads the text of a plugin.json. `faults` are all that is wrong in it, and `manifest` is what it says, if it is JSON.
 */
export function readManifest(text) {
    const file = "plugin.json";
    const { value: manifest, fault } = readJson(text);
    if (fault) return { faults: [{ ...fault, file }] };
    if (!isObject(manifest)) return { faults: [{ text: "It has to be an object: { … }", file, line: 1 }] };
    const reader = new Reader(manifest);
    reader.readAll();
    const lines = reader.faults.length > 0 ? linesOf(text) : undefined;
    return { manifest, faults: reader.faults.map((text) => ({ text, file, line: lineFor(text, lines) })) };
}

/**
 * The line of what a fault is about. It names that first, by its path, and what is missing stands for what it is
 * missing in.
 */
function lineFor(fault, lines) {
    let [, path] = /[`"]([^`]+?)[`"]/.exec(fault) ?? [];
    while (path && !lines.has(path)) path = path.replace(/(^|\.|\[)[^.[]*$/, "");
    return lines.get(path || "");
}

class Reader {
    /** Sentences. */
    faults = [];

    constructor(manifest) {
        this.manifest = manifest;
    }

    fault(text) {
        this.faults.push(text);
    }

    readAll() {
        const { manifest } = this;
        for (const key of Object.keys(manifest)) {
            if (!KEYS.has(key)) this.fault(`${quoted(key)} is no key that Glint knows`);
        }
        this.line(manifest.name, "name", LONGEST_NAME, "Say what the plugin is called");
        this.line(manifest.description, "description", LONGEST_DESCRIPTION, "Say in a line what the plugin is for");
        this.line(
            manifest.author,
            "author",
            LONGEST_NAME,
            "Say who made it: your name, or the one you go by on GitHub",
        );
        this.version();
        this.license();
        this.categories();
        this.main();
        this.native();
        const may = this.list("may", MOST_ENTRIES, (entry, where) => this.entry(entry, where));
        this.repeated(may.flatMap(grantsOf), "right", "entries of `may`");
        let count = 0;
        for (const [key, most] of Object.entries(MOST)) {
            const parts = this.list(key, most, (part, where) => this.part(key, part, where));
            this.repeated(
                parts.map((part) => part?.label),
                "label",
                `of \`${key}\``,
            );
            count += parts.length;
        }
        if (count === 0) this.fault(`It adds nothing: give it at least one of ${Object.keys(MOST).join(", ")}`);
        this.words();
    }

    /** `text` is a line that people read, under `key`. */
    line(text, key, longest, wanted) {
        if (!isText(text) || text.trim() === "") {
            this.fault(`\`${key}\` is missing. ${wanted}`);
        } else {
            this.shown(text, key, longest);
        }
    }

    /** `text` is shown to people, whole. */
    shown(text, where, longest) {
        const hidden =
            hiddenIn(text) ??
            (text.includes("\n") || text.includes("\t") ? { character: "a line break or tab" } : undefined);
        if (hidden) {
            this.fault(`\`${where}\` has a character in it that nobody sees: ${hidden.character}`);
        } else if (inOneLine(text) !== text) {
            this.fault(`\`${where}\` has spaces at its ends, or several in a row`);
        } else if (lengthOf(text) > longest) {
            this.fault(`\`${where}\` has ${lengthOf(text)} characters, and there is room for ${longest}`);
        }
    }

    version() {
        const { version, glint } = this.manifest;
        if (version === undefined) {
            this.fault("`version` is missing. Begin with 1.0.0");
        } else if (!versionOf(version)) {
            this.fault(`\`version\` has three numbers, such as 1.0.0, and is not ${quoted(version)}`);
        }
        if (glint !== undefined && !versionOf(glint) && !versionOf(`${glint}.0`)) {
            this.fault(
                `\`glint\` is the least version of Glint that the plugin needs, such as 1.0, and not ${quoted(glint)}`,
            );
        }
    }

    license() {
        const { license } = this.manifest;
        if (license === undefined) {
            this.fault("`license` is missing. MIT lets anybody use the code who names you");
        } else if (!LICENSES.includes(license)) {
            this.fault(`\`license\` is one of ${LICENSES.join(", ")}, and not ${quoted(license)}`);
        }
    }

    categories() {
        const { categories } = this.manifest;
        const isFine = Array.isArray(categories) && categories.length >= 1 && categories.length <= 3;
        if (!isFine || !categories.every((category) => CATEGORIES.includes(category))) {
            this.fault(`\`categories\` says what the plugin is about, with one to three of ${CATEGORIES.join(", ")}`);
        } else if (new Set(categories).size < categories.length) {
            this.fault("`categories` has one of them twice");
        }
    }

    main() {
        const { main, native } = this.manifest;
        const isName = (name) => /^[^.\\/:*?"<>|\s][^\\/:*?"<>|]*$/.test(name) && !/[. ]$/.test(name);
        if (main === undefined) {
            // A program of its own is its code then.
            if (native !== undefined) return;
            this.fault("`main` is missing. It is the file that the plugin's code begins in, such as main.ts");
        } else if (
            !isText(main) ||
            !/\.(ts|js|mjs)$/.test(main) ||
            !main.split("/").every(isName) ||
            main.length > 200
        ) {
            this.fault(`\`main\` is a .ts, .js or .mjs file in the plugin's folder, and not ${quoted(main)}`);
        }
    }

    /**
     * A program in the plugin's folder that is its code. Glint runs one only while the signature of Glint's own
     * makers holds for it, so this is for their plugins alone: here it is looked at for its shape.
     */
    native() {
        const { native } = this.manifest;
        if (native === undefined) return;
        if (!isObject(native) || Object.keys(native).some((key) => key !== "exe" && key !== "sig")) {
            this.fault("`native` has `exe`, a program in the plugin's folder, and `sig`, its signature");
            return;
        }
        const { exe, sig } = native;
        const isProgram =
            isText(exe) &&
            /^[^.\\/:*?"<>|\s][^\\/:*?"<>|]*\.exe$/i.test(exe) &&
            !/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\.|$)/i.test(exe) &&
            !hiddenIn(exe) &&
            lengthOf(exe) <= LONGEST_NAME;
        if (!isProgram) this.fault(`\`native.exe\` is an .exe file in the plugin's folder, and not ${quoted(exe)}`);
        if (!isText(sig) || sig.trim() === "" || sig.trim().length > LONGEST_SIGNATURE) {
            this.fault("`native.sig` is the signature of that program, as minisign writes it");
        }
    }

    /** Reads each entry of the list under `key` with `read`, which gets where it stands. Gives the entries. */
    list(key, most, read) {
        const list = this.manifest[key];
        if (list === undefined) return [];
        if (!Array.isArray(list) || list.length > most) {
            this.fault(`\`${key}\` is a list of up to ${most}`);
            return [];
        }
        list.forEach((entry, at) => {
            const where = `${key}[${at}]`;
            if (isObject(entry)) read(entry, where);
            else this.fault(`\`${where}\` has to be an object: { … }`);
        });
        return list;
    }

    repeated(texts, what, among) {
        const seen = new Set();
        for (const text of texts.filter(isText)) {
            const key = text.toLowerCase();
            if (seen.has(key)) this.fault(`Two ${among} have the same ${what}: ${quoted(text)}`);
            seen.add(key);
        }
    }

    /** An entry of `may`: one right, and why the plugin needs it. */
    entry(entry, where) {
        const { why, ...asked } = entry;
        const rights = Object.keys(asked);
        for (const key of rights.filter((key) => !Object.hasOwn(RIGHTS, key))) {
            this.fault(`\`${where}\` asks for ${quoted(key)}, which no plugin can be given`);
        }
        const known = rights.filter((key) => Object.hasOwn(RIGHTS, key));
        if (known.length !== 1) {
            this.fault(`\`${where}\` has to have one of ${Object.keys(RIGHTS).join(", ")}, and \`why\``);
        } else {
            this.right(known[0], asked[known[0]], where);
        }
        this.line(why, `${where}.why`, LONGEST_REASON, "Say what the plugin needs that for");
    }

    right(key, value, where) {
        const { words, isName, names } = RIGHTS[key];
        if (words.includes(value)) return;
        const isList = isName && Array.isArray(value) && value.length >= 1 && value.length <= MOST_ENTRIES;
        if (!isList || !value.every(isText)) {
            const ways = [...words.map(quoted), ...(names ? [`a list of ${names}`] : [])];
            this.fault(`\`${where}.${key}\` is ${ways.join(", or ")}, and not ${quoted(value)}`);
            return;
        }
        for (const name of value.filter((name) => !isName(name))) {
            this.fault(`\`${where}.${key}\` is a list of ${names}. ${quoted(name)} is no such thing`);
        }
    }

    /** Whether the plugin may reach other computers. */
    reaches() {
        const { may } = this.manifest;
        return Array.isArray(may) && may.some((entry) => isObject(entry) && "reach" in entry);
    }

    /** Something that the plugin adds to Glint: one of those under `key`. */
    part(key, part, where) {
        const { label, call, types, scope, kinds, icon, kind, keyword, beside } = part;
        if (key === "commands" && "run" in part) {
            this.fault(
                `\`${where}\` starts a program with \`run\`. A plugin of the marketplace does its work in its code, and ` +
                    'names the programs that needs: "may": [{ "run": ["git"], "why": "…" }]',
            );
        }
        const known = PART_KEYS[key];
        const strange = Object.keys(part).filter((name) => !known.includes(name));
        for (const name of strange) this.fault(`\`${where}\` has ${quoted(name)}, which Glint doesn't know there`);
        if (known.includes("label")) this.line(label, `${where}.label`, LONGEST_NAME, LABELS[key]);
        const isFunction = isText(call) && /^[A-Za-z_][A-Za-z0-9_]*$/.test(call) && call.length <= LONGEST_NAME;
        if (!isFunction && !("run" in part)) {
            this.fault(`\`${where}.call\` is the name of a function in the code, and not ${quoted(call)}`);
        }
        if (["previews", "thumbnails"].includes(key) && types === undefined) {
            this.fault(`\`${where}.types\` is missing. Say what the names of the files end in that it is for`);
        }
        if (kind !== undefined && !COLUMN_KINDS.includes(kind)) {
            this.fault(`\`${where}.kind\` is one of ${COLUMN_KINDS.join(", ")}, and not ${quoted(kind)}`);
        }
        if (
            keyword !== undefined &&
            !(isText(keyword) && /^[a-z0-9]+$/.test(keyword) && keyword.length <= LONGEST_KEYWORD)
        ) {
            this.fault(`\`${where}.keyword\` is a short word in small letters, and not ${quoted(keyword)}`);
        }
        if (key === "search" && keyword === undefined && this.reaches()) {
            this.fault(
                `\`${where}.keyword\` is missing. A plugin that reaches servers gets only the texts that begin with its ` +
                    "keyword, as people type the names of their folders there too",
            );
        }
        const isType = (type) => isText(type) && /^[^\s.*?/\\:|<>",;]+$/.test(type) && type === type.toLowerCase();
        if (types !== undefined && !(Array.isArray(types) && types.length > 0 && types.every(isType))) {
            this.fault(
                `\`${where}.types\` is a list of what the names of files end in, in small letters: ["png", "jpg"]`,
            );
        }
        if (scope !== undefined && !["items", "folders", "both"].includes(scope)) {
            this.fault(`\`${where}.scope\` is "items", "folders" or "both", and not ${quoted(scope)}`);
        }
        if (kinds !== undefined && !["any", "files", "folders"].includes(kinds)) {
            this.fault(`\`${where}.kinds\` is "any", "files" or "folders", and not ${quoted(kinds)}`);
        } else if (kinds === "folders" && types !== undefined) {
            this.fault(`\`${where}\` is for folders, and only files have \`types\``);
        }
        this.place(part, where);
        if (icon !== undefined && !isSign(icon)) {
            const what = `the name of a sign at https://lucide.dev/icons, and not ${quoted(icon)}`;
            this.fault(`\`${where}.icon\` is ${what}${perhaps(icon)}`);
        }
        if (beside !== undefined && typeof beside !== "boolean") {
            this.fault(`\`${where}.beside\` is true for a page beside the files, and not ${quoted(beside)}`);
        }
    }

    /** What a command says of where its items lie, and how many they are. */
    place({ within, atLeast, atMost }, where) {
        const isList = Array.isArray(within) && within.length > 0 && within.length <= MOST_NAMES;
        if (within !== undefined && !(isList && within.every((name) => isText(name) && isFileName(name)))) {
            this.fault(`\`${where}.within\` is a list of up to ${MOST_NAMES} names of files or folders: [".git"]`);
        }
        for (const [key, count] of Object.entries({ atLeast, atMost })) {
            if (count !== undefined && !(Number.isInteger(count) && count >= 1 && count <= MOST_ITEMS)) {
                this.fault(
                    `\`${where}.${key}\` is a number of items from 1 to ${MOST_ITEMS}, and not ${quoted(count)}`,
                );
            }
        }
        if (atLeast > atMost) this.fault(`\`${where}\` is for at least ${atLeast} items and for at most ${atMost}`);
    }

    /** The texts of the manifest in other languages. */
    words() {
        const { words } = this.manifest;
        if (words === undefined) return;
        if (!isObject(words)) {
            this.fault('`words` has the texts in other languages: { "de": { "Merge": "Zusammenfügen" } }');
            return;
        }
        const texts = this.texts();
        for (const [language, said] of Object.entries(words)) {
            if (!LANGUAGES.includes(language)) {
                this.fault(`\`words\` has ${quoted(language)}. Glint's languages are ${LANGUAGES.join(", ")}`);
            } else if (!isObject(said)) {
                this.fault(`\`words.${language}\` has to be an object: { "Merge": "Zusammenfügen" }`);
            } else {
                this.language(language, said, texts);
            }
        }
    }

    language(language, said, texts) {
        for (const [text, words] of Object.entries(said)) {
            if (!texts.has(text)) {
                this.fault(`\`words.${language}\` says ${quoted(text)}, which stands nowhere in this file`);
            } else if (!isText(words) || words.trim() === "") {
                this.fault(`\`words.${language}\` has nothing for ${quoted(text)}`);
            } else {
                this.shown(words, `words.${language}[${quoted(text)}]`, LONGEST_DESCRIPTION);
            }
        }
    }

    /** All that people read in it. */
    texts() {
        const { name, description, may } = this.manifest;
        const each = (list, key) => (Array.isArray(list) ? list.map((one) => one?.[key]) : []);
        const labels = Object.keys(MOST).flatMap((key) => each(this.manifest[key], "label"));
        return new Set([name, description, ...each(may, "why"), ...labels].filter(isText));
    }
}

/** The functions that `manifest` names, each with what is `by` that name for people. */
export function callsOf(manifest) {
    return Object.keys(MOST).flatMap((kind) =>
        (manifest[kind] ?? []).map(({ call, label }) => ({ kind, call, by: label ? quoted(label) : `\`${kind}\`` })),
    );
}

/** What an entry of `may` allows, each as Glint keeps it: "read:chosen", "reach:api.github.com". */
export function grantsOf(entry) {
    if (!isObject(entry)) return [];
    const key = Object.keys(RIGHTS).find((key) => key in entry);
    if (key === undefined) return [];
    const value = entry[key];
    if (RIGHTS[key].words.includes(true)) return value === true ? [key] : [];
    return [value].flat().map((name) => `${key}:${isText(name) ? name.replaceAll("\\", "/") : name}`);
}
