// The folder of a plugin: which files are in it, what goes into its package, and whether they are what they seem.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { LARGEST_PICTURE, iconFaults, kindOf } from "./icon.js";
import { hiddenIn, inOneLine, readJson, shortened, textOf } from "./text.js";

const MOST_FILES = 500;
const MOST_PICTURES = 6;
const LONGEST_LINE = 400;
const LARGEST_OWN = 4 * 1024 * 1024;
const LARGEST = 20 * 1024 * 1024;

const TEXTS = new Set(["ts", "js", "mjs", "json", "md", "txt", "svg", "csv", "tsv", "html", "css", "xml", "yml"]);
const PICTURES = { png: "png", jpg: "jpg", jpeg: "jpg", webp: "webp", gif: "gif" };
const CODE = new Set(["ts", "js", "mjs"]);
const NO_TYPE = new Set(["LICENSE", "NOTICE", "COPYING"]);
const DEVICES = /^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³])(\.|$)/i;

export const typeOf = (path) => /\.([^./]+)$/.exec(path)?.[1].toLowerCase() ?? "";
export const isCode = (path) => CODE.has(typeOf(path));

/** Whether `path` goes along with the plugin. The others are for who works on it and for the marketplace's page. */
export const isPacked = (path) => !/^(test|pictures)\//.test(path) && path !== "CHANGELOG.md";

/**
 * What is in the folder of who makes a plugin, and is no part of it: Glint puts most of it there (`plugins/make.rs`).
 */
export const isForMaker = (path) => /^(\.|(node_modules|tsconfig\.json|AGENTS\.md)(\/|$))/.test(path);

/**
 * All files below the folder at `root`, by their paths with `/`, and what lies there that is no file. When it `isHome`,
 * what is only there for the plugin's maker is passed over.
 */
export function filesIn(root, { isHome = false } = {}) {
    const files = new Map();
    const others = [];
    const read = (inside) => {
        const entries = readdirSync(join(root, inside), { withFileTypes: true });
        for (const entry of entries.sort((a, b) => (a.name < b.name ? -1 : 1))) {
            const path = inside === "" ? entry.name : `${inside}/${entry.name}`;
            if (isHome && isForMaker(path)) continue;
            if (entry.isDirectory()) read(path);
            else if (entry.isFile()) files.set(path, readFileSync(join(root, path)));
            else others.push(path);
        }
    };
    read("");
    return { files, others };
}

/**
 * What is wrong with the files of a plugin. `program` is the one that its plugin.json names as its code, where it
 * names one (`native.exe`): it is no text, and Glint looks at its signature itself.
 */
export function folderFaults({ files, others }, program) {
    const faults = others.map((file) => ({ text: "It leads elsewhere. Put the file itself there", file }));
    const paths = [...files.keys()];
    if (paths.length > MOST_FILES) {
        faults.push({ text: `It has ${paths.length} files, and there is room for ${MOST_FILES}` });
    }
    for (const [file, bytes] of files) {
        const fault = nameFault(file) ?? (file === program ? undefined : contentFault(file, bytes));
        if (fault) faults.push({ file, ...fault });
    }
    faults.push(...taken(paths), ...sizeFaults(files, program), ...pageFaults(files), ...pictureFaults(files));
    return faults;
}

function nameFault(path) {
    const isName = (name) =>
        /^[A-Za-z0-9_][A-Za-z0-9._ @+-]*$/.test(name) && !/[. ]$/.test(name) && !DEVICES.test(name);
    if (isForMaker(path)) return { text: "It is no part of the plugin, and stays with whoever makes it" };
    if (!path.split("/").every(isName)) {
        return { text: "Not every PC can have a file called so. Use A to Z, digits, - and _" };
    }
    return path.length > 160 ? { text: "Its name is too long" } : undefined;
}

/** Which of `paths` are one to Windows. */
function taken(paths) {
    const seen = new Map();
    return paths.flatMap((file) => {
        const other = seen.get(file.toLowerCase());
        seen.set(file.toLowerCase(), file);
        return other === undefined ? [] : [{ text: `This and ${other} are one file to Windows`, file }];
    });
}

function contentFault(path, bytes) {
    const type = typeOf(path);
    const picture = PICTURES[type];
    if (picture) return kindOf(bytes) === picture ? undefined : { text: `It is no ${picture.toUpperCase()}` };
    // What is in `lib` is as npm has it, which is looked at elsewhere.
    if (path.startsWith("lib/")) return undefined;
    if (!TEXTS.has(type) && !NO_TYPE.has(path)) {
        return { text: "This kind of file isn't known here. A plugin has code, texts and pictures, and no programs" };
    }
    const text = textOf(bytes);
    if (text === undefined) return { text: "It isn't UTF-8" };
    const hidden = hiddenIn(text, { isProse: type === "md" });
    if (hidden) {
        const { character, line } = hidden;
        return { text: `There is a character that nobody sees: ${character}. In code, write it as an escape`, line };
    }
    const long = isCode(path) ? text.split("\n").findIndex((line) => line.length > LONGEST_LINE) : -1;
    if (long >= 0) {
        return {
            text: "This is too long to be read. Code that a tool has made goes into `lib`, as npm has it",
            line: long + 1,
        };
    }
    // Of plugin.json there is more to say, elsewhere.
    return type === "json" && path !== "plugin.json" ? readJson(text).fault : undefined;
}

function sizeFaults(files, program) {
    const sum = (isCounted) => [...files].reduce((sum, [path, bytes]) => sum + (isCounted(path) ? bytes.length : 0), 0);
    // A program is larger than what somebody writes, and counts only for the whole.
    const isOwn = (path) => isPacked(path) && !path.startsWith("lib/") && path !== program;
    const [own, all] = [sum(isOwn), sum(isPacked)];
    const megabytes = (bytes) => `${(bytes / 1024 / 1024).toFixed(1)} MB`;
    if (own > LARGEST_OWN) {
        return [{ text: `Its own files have ${megabytes(own)}, and there is room for ${megabytes(LARGEST_OWN)}` }];
    }
    return all > LARGEST ? [{ text: `It has ${megabytes(all)}, and there is room for ${megabytes(LARGEST)}` }] : [];
}

/** The icon's path among `files`. */
export const iconOf = (files) => ["icon.svg", "icon.png"].find((path) => files.has(path));

function pageFaults(files) {
    const faults = [];
    const file = iconOf(files);
    if (file === undefined) {
        faults.push({ text: "It has no icon: put icon.svg into its folder, or icon.png with 256 × 256 pixels" });
    } else {
        faults.push(...iconFaults(file, files.get(file)).map((text) => ({ text, file })));
    }
    if (files.has("icon.svg") && files.has("icon.png")) faults.push({ text: "It has two icons. Keep icon.svg" });
    const page = files.has("README.md") ? textOf(files.get("README.md")) : undefined;
    if (page === undefined) return [...faults, { text: "It has no README.md, which is its page in the marketplace" }];
    const says = (text) => faults.push({ text, file: "README.md" });
    if (inOneLine(pageOf(page)).length < 80) says("Say in a few sentences what the plugin does, and how");
    if (page.length > 32 * 1024) says("It is too long for a page");
    if (/<\/?[a-z][^>]*>/i.test(page.replace(/```[^]*?```|`[^`]*`/g, ""))) {
        says("It has HTML in it, which Glint doesn't show. Markdown does");
    }
    return faults;
}

/** The pictures of a plugin's page, in the order of their names. */
export const picturesOf = (files) => [...files.keys()].filter((path) => path.startsWith("pictures/"));

function pictureFaults(files) {
    const pictures = picturesOf(files);
    const faults = pictures
        .filter((path) => !(typeOf(path) in PICTURES) || typeOf(path) === "gif" || path.split("/").length > 2)
        .map((file) => ({ text: "It is no picture for the plugin's page. Those are PNG, JPEG or WebP", file }));
    if (pictures.length > MOST_PICTURES) {
        faults.push({ text: `It has ${pictures.length} pictures, and there is room for ${MOST_PICTURES}` });
    }
    for (const file of pictures.filter((path) => files.get(path).length > LARGEST_PICTURE)) {
        faults.push({ text: "It has more than 1 MB", file });
    }
    return faults;
}

/** The page that a README.md makes. Its pictures are shown apart, so they are taken out of the text. */
export function pageOf(readme) {
    const text = readme.replace(/!\[[^\]]*\]\([^)]*\)|\[!\[[^\]]*\]\([^)]*\)\]\([^)]*\)/g, "");
    return `${text.replace(/\n{3,}/g, "\n\n").trim()}\n`;
}

/** What CHANGELOG.md says of `version`, in a line. `undefined` when it says nothing. */
export function newsOf(changelog, version) {
    const sections = changelog.split(/^## +/m).slice(1);
    const versionIn = (section) => section.trim().split(/\s/, 1)[0].replace(/^v/, "");
    const section = sections.find((section) => versionIn(section) === version);
    if (section === undefined) return undefined;
    // An item of the list, or a paragraph, can go on in the lines after its first.
    const items = section
        .split("\n")
        .slice(1)
        .join("\n")
        .split(/\n\s*\n|\n(?=\s*[-*] )/)
        .map((item) => inOneLine(item.replace(/^\s*[-*] +/, "")));
    const said = items.filter((item) => item !== "").map((item) => (/[.!?…:]$/.test(item) ? item : `${item}.`));
    const text = inOneLine(said.join(" ").replace(/[`*_]|\[([^\]]*)\]\([^)]*\)/g, "$1"));
    return text === "" ? undefined : shortened(text.replace(/\.$/, ""), 500);
}
