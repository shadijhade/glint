// @ts-self-types="./test.d.ts"
// Tries out a plugin in a test, without Glint's windows. The plugin's functions run as they do in Glint. What Glint
// does for the plugin is in `stand-in`, and so is the person in front of it.

import { Item } from "./files.js";
import { Served } from "./serve.js";
import { Agents } from "./stand-in/agents.js";
import { Files, Finds } from "./stand-in/files.js";
import { Looks } from "./stand-in/looks.js";
import { Net } from "./stand-in/net.js";
import { Page } from "./stand-in/page.js";
import { Kept, Person, Picks, Servers } from "./stand-in/person.js";
import { Pictures } from "./stand-in/pictures.js";
import { Programs } from "./stand-in/programs.js";
import { Talk } from "./talk.js";

export async function startGlint(options) {
    const glint = new Glint(options);
    await glint.starts(options);
    return glint;
}

/** What shows a page, by the names that plugin.json has for it. */
const SHOW = { command: "commands", preview: "previews", place: "places" };

/** The most characters of a mark on an item, and of one above the files. */
const LONGEST_MARK = 12;
const LONGEST_ABOVE = 40;

/** The network of a test that has none. */
const nobody = ({ url }) => {
    throw new Error(`Nobody answers at ${new URL(url).hostname}: the test has no \`network\``);
};

/** Glint with one plugin, and with files and all else that a test made up. */
class Glint {
    log = [];
    #manifest;
    #files;
    #kept;
    #secrets;
    #servers;
    #person;
    #looks;
    #agents;
    /** What does what the plugin asks for: `fs.list` is `list` of the part `fs`. */
    #parts;
    #talk;
    /** The pages that are open, by their numbers. */
    #pages = new Map();
    /** Where each of the things stands that the plugin has found. */
    #found = new WeakMap();

    constructor({ plugin, manifest, network = nobody, programs = {}, agrees = () => true, ...others }) {
        const { files = {}, picked = [], picks = [], stored = {}, secrets = {}, servers = [], agents = {} } = others;
        const may = manifest.may ?? [];
        this.#manifest = manifest;
        this.#files = new Files(files, may, others.partSize);
        for (const path of picked) this.#files.pick(path);
        this.#kept = new Kept(stored);
        this.#secrets = new Kept(secrets);
        this.#servers = new Servers(servers, may, agrees);
        const running = new Programs(programs, may, this.#files);
        const net = new Net(network, may, this.#servers.list, others.nearby);
        this.#person = new Person(this.#files, running, net, may, agrees);
        this.#looks = new Looks(may, others.look);
        this.#agents = new Agents(
            agents,
            may,
            () => this.#talk,
            (number) => this.#pages.get(number),
        );
        const next = [...picks];
        this.#parts = {
            fs: this.#files,
            find: new Finds(this.#files),
            look: this.#looks,
            agents: this.#agents,
            picture: new Pictures(this.#files, others.encodes),
            run: running,
            net,
            store: this.#kept,
            secret: this.#secrets,
            folders: new Picks(this.#files, true, next),
            files: new Picks(this.#files, false, next),
            servers: this.#servers,
            open: this.#person,
            reveal: this.#person,
            visit: this.#person,
            copy: this.#person,
            plan: this.#person,
            renew: this.#person,
        };
        // Each hears the other as through a pipe: a little later, and in memory of its own.
        const pipe = (hear) => (pieces) => {
            const copies = pieces.map((piece) => new Uint8Array(piece));
            queueMicrotask(() => copies.forEach(hear));
        };
        const served = new Served(
            pipe((chunk) => this.#talk.hear(chunk)),
            async () => ({ default: plugin }),
            (error) => this.log.push(error),
            // A test sees each state of a page, however short it is there, and is heard whenever a function says how
            // far it is.
            { stays: 0, calculates: 0, rests: 0 },
        );
        this.#talk = new Conversation(
            pipe((chunk) => served.hear(chunk)),
            this,
        );
    }

    async starts({ language = "en", isRightToLeft = /^(ar|he)\b/.test(language), region = "en-US", ...set }) {
        const { decimal = ".", group = ",", hourCycle, calendar } = set;
        const about = { language, isRightToLeft, region, decimal, group, hourCycle, calendar };
        await this.#talk.ask("start", { protocol: 1, glint: "0.0.0", ...about });
    }

    async run(name, ...paths) {
        return this.#shows("command", name, paths);
    }

    async preview(name, path) {
        return this.#shows("preview", name, [path]);
    }

    async place(name) {
        return this.#shows("place", name, []);
    }

    begin(name, ...paths) {
        const kind = Object.keys(SHOW).find((kind) => this.#called(kind, name));
        if (!kind) throw new Error(`plugin.json has nothing that is called "${name}"`);
        return this.#begins(kind, name, paths);
    }

    async thumbnail(path, { size = 256 } = {}) {
        const called = (this.#manifest.thumbnails ?? []).find(({ types }) => types.includes(typeOf(path)));
        if (!called) throw new Error(`plugin.json has no thumbnails for ${path}, so Glint doesn't ask for one`);
        return this.#shown([path], async ([item]) => {
            const { answer, bytes } = await this.#talk.ask("thumbnail", { name: called.call, item, size });
            if (!answer) return {};
            const { bytes: [at, length] = [], ...picture } = answer;
            return { answer: length === undefined ? picture : { ...picture, data: bytes.slice(at, at + length) } };
        });
    }

    async columns(path) {
        const type = typeOf(path);
        const columns = (this.#manifest.columns ?? []).filter(({ types }) => !types || types.includes(type));
        const names = columns.map(({ call }) => call);
        const [values] = await this.#shown([path], (items) => this.#talk.ask("columns", { names, items }));
        return Object.fromEntries(columns.map(({ label }, at) => [label, values[at]]));
    }

    async marks(path) {
        const marks = (this.#manifest.marks ?? []).map(({ call }) =>
            this.#shown([path], ([folder]) => this.#talk.ask("marks", { name: call, folder })),
        );
        const each = Object.entries(Object.assign({}, ...(await Promise.all(marks))));
        const longest = (name) => (name === "." ? LONGEST_ABOVE : LONGEST_MARK);
        return Object.fromEntries(
            each.map(([name, mark]) => [name, { ...mark, text: shortened(mark.text, longest(name)) }]),
        );
    }

    async search(text) {
        const found = (this.#manifest.search ?? []).map(async ({ call, keyword }) => {
            const [word, ...rest] = text.split(" ");
            if (keyword && word.toLowerCase() !== keyword) return [];
            const search = this.#talk.number();
            const about = { name: call, text: keyword ? rest.join(" ") : text };
            const { answer } = await this.#talk.ask("search", about, { id: search });
            answer.forEach((found, at) => this.#found.set(found, { search, at }));
            return answer;
        });
        return (await Promise.all(found)).flat();
    }

    async choose(found) {
        const where = this.#found.get(found);
        if (!where) throw new Error("That is nothing that `search` has found");
        if (!found.runs) return void this.opened.push(found.open);
        const page = this.#opens("found", where, []);
        await page.done;
        return page;
    }

    async wear(theme, isDark = this.look.isDark) {
        Object.assign(this.look, { theme, isDark });
        for (const page of this.#pages.values()) await page.looksChange();
    }

    item(path) {
        const [item] = this.#files.give(this.#talk.number(), [path]);
        return new Item(item);
    }

    text(path) {
        return new TextDecoder("utf-8", { ignoreBOM: true }).decode(this.bytes(path));
    }

    bytes(path) {
        return this.#files.bytesAt(path);
    }

    picture(path) {
        return JSON.parse(this.text(path));
    }

    has(path) {
        return this.#files.has(path);
    }

    add(path, file) {
        this.#files.add(path, file);
    }

    remove(path) {
        this.#files.remove(path);
    }

    get paths() {
        return this.#files.allPaths();
    }

    get downloads() {
        return this.#files.downloads();
    }

    get reads() {
        return this.#files.reads;
    }

    get look() {
        return this.#looks.look;
    }

    get agents() {
        return this.#agents;
    }

    get stored() {
        return this.#kept.values;
    }

    get secrets() {
        return this.#secrets.values;
    }

    get servers() {
        return this.#servers.list;
    }

    get opened() {
        return this.#person.opened;
    }

    get revealed() {
        return this.#person.revealed;
    }

    get copied() {
        return this.#person.copied;
    }

    get plans() {
        return this.#person.plans;
    }

    get renewals() {
        return this.#person.renewals;
    }

    asked(method, params, { bytes }) {
        const [part, what = part] = method.split(".");
        const does = this.#parts[part];
        if (!does?.[what]) throw new TypeError(`There is no "${method}" in a test`);
        return does[what](params, bytes, (isCostly) => this.#pages.get(params.page)?.acts(isCostly));
    }

    told(method, { page, ...params }, bytes) {
        this.#pages.get(page)?.hears(method, params, bytes);
    }

    /** What plugin.json says of the command or the like that has this label, or this function. */
    #called(kind, name) {
        return this.#manifest[SHOW[kind]]?.find(({ call, label }) => name === label || name === call);
    }

    async #shows(kind, name, paths) {
        const page = this.#begins(kind, name, paths);
        await page.done;
        return page;
    }

    #begins(kind, name, paths) {
        const called = this.#called(kind, name);
        if (!called) throw new Error(`plugin.json has no ${kind} "${name}"`);
        if (kind !== "place") this.#checkItIsFor(called, paths);
        return this.#opens(kind, { name: called.call }, paths);
    }

    /**
     * Looks whether a command or a preview is for items such as those at `paths`. The rules are Glint's (`in_menu` in
     * `crates/glint-model/src/plugins/command.rs`), but for what has to lie around them, which a test needn't make up.
     */
    #checkItIsFor({ label, types, kinds = types ? "files" : "any", scope, atLeast = 0, atMost }, paths) {
        const complain = (what) => {
            throw new Error(`plugin.json has "${label}" for ${what}, so Glint doesn't offer it here`);
        };
        if (paths.length < atLeast) complain(`${atLeast} or more items`);
        if (paths.length > atMost) complain(`${atMost} items at most`);
        const isFolder = paths.map((path) => this.#files.isFolder(path));
        // Of a folder there is also the menu of the empty space in it, where no command for files is unless it says so.
        const isOfItems = scope === undefined ? types || kinds === "files" : scope === "items";
        if (paths.length === 1 && isFolder[0] && !isOfItems) return;
        if (scope === "folders") complain("the empty space in a folder");
        if (kinds !== "any" && isFolder.some((is) => is !== (kinds === "folders"))) complain(`${kinds} alone`);
        const other = paths.find((path, at) => types && !isFolder[at] && !types.includes(typeOf(path)));
        if (other) complain(`files that end in .${types.join(", .")}, and not for ${other}`);
    }

    /** Has the plugin show what it has for the items at `paths`. `about` says which of its functions does that. */
    #opens(kind, about, paths) {
        const number = this.#talk.number();
        const page = new Page(this.#talk, number, {
            gives: (dropped) => this.#files.giveMore(number, dropped),
            closes: () => {
                this.#files.takeBack(number);
                this.#agents.closes(number);
                this.#pages.delete(number);
            },
            fails: (call) => this.#agents.fails(call),
        });
        const items = this.#files.give(number, paths);
        this.#pages.set(number, page);
        page.begins(kind, { ...about, items });
        return page;
    }

    /**
     * What the plugin answers to `asks`, which gets the items at `paths`: they are in a folder that somebody opened.
     */
    async #shown(paths, asks) {
        const number = this.#talk.number();
        const items = this.#files.give(number, paths, "shown");
        try {
            const { answer } = await asks(items);
            return answer;
        } finally {
            this.#files.takeBack(number);
        }
    }
}

/** What the name of the file at `path` ends in: "txt". */
const typeOf = (path) => /[^\\/]\.([^.\\/]+)$/.exec(path)?.[1].toLowerCase();

/** A `text` as Glint shortens it: around "…" stand its beginning and its end, with `most` characters in all. */
function shortened(text, most) {
    const each = Array.from(new Intl.Segmenter().segment(text), ({ segment }) => segment);
    if (each.length <= most) return text;
    const end = Math.floor(((most - 1) * 2) / 5);
    const [begins, ends] = [each.slice(0, most - 1 - end), each.slice(-end)].map((part) => part.join(""));
    return `${begins.trimEnd()}…${ends.trimStart()}`;
}

/** The conversation with a plugin, in which a failure tells where in the plugin it comes from. */
class Conversation extends Talk {
    #glint;

    constructor(write, glint) {
        super(write, glint);
        this.#glint = glint;
    }

    async ask(...what) {
        try {
            return await super.ask(...what);
        } catch (error) {
            if (error.name !== "AbortError") error.cause = this.#glint.log.at(-1);
            throw error;
        }
    }
}
