// The files a plugin has. It gets those that the person chose, and asks Glint for what is in them.

import { PIECE, pieces } from "./bytes.js";
import { ask, begin, calls, evenSo } from "./now.js";
import { Picture } from "./picture.js";
import { unmarked } from "./sides.js";

/** The most bytes of a file that are read as a whole. The process has 1 GB for everything. */
const WHOLE = 256 << 20;

/**
 * How many bytes of a file are one part of it. What comes of one can be far larger: a thousand times, where it is
 * packed. And what is cut out of a text keeps all of that text in memory.
 */
const PART = 64 << 10;

/** A file or a folder. */
export class Item {
    constructor({ path, name, isFolder, isLink, isHidden, isOnline, size, modified }) {
        this.path = path;
        this.name = name;
        this.isFolder = isFolder;
        this.isLink = isLink;
        this.isHidden = isHidden;
        this.isOnline = isOnline;
        this.size = size;
        this.modified = new Date(modified);
    }

    get stem() {
        return this.type ? this.name.slice(0, -this.type.length - 1) : this.name;
    }

    get type() {
        const dot = this.name.lastIndexOf(".");
        // `.gitignore` has no type, and neither has a folder.
        return dot > 0 && !this.isFolder ? this.name.slice(dot + 1).toLowerCase() : "";
    }

    get parent() {
        const end = this.path.lastIndexOf("\\");
        // `C:\` is in nothing, and `C:\a` in `C:\`.
        if (end < 0 || end === this.path.length - 1) return "";
        return this.path.slice(0, end === 2 ? 3 : end);
    }

    within(folder) {
        const top = `${(folder.path ?? folder).replace(/\\$/, "")}\\`;
        return this.path.toLowerCase().startsWith(top.toLowerCase()) ? this.path.slice(top.length) : "";
    }

    toString() {
        return this.name;
    }

    async bytes(at = 0, length = Infinity) {
        checkPart(at, length);
        const first = await read(this.path, at, Math.min(length, PIECE));
        const whole = Math.max(0, Math.min(length, first.size - at));
        if (first.bytes.length >= whole) return first.bytes;
        if (whole > WHOLE) {
            throw new Error(`${this.name} is too large to read at once`);
        }
        const all = new Uint8Array(whole);
        let have = 0;
        let piece = first.bytes;
        while (piece.length) {
            all.set(piece, have);
            have += piece.length;
            if (have === whole) return all;
            piece = (await read(this.path, at + have, Math.min(whole - have, PIECE))).bytes;
        }
        // It has become shorter meanwhile.
        return all.slice(0, have);
    }

    stream(at = 0) {
        checkPart(at);
        const { path } = this;
        let piece = new Uint8Array();
        return new ReadableStream(
            {
                async pull(stream) {
                    if (!piece.length) piece = (await read(path, at, PIECE)).bytes;
                    const part = piece.subarray(0, PART);
                    piece = piece.subarray(part.length);
                    at += part.length;
                    if (part.length) stream.enqueue(part);
                    else stream.close();
                },
            },
            // Nothing is read before somebody wants it.
            { highWaterMark: 0 },
        );
    }

    async text(encoding) {
        const bytes = await this.bytes();
        return new TextDecoder(encoding ?? encodingOf(bytes)).decode(bytes);
    }

    async json() {
        return JSON.parse(await this.text());
    }

    async *texts(encoding) {
        const decoder = new TextDecoder(encoding ?? encodingOf(await this.bytes(0, 2)));
        for await (const bytes of this.stream()) {
            const text = decoder.decode(bytes, { stream: true });
            if (text) yield text;
        }
        const rest = decoder.decode();
        if (rest) yield rest;
    }

    async *lines(encoding) {
        // What there is of the line that hasn't ended yet, and a `\r` that a `\n` may follow.
        let begun = "";
        let half = "";
        for await (const part of this.texts(encoding)) {
            const text = half + part;
            half = text.endsWith("\r") ? "\r" : "";
            const [first, ...lines] = text.slice(0, text.length - half.length).split(/\r\n|\n|\r/);
            begun += first;
            for (const line of lines) {
                yield begun;
                begun = line;
            }
        }
        // After the last break there is nothing.
        if (begun || half) yield begun;
    }

    async list() {
        const { answer } = await ask("fs.list", { path: this.path });
        return answer.map((item) => new Item(item));
    }

    async *walk({ missed } = {}) {
        let items;
        try {
            items = await this.list();
        } catch (error) {
            if (!missed || error?.name === "AbortError") throw error;
            missed(this, error);
            return;
        }
        for (const item of items) {
            yield item;
            // What a link leads to isn't in the folder.
            if (item.isFolder && !item.isLink) yield* item.walk({ missed });
        }
    }

    async total() {
        const { answer } = await ask("fs.total", { path: this.path });
        return answer;
    }

    async hash(at, length) {
        checkPart(at, length);
        const { answer } = await ask("fs.hash", { path: this.path, at, length });
        return answer;
    }

    async identity() {
        const { answer } = await ask("fs.identity", { path: this.path });
        return answer;
    }

    picture({ page, at } = {}) {
        // With when it was changed: what the plugin has written anew is another picture.
        return new Picture({ file: this.path, changed: this.modified.getTime(), page, at });
    }

    beside(name) {
        const { path, parent } = this;
        if (!parent) throw new Error(`There is nothing beside ${path}`);
        return new Place(parent, name);
    }

    inside(name) {
        return new Place(this.path, name);
    }

    replace(data, { modified } = {}) {
        return write(this.path, data, { over: true, modified });
    }
}

/** Where something new goes. */
class Place {
    constructor(folder, name) {
        this.name = unmarked(name);
        this.path = `${folder.replace(/\\$/, "")}\\${this.name}`;
    }

    write(data, options) {
        return write(this.path, data, options);
    }

    async makeFolder() {
        const { answer } = await ask("fs.make", { path: this.path });
        return new Item(answer);
    }
}

/** The item at a path or a {@link Place}, or `null` when there is none. */
export async function itemAt(where) {
    const { answer } = await ask("fs.stat", { path: where.path ?? where });
    return answer && new Item(answer);
}

/** The items at a `place` that plugin.json names. */
export async function itemsAt(place) {
    const { answer } = await ask("fs.named", { place });
    return answer.map((item) => new Item(item));
}

/** A folder for what only the plugin's programs need. It goes with the call that is being answered. */
export async function temporaryFolder() {
    const { answer } = await begin("fs.temporary");
    return new Item(answer);
}

/** What is below a `folder` with one of these `names` or `types`. `missed` hears of the folders that can't be read. */
export async function* find(folder, { names, types, skip, missed } = {}) {
    const { answer: search } = await begin("find.start", { path: folder.path, names, types, skip });
    let isDone = false;
    try {
        while (!isDone) {
            const { answer } = await ask("find.next", { find: search });
            isDone = answer.isDone;
            for (const { item, why } of answer.missed) missed?.(new Item(item), new Error(why));
            for (const item of answer.items) yield new Item(item);
        }
    } finally {
        if (!isDone) evenSo(() => ask("find.drop", { find: search })).catch(() => {});
    }
}

/** Looks whether a file can have a part with a `length` that begins `at` this place. */
function checkPart(at = 0, length = Infinity) {
    const isCount = (number) => Number.isSafeInteger(number) && number >= 0;
    if (!isCount(at) || !(isCount(length) || length === Infinity)) {
        throw new RangeError(`No part of a file begins at ${at} and has ${length} bytes`);
    }
}

async function read(path, at, length) {
    const { answer, bytes } = await ask("fs.read", { path, at, length });
    return { size: answer.size, bytes };
}

/** Writes `data` to a new file, which goes to `path` once it is whole. A function has a program write it. */
async function write(path, data, { over = false, modified, downloaded = false } = {}) {
    const byProgram = typeof data === "function";
    const changed = modified === undefined ? undefined : Number(modified);
    const { answer: begun } = await ask("fs.create", { path, over, byProgram, modified: changed, downloaded });
    const { file } = begun;
    try {
        if (byProgram) await data(begun.path);
        else for await (const piece of pieces(data)) await ask("fs.write", { file }, piece);
        calls.getStore()?.signal?.throwIfAborted();
        // From here on it is there, though somebody stops the function now.
        const { answer } = await evenSo(() => ask("fs.finish", { file }));
        return new Item(answer);
    } catch (error) {
        evenSo(() => ask("fs.drop", { file })).catch(() => {});
        throw error;
    }
}

/** The encoding of a text by the mark it begins with, if it has one. Any other is UTF-8. */
function encodingOf([first, second]) {
    if (first === 0xff && second === 0xfe) return "utf-16le";
    return first === 0xfe && second === 0xff ? "utf-16be" : "utf-8";
}
