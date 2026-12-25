// Runs the functions of a plugin for Glint, and keeps the pages that they show.

import * as timers from "node:timers/promises";
import { use } from "./agents.js";
import { Item } from "./files.js";
import { TIDIES, app, calls, connect, localeOf } from "./now.js";
import { Shown, cell, howFar } from "./page.js";
import { pictureOf } from "./picture.js";
import { Talk } from "./talk.js";

/** What Glint calls that shows a page, and what is for one that is there. */
const SHOW = ["command", "preview", "place", "found"];
const ON_PAGE = ["press", "tool", "agents"];

/** How many states of a page are kept, for a press that was on its way while the page changed. As many searches are. */
const KEPT = 16;

/** For how many items at once a column's values are asked for. */
const AT_ONCE = 8;

/** For how many milliseconds a function is waited for that the person has stopped. */
const MOMENT = 1_000;

/**
 * For how many milliseconds
 *
 * - a page `stays` as it was drawn, as nobody could follow one that changes more often,
 * - a function `calculates` before `progress` lets in what Glint has to say,
 * - somebody who moves what is in a picture `rests` before that is drawn as it stays, and
 * - a column's function `takes` for an item, before the row stays empty.
 */
const TIMES = { stays: 100, calculates: 50, rests: 200, takes: 10_000 };

/** A plugin that Glint talks to. */
export class Served {
    #talk;
    #load;
    #log;
    #times;
    /** What went wrong last. */
    #logged;
    /** The plugin, once it is loaded. */
    #plugin;
    /** The pages of the commands that somebody waits for or looks at, by their numbers. */
    #pages = new Map();
    /** What each of the last searches found that does something when it is chosen, by the searches' numbers. */
    #found = new Map();
    /** What the pages offer to agents, by the pages' numbers: the tools, and the function for who is here. */
    #offers = new Map();
    /** The numbers of the pages that go on out of sight. */
    #unseen = new Set();

    /**
     * @param {(pieces: Uint8Array[]) => void} write Sends bytes to Glint.
     * @param {() => Promise<{ default: any }>} load Loads the plugin's `main`.
     * @param {(error: any) => void} log Notes what went wrong, for who writes the plugin.
     * @param {Partial<typeof TIMES>} times How long some things take, if that is something else.
     */
    constructor(write, load, log, times = {}) {
        this.#talk = new Talk(write, this);
        this.#load = load;
        this.#log = log;
        this.#times = { ...TIMES, ...times };
        connect(this.#talk);
    }

    /** Takes bytes that came from Glint. */
    hear(chunk) {
        this.#talk.hear(chunk);
    }

    asked(method, params, { id, stop }) {
        const page = ON_PAGE.includes(method) ? params.page : SHOW.includes(method) ? id : undefined;
        const { signal } = stop;
        const call = {
            talk: this.#talk,
            signal,
            owner: page ?? id,
            page,
            isPress: method === "press",
            tidies: new Set(),
            offers: this.#offers,
        };
        return calls.run(call, async () => {
            try {
                return await this.#does(method, params, id, stop);
            } catch (error) {
                if (!signal.aborted && error?.name !== "AbortError") this.#notes(error);
                throw error;
            }
        });
    }

    /** Glint tells that a page has come into sight, or that the person doesn't see it any more. */
    told(method, { page, isInSight }) {
        if (method !== "sight") return;
        // The page can have yet to come: the plugin takes a while to load.
        if (isInSight) this.#unseen.delete(page);
        else this.#unseen.add(page);
    }

    /** Logs an `error`, unless that is the last one still, on its way through another function. */
    #notes(error) {
        if (error !== this.#logged) this.#log(error);
        this.#logged = error;
    }

    async #does(method, params, id, stop) {
        switch (method) {
            case "start":
                // Glint doesn't wait for this before it calls a command.
                this.#plugin = this.#starts(params);
                await this.#plugin;
                return;
            case "ping":
                return;
            case "command":
            case "preview":
            case "place":
                return this.#shows(await this.#function(`${method}s`, params.name), method, params, id, stop);
            case "found":
                return this.#shows(this.#foundBy(params), method, params, id, stop);
            case "press":
                return this.#pages.get(params.page)?.press(params, stop);
            case "tool":
                return this.#uses(params, stop);
            case "agents":
                return this.#hears(params, stop);
            case "closed":
                return this.#closes(params.page);
            case "columns":
                return this.#fills(params, stop.signal);
            case "marks":
                return this.#marks(params, stop.signal);
            case "thumbnail":
                return this.#pictures(params, stop.signal);
            case "search":
                return this.#finds(params, id, stop.signal);
            default:
                throw new TypeError(`Glint asks for "${method}", which isn't known here`);
        }
    }

    async #starts({ glint, calendar, hourCycle, ...others }) {
        const locale = localeOf({ region: others.region, calendar, hourCycle });
        Object.assign(app, others, { version: glint, locale });
        const { default: plugin } = await this.#load();
        if (Object(plugin) !== plugin) {
            throw new TypeError("The file that `main` names has no `export default plugin({ … })`");
        }
        return plugin;
    }

    /** The function that the plugin has by this `name` among its `kind` of them. */
    async #function(kind, name) {
        const { [kind]: functions } = await this.#plugin;
        if (!functions || !Object.hasOwn(functions, name)) {
            throw new TypeError(`The plugin has no function "${name}" among its \`${kind}\``);
        }
        return functions[name];
    }

    /**
     * Has the function `show` do what a command is for, show a file as a preview does, or a page of the plugin's own.
     */
    async #shows(show, method, { items = [] }, id, stop) {
        // The page can be closed by now: the plugin takes a while to load.
        stop.signal.throwIfAborted();
        const page = new Page(this.#talk, id, stop, this.#times, () => !this.#unseen.has(id));
        this.#pages.set(id, page);
        const chosen = items.map((item) => new Item(item));
        const close = () => page.closes();
        const own = { command: { items: chosen, close }, preview: { item: chosen[0] } }[method] ?? { close };
        const does = async () => {
            const shown = await show(Object.assign(page.context(), own));
            if (shown) page.show(shown);
        };
        try {
            await page.runs(does, stop.signal);
        } finally {
            page.settles();
        }
    }

    /**
     * Nobody has the page with this `number` any more. Glint waits until its functions have put right what they must.
     */
    async #closes(number) {
        const page = this.#pages.get(number);
        this.#pages.delete(number);
        this.#offers.delete(number);
        this.#unseen.delete(number);
        await page?.ends();
    }

    /** Has a tool that a page offers do what an agent wants. */
    async #uses(params, stop) {
        const page = this.#pages.get(params.page);
        if (!page) throw new Error("The page is closed");
        return page.tool(() => use(this.#offers.get(params.page), params, stop.signal), stop);
    }

    /** Tells a page which agents are `here` now. */
    async #hears({ page, here }, stop) {
        const offer = this.#offers.get(page);
        if (!offer) return;
        offer.here = here;
        if (offer.changes) await this.#pages.get(page)?.aside(() => offer.changes(here), stop);
    }

    /** What the columns with these `names` have for each of the `items`: a list for each item. */
    async #fills({ names, items }, signal) {
        const columns = await Promise.all(names.map((name) => this.#function("columns", name)));
        const answer = Array.from(items, () => []);
        const left = items.entries();
        const next = async () => {
            for (const [number, about] of left) {
                const item = new Item(about);
                for (const column of columns) {
                    signal.throwIfAborted();
                    answer[number].push(await this.#valueOf(column, item, signal));
                }
            }
        };
        await Promise.all(Array.from({ length: AT_ONCE }, next));
        return { answer };
    }

    /**
     * What an `item` has in a `column`. It is empty where the function fails or takes too long, and the log has why.
     */
    async #valueOf(column, item, signal) {
        const { promise: stopped, reject: stops } = Promise.withResolvers();
        const stop = new AbortController();
        const ends = (why) => {
            stop.abort(why);
            stops(stop.signal.reason);
        };
        const nobodyWaits = () => ends(signal.reason);
        const late = () => ends(new DOMException(`A column had nothing for "${item.path}" in time`, "TimeoutError"));
        const timer = setTimeout(late, this.#times.takes);
        signal.addEventListener("abort", nobodyWaits, { once: true });
        const does = async () => column(item, { signal: stop.signal });
        try {
            const value = calls.run({ ...calls.getStore(), signal: stop.signal }, does);
            return cell(await Promise.race([value, stopped])) ?? null;
        } catch (error) {
            signal.throwIfAborted();
            this.#notes(stop.signal.aborted ? stop.signal.reason : error);
            return null;
        } finally {
            clearTimeout(timer);
            signal.removeEventListener("abort", nobodyWaits);
        }
    }

    /** The marks of what is in a `folder`, by the names there. */
    async #marks({ name, folder }, signal) {
        const marks = await (await this.#function("marks", name))(new Item(folder), { signal });
        const written = (mark) => (typeof mark === "string" ? { text: mark } : mark);
        const each = Object.entries(marks ?? {}).filter(([, mark]) => mark);
        return { answer: Object.fromEntries(each.map(([item, mark]) => [item, written(mark)])) };
    }

    /** The picture that stands for an `item`, or nothing. */
    async #pictures({ name, item, size }, signal) {
        const picture = await (await this.#function("thumbnails", name))(new Item(item), { size, signal });
        if (!picture) return;
        const { picture: answer, bytes } = pictureOf(picture).packed();
        return { answer, bytes };
    }

    /** What the plugin finds for a `text`, as the call `id`. */
    async #finds({ name, text }, id, signal) {
        const found = (await (await this.#function("search", name))(text, { signal })) ?? [];
        const functions = found.map(({ run }) => run);
        if (functions.some(Boolean)) {
            this.#found.set(id, functions);
            if (this.#found.size > KEPT) this.#found.delete(this.#found.keys().next().value);
        }
        const written = ({ open, run, ...more }) => ({ ...more, open: open?.path ?? open, runs: run && true });
        return { answer: found.map(written) };
    }

    /** The function of what one of the last searches found in the place `at`. */
    #foundBy({ search, at }) {
        const found = this.#found.get(search)?.[at];
        if (typeof found !== "function") throw new TypeError("What was found there has no function `run`");
        return found;
    }
}

/** What a command shows, and what is called there. */
class Page {
    #talk;
    #id;
    /** Says whether the person sees it. */
    #isInSight;
    /** What stops each function that was called for this page. */
    #stops;
    /** What makes the page, once it shows something. */
    #view;
    /** The number of its state now, and the last ones there were, by their numbers. */
    #version = 0;
    #states = new Map();
    /** What the plugin said last that is in each field, and what it knows to be there, by the fields' ids. */
    #fields = new Map();
    /** The same of what is ticked in each table and among tiles, by how those rows look. */
    #lists = new Map();
    /** The ends of the functions that run. */
    #running = new Set();
    /** Is there once nothing runs any more that was called before, and the same of what agents have called. */
    #before = Promise.resolve();
    #tool = Promise.resolve();
    /**
     * When `progress` last let in what Glint has to say, and for how long a function calculates before it does again.
     */
    #rested = performance.now();
    #calculates;
    /** Has Glint draw the page, and how far the function is that runs. */
    #draws;
    #tells;
    #far;
    /** Whether the person is moving what is in a picture, and after how long without that they rest. */
    #isMoving = false;
    #rests;
    #timer;

    constructor(talk, id, stop, { stays, calculates, rests }, isInSight) {
        this.#talk = talk;
        this.#id = id;
        this.#isInSight = isInSight;
        this.#stops = [stop];
        this.#calculates = calculates;
        this.#rests = rests;
        this.#draws = new Paced(stays, () => this.#draw());
        this.#tells = new Paced(stays, () => this.#tell("progress", this.#far));
    }

    /** What every function gets that shows something. */
    context() {
        const [{ signal }] = this.#stops;
        const isInSight = this.#isInSight;
        return {
            signal,
            get isInSight() {
                return isInSight();
            },
            show: (view) => this.show(view),
            progress: (...far) => this.#progress(howFar(...far)),
            notify: (text) => this.#tell("notify", { text: String(text) }),
            open: (what, by) => this.#open(what?.path ?? what, by),
            reveal: (what) => this.#ask("reveal", { path: what?.path ?? what }),
            copy: (text) => this.#ask("copy", { text: String(text) }),
        };
    }

    /** Has Glint close it. */
    closes() {
        this.#tell("close");
    }

    /** Shows what `view` makes, or once more what the last one did. */
    show(view = this.#view) {
        calls.getStore()?.signal?.throwIfAborted();
        this.#view = view;
        this.#draws.asks();
    }

    /** A function has ended, and nobody waits for more of it. What it has done is to be seen, also when it failed. */
    settles() {
        this.#tells.drops();
        this.#draws.does();
    }

    /** Does what the person did on the page. One thing after another: a function never finds another one halfway. */
    async press({ press, version, ...filled }, stop) {
        const before = this.#before;
        const { promise, resolve } = Promise.withResolvers();
        this.#before = promise;
        this.#stops.push(stop);
        const isMove = filled.by !== undefined;
        if (isMove) clearTimeout(this.#timer);
        try {
            await before;
            this.#isMoving ||= isMove;
            // The page can have changed since. What counts is what the person saw.
            const state = this.#states.get(version) ?? this.#states.get(this.#version);
            await this.runs(() => this.#does(press, filled, state, stop.signal), stop.signal);
        } finally {
            try {
                this.settles();
                if (isMove) this.#rest();
            } finally {
                resolve();
            }
        }
    }

    /**
     * Has a tool do something for an agent, one after another. It doesn't wait for what the person has pressed: that can
     * be what waits for the agent.
     */
    async tool(does, stop) {
        const before = this.#tool;
        const { promise, resolve } = Promise.withResolvers();
        this.#tool = before.then(() => promise);
        const inTurn = async () => {
            await before;
            stop.signal.throwIfAborted();
            return does();
        };
        try {
            return await this.aside(inTurn, stop);
        } finally {
            resolve();
        }
    }

    /** Does something beside what the person has pressed, and shows what has come of it. */
    async aside(does, stop) {
        this.#stops.push(stop);
        try {
            return await this.runs(does, stop.signal);
        } finally {
            this.#draws.asks();
        }
    }

    /** Draws the page as it stays, once the person hasn't moved anything for a moment. */
    #rest() {
        const rests = () => {
            this.#isMoving = false;
            this.#draws.asks();
        };
        if (this.#rests) this.#timer = setTimeout(rests, this.#rests);
        else rests();
    }

    /** Calls what `does` something for the page, until that has ended or `signal` stops it. */
    async runs(does, signal) {
        const end = endOf(does(), signal);
        this.#running.add(end);
        try {
            return await end;
        } finally {
            this.#running.delete(end);
        }
    }

    /**
     * Tells the plugin what is `filled` in and ticked in this `state` of the page, and calls what was pressed there.
     */
    async #does(press, filled, state, signal) {
        const has = state.filled(filled, signal);
        for (const [id, held] of Object.entries(filled.fields)) {
            signal.throwIfAborted();
            await this.#changed(id, held, state, has);
        }
        for (const [id, numbers] of Object.entries(filled.picked)) {
            signal.throwIfAborted();
            await this.#ticked(id, numbers, state, has);
        }
        signal.throwIfAborted();
        await state.functions.get(press)?.(has, filled);
    }

    /** Nobody sees it any more. Done once its functions have ended. */
    async ends() {
        this.#view = undefined;
        clearTimeout(this.#timer);
        this.#draws.drops();
        this.#tells.drops();
        for (const stop of this.#stops) stop.abort();
        await Promise.allSettled(this.#running);
    }

    /**
     * Calls the function for a change of the field `id`, unless the plugin knows already that this is `held` there. What
     * the person left as it was in this `state` of the page is no change, whatever the plugin says there by now.
     */
    async #changed(id, held, state, has) {
        const field = this.#fields.get(id);
        const { says, change } = state.fields.get(id) ?? {};
        const isLeft = says === held && field?.says !== says;
        if (field && change && field.knows !== held && !isLeft) {
            await change(has.fields[id], has);
            field.knows = held;
        }
    }

    /**
     * Calls the function for other ticks in the list `id`, unless the plugin knows already that these rows have one, or
     * the person left them as they were.
     */
    async #ticked(id, numbers, state, has) {
        const list = this.#lists.get(id);
        const { says, change } = state.lists.get(id) ?? {};
        if (!list || !change) return;
        const [looks, said] = [state.looksOf(id, numbers), state.looksOf(id, says)];
        const isLeft = looks === said && list.says !== said;
        if (list.knows !== looks && !isLeft) {
            await change(state.rowsAt(id, numbers), has);
            list.knows = looks;
        }
    }

    /** Has Glint draw the page as it is now, if it isn't as it was. */
    #draw() {
        if (this.#view === undefined) return;
        const state = new Shown(this.#view, this.#isMoving);
        const goesOn = (known, says) => (known?.says === says ? known : { says, knows: says });
        const fields = [...state.fields].map(([id, { says }]) => [id, goesOn(this.#fields.get(id), says)]);
        this.#fields = new Map(fields);
        // Where only one can be ticked and the person has taken that away, the plugin can have it back.
        let isBack = false;
        const lists = [...state.lists].filter(([, { change }]) => change);
        this.#lists = new Map(
            lists.map(([id, { says, isOne }]) => {
                const [known, looks] = [this.#lists.get(id), state.looksOf(id, says)];
                const comesBack = isOne && looks !== "" && known?.knows === "";
                isBack ||= comesBack;
                return [id, goesOn(comesBack ? undefined : known, looks)];
            }),
        );
        const before = this.#states.get(this.#version);
        if (isBack || !state.isLike(before)) {
            before?.ages();
            this.#version += 1;
            this.#states.delete(this.#version - KEPT);
            const params = `{"page":${this.#id},"version":${this.#version},"shown":${state.json}}`;
            this.#talk.tell("show", params, ...state.pictures);
        }
        this.#states.set(this.#version, state);
    }

    /** Opens a file, a folder or a web address. */
    #open(what, { with: program, args } = {}) {
        if (/^https?:/i.test(what)) return this.#ask("visit", { address: new URL(what).href });
        return this.#ask("open", { path: what, with: program, args: args?.map(String) });
    }

    async #progress(far) {
        this.#far = far;
        this.#tells.asks();
        if (performance.now() - this.#rested >= this.#calculates) {
            await timers.setImmediate();
            this.#rested = performance.now();
        }
        calls.getStore()?.signal?.throwIfAborted();
    }

    #tell(method, params) {
        this.#talk.tell(method, { page: this.#id, ...params });
    }

    async #ask(method, params) {
        const signal = calls.getStore()?.signal;
        await this.#talk.ask(method, { page: this.#id, ...params }, { signal });
    }
}

/**
 * What is done whenever somebody asks for it, but not twice within `rests` milliseconds: then it is done once at their
 * end, for all that have asked.
 */
class Paced {
    #rests;
    #does;
    #done = -Infinity;
    #timer;

    constructor(rests, does) {
        this.#rests = rests;
        this.#does = does;
    }

    asks() {
        const left = this.#done + this.#rests - performance.now();
        if (left <= 0) this.does();
        else this.#timer ??= setTimeout(() => this.does(), left);
    }

    /** Does it now. */
    does() {
        this.drops();
        try {
            this.#does();
        } finally {
            this.#done = performance.now();
        }
    }

    /** Whoever has asked doesn't wait for it any more. */
    drops() {
        clearTimeout(this.#timer);
        this.#timer = undefined;
    }
}

/** The end of `work`, or a moment after `signal` is aborted: the plugin may wait there for what never comes. */
async function endOf(work, signal) {
    const { promise: late, reject } = Promise.withResolvers();
    const { tidies } = calls.getStore();
    const wait = (moment) => timers.setTimeout(moment, undefined, { ref: false });
    const stops = async () => {
        await wait(MOMENT);
        await Promise.race([Promise.allSettled(tidies), wait(TIDIES)]);
        reject(signal.reason);
    };
    signal.addEventListener("abort", stops, { once: true });
    try {
        return await Promise.race([work, late]);
    } finally {
        signal.removeEventListener("abort", stops);
    }
}
