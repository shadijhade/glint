// Files that a test made up, and what a plugin may do with them. The rules are those of Glint
// (`crates/glint-core/src/plugins/files.rs`), but that a link always leads to where the plugin may not look.

import { bytesOf, together } from "../bytes.js";
import { calls } from "../now.js";
import { Refused } from "../talk.js";

/** The most bytes of a file in one answer, unless a test wants fewer. */
const MOST_READ = 4 << 20;

/** How many files are found at once. */
const MOST_FOUND = 100;

/** When the files were changed, unless a test says so. */
const MODIFIED = Date.UTC(2026, 0, 1);

/** What the folders are called here that a place in plugin.json begins with. */
const PLACES = {
    APPDATA: "C:\\Users\\You\\AppData\\Roaming",
    LOCALAPPDATA: "C:\\Users\\You\\AppData\\Local",
    USERPROFILE: "C:\\Users\\You",
    PROGRAMDATA: "C:\\ProgramData",
    PROGRAMFILES: "C:\\Program Files",
};

/** Some of what no plugin can write, whatever it may do. */
const PROGRAMS = /\.(exe|dll|com|scr|cpl|pif|lnk|url|sys)$/i;

/** What Windows reads by itself in any folder, or an agent. */
const READ = /(^|\\)(autorun\.inf|desktop\.ini|\.claude|\.env|\.gemini|\.mcp\.json|\.opencode|opencode\.jsonc?)$/i;

/** Refuses what no plugin can write. */
function checkName(path) {
    if (PROGRAMS.test(path)) throw new Refused(`${path}: no plugin writes programs or shortcuts`);
    if (READ.test(path)) throw new Refused(`${path}: no plugin writes what Windows and agents read by themselves`);
}

/** Some of what runs once somebody opens it. */
const RUN = /\.(bat|chm|cmd|hta|jar|js|msc|msi|msix|ps1|reg|vbs|wsf)$/i;

/** A drive, or a folder that a server shares: they are in no other folder. */
const TOP = /^(\w:|\\\\[^\\]+\\[^\\]+)$/;

/** How a path begins that says where something is, wherever one is. */
const WHOLE = /^(\w:|[\\/]{2}[^\\/]+[\\/][^\\/]+)([\\/]|$)/;

/** How many new folders a plan can have in one another. */
const MOST_NEW = 10;

/** What nothing can be called in Windows. */
const NO_NAME = /^$|[<>:"/\\|?*\x00-\x1f]|[. ]$|^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i;

/** Where a number goes in the path of a file whose name is taken, and in that of a folder. */
const BEFORE_TYPE = /(?<=[^\\])(\.[^.\\]*)?$/;
const END = /$/;

export class Files {
    /** How many bytes the plugin has read of each file, by its path. */
    reads = {};
    #may;
    #partSize;
    /** By their paths in lower case. A folder has no `bytes`. */
    #items = new Map();
    /** What was given for each call, by its number: `{ how, items }`, where `how` is as in `"read"`. */
    #given = new Map();
    #picked = [];
    #made = [];
    /** The files that the plugin has begun, by their numbers. */
    #begun = new Map();
    /** The paths of its temporary folders, and the call that each of them is for. */
    #temporary = new Map();
    #last = 0;

    constructor(files, may, partSize = MOST_READ) {
        this.#may = may;
        this.#partSize = partSize;
        for (const [path, file] of Object.entries(files)) this.add(path, file);
    }

    /** Puts a `file` at `path`, as a test has it: what is in it, or that with more about it. */
    add(path, file) {
        const isAbout = file && Object.getPrototypeOf(file) === Object.prototype;
        const { data = "", modified = MODIFIED, sameAs, ...about } = isAbout ? file : { data: file };
        if (!WHOLE.test(path)) throw new Error(`A test names its files by whole paths, such as "C:\\a.txt": ${path}`);
        const other = sameAs && this.#at(sameAs);
        if (sameAs && !other?.bytes) throw new Error(`There is no file at ${sameAs}`);
        const isFolder = data === null || /[\\/]$/.test(path);
        const bytes = isFolder ? undefined : (other?.bytes ?? new Uint8Array(bytesOf(data)));
        const item = this.#put(plain(path), bytes, Number(modified));
        Object.assign(item, about, other && { id: other.id });
    }

    remove(path) {
        const item = this.#at(path);
        if (!item) throw new Error(`There is nothing at ${path}`);
        this.#removes(item);
    }

    has(path) {
        return Boolean(this.#at(path));
    }

    isFolder(path) {
        const item = this.#at(path);
        if (!item) throw new Error(`There is nothing at ${path}`);
        return !item.bytes;
    }

    allPaths() {
        return [...this.#items.values()].filter(({ bytes }) => bytes).map(({ path }) => path);
    }

    /** The paths of those that the plugin has written as something from a stranger. */
    downloads() {
        return [...this.#items.values()].filter(({ isDownloaded }) => isDownloaded).map(({ path }) => path);
    }

    bytesAt(path) {
        const { bytes } = this.#at(path) ?? {};
        if (!bytes) throw new Error(`There is no file at ${path}`);
        return bytes;
    }

    /** Gives a call the items at `paths`, `how` the person did that: "chosen", or "shown". */
    give(call, paths, how = "chosen") {
        const items = paths.map((path) => this.#at(path));
        const missing = items.indexOf(undefined);
        if (missing >= 0) throw new Error(`There is nothing at ${paths[missing]}`);
        this.#given.set(call, { how, items: items.map(placeOf) });
        return items.map(itemOf);
    }

    /** Gives a call that isn't over the items at `paths` as well. */
    giveMore(call, paths) {
        const before = this.#given.get(call);
        const items = this.give(call, paths);
        this.#given.get(call).items.push(...before.items);
        return items;
    }

    /** The call is over. After the last one, nothing is the plugin's own any more. */
    takeBack(call) {
        this.#given.delete(call);
        for (const [path, owner] of this.#temporary) {
            if (owner !== call && this.#given.size) continue;
            this.#temporary.delete(path);
            if (this.has(path)) this.remove(path);
        }
        if (this.#given.size) return;
        this.#made = [];
        for (const file of [...this.#begun.keys()]) this.drop({ file });
    }

    /** Whether the person can pick anything for the plugin. */
    get takesPicks() {
        return this.#may.some(({ read, write }) => read === "picked" || write === "picked");
    }

    /** The person picks what is at `path` for the plugin. */
    pick(path) {
        const item = this.#at(path);
        if (!item) throw new Error(`There is nothing at ${path} to pick`);
        this.unpick(path);
        this.#picked.push(placeOf(item));
        return itemOf(item);
    }

    /** The plugin doesn't have it any more. */
    unpick(path) {
        const lower = plain(path).toLowerCase();
        this.#picked = this.#picked.filter((place) => place.path.toLowerCase() !== lower);
    }

    /** What the person has picked, of what is still there. */
    picked() {
        return this.#picked.flatMap(({ path }) => this.#at(path) ?? []).map(itemOf);
    }

    /** What is at `path`, which the plugin may read there, or `search` all the way down. */
    there(path, way = "read") {
        if (!this.#lets(path, way)) throw refused(path, way === "read" ? "read it" : "look through all that is in it");
        return this.#found(path);
    }

    /** Whether there is a folder at `path`, for a program to run in. It reads what it wants wherever it runs. */
    isFolder(path) {
        const found = this.#at(path);
        return found !== undefined && found.bytes === undefined;
    }

    /** What is at `path`, to be shown to the person: also a folder that the plugin may only put something in. */
    toShow(path) {
        const isFolder = this.#at(path)?.bytes === undefined;
        if (!this.#lets(path, "read") && !(isFolder && this.#lets(path, "add"))) throw refused(path, "open it");
        return this.#found(path);
    }

    /** The same for what is opened for them as Glint does it. */
    toOpen(path) {
        const found = this.toShow(path);
        if (found.bytes && (PROGRAMS.test(path) || RUN.test(path)))
            throw new Refused(`${path}: to open it is to run it`);
        return found;
    }

    /** What is in the file at `path`, for the plugin to have. */
    contents(path) {
        const { bytes, isOnline, fails } = this.there(path);
        if (!bytes) throw new TypeError(`${path}: a folder can't be read`);
        if (isOnline && !this.#lets(path, "fetch")) {
            throw refused(path, "read it, as its contents are only online and would have to be downloaded");
        }
        if (fails) throw failed(path, fails);
        return bytes;
    }

    // What the plugin asks for, by the names it has for that: `fs.stat` and so on.

    stat({ path }) {
        if (!this.#lets(path, "read") || this.#at(path)?.isLink) throw refused(path, "read it");
        const found = this.#at(path);
        return { answer: found && itemOf(found) };
    }

    list({ path }) {
        const folder = this.there(path);
        if (folder.fails) throw failed(path, folder.fails);
        return { answer: this.#in(folder).map(itemOf) };
    }

    named({ place }) {
        if (!this.#may.some(({ read }) => [read].flat().includes(place))) throw refused(place, "read it");
        return { answer: [...this.#items.values()].filter(({ path }) => isAt(path, place)).map(itemOf) };
    }

    read({ path, at = 0, length = Infinity }) {
        const whole = this.contents(path);
        const bytes = whole.subarray(at, at + Math.min(length ?? Infinity, this.#partSize));
        const { path: known } = this.#at(path);
        this.reads[known] = (this.reads[known] ?? 0) + bytes.length;
        return { answer: { size: whole.length }, bytes };
    }

    total({ path }) {
        const item = this.there(path);
        const files = item.bytes ? [itemOf(item)] : this.below(path).filter(({ isFolder }) => !isFolder);
        return { answer: { size: files.reduce((sum, { size }) => sum + size, 0), files: files.length } };
    }

    async hash({ path, at, length }) {
        const bytes = this.contents(path);
        // Some text that only the same bytes have, as the one that Glint gives.
        const part = bytes.subarray(at ?? 0, (at ?? 0) + (length ?? Infinity));
        const hash = await crypto.subtle.digest("SHA-256", part);
        return { answer: Array.from(new Uint8Array(hash), (byte) => byte.toString(16).padStart(2, "0")).join("") };
    }

    identity({ path }) {
        const { id } = this.there(path);
        const links = [...this.#items.values()].filter((item) => item.id === id).length;
        return { answer: { id: String(id), links } };
    }

    create({ path, over, byProgram, modified = MODIFIED, downloaded }) {
        path = plain(path);
        checkName(path);
        const found = over && this.#at(path);
        if (found && !(found.bytes && this.#lets(path, "write"))) throw refused(path, "write it");
        if (!found && !this.#lets(folderOf(path), "add")) throw refused(path, "add anything there");
        const file = (this.#last += 1);
        // Until it is whole, it is beside where it goes.
        const at = path.replace(/[^\\]*$/, (name) => `~${file} ${name}`);
        this.#begun.set(file, {
            path,
            replaces: Boolean(found),
            pieces: [],
            modified,
            downloaded,
            at: byProgram && this.#put(at, new Uint8Array(), MODIFIED).path,
        });
        return { answer: { file, path: at } };
    }

    /** What a program writes to the file at `path`. */
    writes(path, data) {
        this.#put(plain(path), new Uint8Array(bytesOf(data)), MODIFIED);
    }

    write({ file }, bytes) {
        this.#file(file).pieces.push(bytes);
    }

    finish({ file }) {
        const { path, replaces, pieces, modified, downloaded, at } = this.#file(file);
        const bytes = at ? this.bytesAt(at) : new Uint8Array(together(pieces));
        this.drop({ file });
        const made = this.#makes(replaces ? path : this.#free(path, BEFORE_TYPE), bytes, modified);
        this.#at(made.answer.path).isDownloaded = downloaded;
        return made;
    }

    drop({ file }) {
        const { at } = this.#begun.get(file) ?? {};
        if (at) this.#items.delete(at.toLowerCase());
        this.#begun.delete(file);
    }

    make({ path }) {
        path = plain(path);
        checkName(path);
        if (!this.#lets(folderOf(path), "add")) throw refused(path, "add anything there");
        return this.#makes(this.#free(path, END));
    }

    temporary({ for: call }) {
        const made = this.#makes(`${PLACES.LOCALAPPDATA}\\Temp\\glint-${(this.#last += 1)}`);
        this.#temporary.set(made.answer.path, call);
        return made;
    }

    /**
     * The items below the folder at `path`, but for what is in the folders that `isLeft` out by their names. `misses`
     * hears of those that can't be read.
     */
    below(path, isLeft = () => false, misses = () => {}) {
        const each = (folder) => {
            if (folder.fails) misses(itemOf(folder), folder.fails);
            if (folder.fails || folder.bytes || folder.isLink) return [];
            return this.#in(folder).flatMap((item) => [item, ...(isLeft(nameOf(item.path)) ? [] : each(item))]);
        };
        const folder = this.there(path, "search");
        if (folder.fails) throw failed(path, folder.fails);
        return each(folder).map(itemOf);
    }

    /**
     * Looks whether the `steps` of a plan can be done, as Glint does before it asks the person. What this gives does
     * those that they agreed to, by their numbers.
     */
    planned(steps) {
        const each = steps.map((step) => this.#step(step));
        return (numbers) => {
            for (const number of numbers) each[number]();
        };
    }

    /** One of them. It is for the item that is there now, wherever a step before has put that. */
    #step({ recycle, move, copy, rename, to }) {
        const path = recycle ?? move ?? copy ?? rename;
        const item = this.there(path);
        if (TOP.test(item.path)) throw new TypeError(`${path}: a whole drive can't be part of a plan`);
        const before = item.bytes ? BEFORE_TYPE : END;
        if (rename) this.#canBeCalled(item, to);
        const folder = move || copy ? this.#target(to) : () => folderOf(item.path);
        return () => {
            if (this.#at(item.path) !== item) throw new Error(`${nameOf(path)}: it isn't there`);
            if (recycle) return this.#removes(item);
            if (!copy && isOneOf([placeOf(item)], folder(), true)) throw failed(path, "it can't go into itself");
            const free = this.#free(`${folder()}\\${rename ? to : nameOf(item.path)}`, before, copy ? undefined : item);
            const each = [item, ...this.#inside(item)].map((item) =>
                copy ? { ...item, id: (this.#last += 1) } : item,
            );
            if (!copy) this.#removes(item);
            const { length } = item.path;
            for (const one of each) this.#holds(Object.assign(one, { path: free + one.path.slice(length) }));
        };
    }

    #canBeCalled({ path, bytes }, name) {
        if (NO_NAME.test(name)) throw new TypeError(`${name}: nothing can have this name`);
        const isOne = (name) => PROGRAMS.test(name) || RUN.test(name);
        const was = nameOf(path);
        if (bytes && isOne(name) && !(isOne(was) && typeOf(was) === typeOf(name))) {
            throw new Refused(`${name}: no plugin makes a program of something else`);
        }
        if (READ.test(name) && !READ.test(was)) {
            throw new Refused(`${name}: no plugin makes something of it that agents read by themselves`);
        }
    }

    /**
     * The folder at `path`, which something is to go to. It needn't be there yet. What this gives says where it is
     * then.
     */
    #target(path) {
        const target = plain(path);
        let folder = target;
        let count = 0;
        while (folder && !this.#at(folder)) {
            if (NO_NAME.test(nameOf(folder))) throw new TypeError(`${path}: no folder can have this name`);
            folder = folderOf(folder);
            count += 1;
        }
        if (count > MOST_NEW) throw new TypeError(`${path}: over ${MOST_NEW} new folders in one another`);
        const found = folder && this.#at(folder);
        if (!found || found.bytes) throw new TypeError(`${path}: no folder`);
        // One that is there can be in a folder that the plugin may put something in.
        let given = folder;
        while (given && !this.#lets(given, "read") && !this.#lets(given, "add")) given = folderOf(given);
        if (!given) throw refused(path, "add anything there");
        const isNew = target.slice(folder.length);
        return () => found.path + isNew;
    }

    #at(path) {
        return this.#items.get(plain(path).toLowerCase());
    }

    #found(path) {
        const found = this.#at(path);
        if (!found) throw failed(path, "it isn't there");
        if (found.isLink) throw refused(path, "read it");
        return found;
    }

    /** What is in the folder itself, and all that is in it however deep. */
    #in({ path }) {
        const lower = path.toLowerCase();
        return [...this.#items.values()].filter((item) => folderOf(item.path)?.toLowerCase() === lower);
    }

    #inside({ path }) {
        const begins = `${path}\\`.toLowerCase();
        return [...this.#items].filter(([lower]) => lower.startsWith(begins)).map(([, item]) => item);
    }

    #file(number) {
        const file = this.#begun.get(number);
        if (!file) throw new TypeError("no file with this number is being written");
        return file;
    }

    #makes(path, bytes, modified = MODIFIED) {
        const item = this.#put(path, bytes, modified);
        this.#made.push(placeOf(item));
        return { answer: itemOf(item) };
    }

    /** `path`, or the first one that is free with a number `before` its end. For `item` its own is. */
    #free(path, before, item) {
        const isTaken = (path) => ![undefined, item].includes(this.#items.get(path.toLowerCase()));
        let free = path;
        for (let number = 2; isTaken(free); number += 1) {
            free = path.replace(before, (end) => ` (${number})${end}`);
        }
        return free;
    }

    #put(path, bytes, modified) {
        return this.#holds({ path, bytes, modified, id: (this.#last += 1) });
    }

    /** Has the `item` at its path, in a folder that is there. */
    #holds(item) {
        const { path, modified } = item;
        const folder = folderOf(path);
        if (folder && !this.#at(folder)) this.#put(folder, undefined, modified);
        this.#items.set(path.toLowerCase(), item);
        return item;
    }

    #removes(item) {
        for (const { path } of [item, ...this.#inside(item)]) this.#items.delete(path.toLowerCase());
    }

    /**
     * Whether the plugin may do this with what is at `path`: `read` it, `fetch` what is only online of it, `search` all
     * that is below it, `write` it anew, or `add` something in it. It may do nothing while no call is under way. A test
     * that calls one of the plugin's functions itself does so for Glint.
     */
    #lets(path, way) {
        const isUnderWay = this.#given.size || !calls.getStore();
        if (!path || !isUnderWay) return false;
        path = plain(path);
        const may = (right, what) => this.#may.some((entry) => entry[right] === what);
        const given = (how) => [...this.#given.values()].flatMap((given) => (given.how === how ? given.items : []));
        const isIn = (places) => isOneOf(places, path, way === "add");
        const reads = ["read", "fetch", "search"].includes(way);
        const right = reads ? "read" : "write";
        if (isIn(this.#made)) return true;
        if (may(right, "chosen") && isIn(given("chosen"))) return true;
        if (may(right, "picked") && isIn(this.#picked)) return true;
        if (reads) {
            const places = this.#may.flatMap(({ read }) => read ?? []);
            const isShown = way !== "fetch" && may("read", "shown") && isIn(given("shown"));
            const isNear = (how) => given(how).some((item) => isBeside(path, item.path));
            const isBesideShown = () => way === "read" && may("read", "shown") && isNear("shown");
            const isBesideOne = () => (way !== "search" && isNear("chosen")) || isBesideShown();
            if (isShown || (may("read", "beside") && isBesideOne())) return true;
            return places.some((place) => isAt(path, place));
        }
        if (way !== "add" || !may("write", "beside")) return false;
        const isAround = (item) => folderOf(item.path)?.toLowerCase() === path.toLowerCase();
        return given("chosen").some(isAround) || isIn(given("chosen"));
    }
}

/** What a plugin looks for below a folder: `find.start` and so on. */
export class Finds {
    #files;
    #begun = new Map();
    #last = 0;

    constructor(files) {
        this.#files = files;
    }

    start({ path, names, types, skip = [] }) {
        const isAny = (names, name) => names.some((like) => new RegExp(`^${pattern(like)}$`, "i").test(name));
        const isIt = ({ name, isFolder }) => {
            const type = isFolder ? undefined : /.\.([^.]+)$/.exec(name)?.[1].toLowerCase();
            return names || types ? isAny(names ?? [], name) || (types ?? []).includes(type) : true;
        };
        const missed = [];
        const found = this.#files.below(
            path,
            (name) => isAny(skip, name),
            (item, why) => missed.push({ item, why: `${item.name}: ${why}` }),
        );
        this.#begun.set((this.#last += 1), { items: found.filter(isIt), missed });
        return { answer: this.#last };
    }

    next({ find }) {
        const { items, missed } = this.#begun.get(find);
        const next = items.splice(0, MOST_FOUND);
        return { answer: { items: next, missed: missed.splice(0), isDone: !items.length } };
    }

    drop({ find }) {
        this.#begun.delete(find);
    }
}

/** `path` as Windows writes it, and without a backslash at its end. */
function plain(path) {
    return path.replaceAll("/", "\\").replace(/\\+$/, "");
}

function nameOf(path) {
    return path.slice(path.lastIndexOf("\\") + 1);
}

function folderOf(path) {
    return TOP.test(path) || !path.includes("\\") ? undefined : path.slice(0, path.lastIndexOf("\\"));
}

/** What stands behind the last dot of a `name`. */
function typeOf(name) {
    return name.slice(name.lastIndexOf(".") + 1).toLowerCase();
}

/** An item as the plugin gets it. */
function itemOf({ path, bytes, modified, isLink = false, isHidden = false, isOnline = false }) {
    const is = { isFolder: !bytes, isLink, isHidden, isOnline };
    // A drive is called as its path is, and that has a backslash.
    const isTop = TOP.test(path);
    const whole = isTop ? `${path}\\` : path;
    return { path: whole, name: isTop ? whole : nameOf(path), ...is, size: bytes?.length ?? 0, modified };
}

/** Where an item is that the plugin was given. It has the place, though a plan puts the item elsewhere. */
function placeOf({ path, bytes }) {
    return { path, isFolder: !bytes };
}

/**
 * Whether `path` is that of one of the `places`, or in one that is a folder. Something is put `into` a folder alone.
 */
function isOneOf(places, path, into = false) {
    const lower = path.toLowerCase();
    return places.some((place) => {
        const at = place.path.toLowerCase();
        return place.isFolder ? lower === at || lower.startsWith(`${at}\\`) : !into && lower === at;
    });
}

/** Whether `path` is that of something beside what is at `other`: in the same folder, or in a folder there. */
function isBeside(path, other) {
    const folder = folderOf(other);
    if (!folder || !isOneOf([{ path: folder, isFolder: true }], path)) return false;
    return path.slice(folder.length + 1).split("\\").length <= 2;
}

/** The `name` as a pattern, in which a `*` stands for any text. */
function pattern(name) {
    return name.replace(/[\\^$.+?()[\]{}|]/g, "\\$&").replaceAll("*", "[^\\\\]*");
}

/** Whether `path` is one of those at a `place` of plugin.json. */
function isAt(path, place) {
    const [, root, rest] = /^%(\w+)%\/(.*)$/.exec(place) ?? [];
    if (!PLACES[root]) return false;
    return new RegExp(`^${pattern(`${PLACES[root]}\\${plain(rest)}`)}$`, "i").test(path);
}

function refused(path, what) {
    return new Refused(`${path}: nothing in "may" lets the plugin ${what}`);
}

/** That something went wrong with what is at `path`, for the person to read. */
function failed(path, why) {
    return new Error(`${nameOf(plain(path))}: ${why}`);
}
