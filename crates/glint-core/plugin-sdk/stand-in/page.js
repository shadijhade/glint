// The page of a command, a preview or a place in a test, and the person in front of it.

import { Refused } from "../talk.js";
import { List } from "./list.js";

/** How often one function can open something, copy it or ask the person. */
const MOST_ACTS = 10;

/** What Glint presses when the person has filled in or ticked something. */
const CHANGE = "change";

export class Page {
    title;
    blocks = [];
    pictures = new Uint8Array();
    progress = [];
    notices = [];
    isOpen = true;
    done;
    #talk;
    #number;
    /** Hands files to the plugin that are dropped on the page. */
    #gives;
    /** What to do once the page is closed, and the end of that. */
    #closes;
    #closed;
    #version;
    /** What the page began with: "command", or what else plugin.json has. */
    #kind;
    /** The calls that haven't ended yet, by their numbers, with what was pressed. The page's own function has none. */
    #running = new Map();
    /** How often the plugin has done something in the window since the last press. */
    #acts = 0;
    /** What went wrong last. */
    #failure;
    /** Whether the person stops what runs, when it is so far. */
    #stopsAt;
    /** Whom to tell that something has changed. */
    #waiting = [];
    /** What is in the fields, and what the plugin said last that is there, by the fields' ids. */
    #held = new Map();
    #said = new Map();
    /** Its tables and tiles, by their ids. */
    #lists = new Map();

    constructor(talk, number, gives, closes) {
        this.#talk = talk;
        this.#number = number;
        this.#gives = gives;
        this.#closes = closes;
    }

    /** Calls the function that shows the page: `about` says which. */
    begins(kind, about) {
        this.#kind = kind;
        this.done = this.#begins(about);
        // Who closes the page needn't wait for this.
        this.done.catch(() => {});
    }

    async #begins(about) {
        try {
            await this.#ask(this.#kind, about, this.#number);
        } finally {
            // There is nothing to look at.
            if (this.#version === undefined) await this.close();
        }
    }

    /** Takes what the plugin tells of the page. */
    hears(method, params, bytes) {
        if (method === "show") this.#shows(params, bytes);
        else if (method === "progress") this.#goes(params);
        else if (method === "notify") this.notices.push(params.text);
        else if (method === "close") this.close();
        else throw new TypeError(`There is no "${method}" in a test`);
        this.#changes();
    }

    /** The function that runs is so `far`. */
    #goes(far) {
        this.progress.push(far);
        if (!this.#stopsAt?.(far)) return;
        this.#stopsAt = undefined;
        this.stop();
    }

    /** The plugin does something in the window, or asks the person. It is let only for what somebody waits for. */
    acts() {
        const isPressed = [...this.#running.values()].some(Boolean);
        const isAwaited = isPressed || (this.#running.size > 0 && this.#kind !== "preview");
        this.#acts += 1;
        if (!isAwaited || this.#acts > MOST_ACTS) {
            throw new Refused(
                `that is for a function that somebody waits for, as after a press on a button, and ${MOST_ACTS} times at most`,
            );
        }
    }

    get texts() {
        return this.#each().flatMap(({ text, note }) => text ?? note ?? []);
    }

    get facts() {
        return Object.fromEntries(this.#each().flatMap(({ facts }) => facts ?? []));
    }

    get rows() {
        return this.#lists.values().find((list) => list.isTable)?.rows ?? [];
    }

    get tiles() {
        return this.#lists.values().find((list) => !list.isTable)?.tiles ?? [];
    }

    get ticked() {
        return Object.fromEntries(this.#lists.entries().map(([id, { ticked }]) => [id, ticked]));
    }

    get fields() {
        return Object.fromEntries(this.#fields().map(({ id }) => [id, this.#held.get(id)]));
    }

    get buttons() {
        return this.#buttons().map(({ label }) => label);
    }

    get tabs() {
        return this.#each().flatMap(({ tabs }) => tabs?.each.map(({ label }) => label) ?? []);
    }

    get openTab() {
        const { tabs } = this.#each().find(({ tabs }) => tabs) ?? {};
        return tabs?.each[tabs.open].label;
    }

    list(id) {
        const list = this.#lists.get(id);
        if (!list) throw new Error(`No table and no tiles have the id "${id}": ${named(this.#lists.keys())}`);
        return list;
    }

    async press(label) {
        const button = this.#buttons().find((button) => button.label === label);
        if (!button) throw new Error(`No button says "${label}": ${named(this.buttons)}`);
        if (button.off) throw new Error(`The button "${label}" can't be pressed now`);
        if (button.press) await this.#press(button.press);
        if (button.closes || !button.press) await this.close();
    }

    async tab(label) {
        const found = this.#each().find(({ tabs }) => tabs?.each.some((tab) => tab.label === label));
        if (!found) throw new Error(`No tab is called "${label}": ${named(this.tabs)}`);
        const { each, change } = found.tabs;
        await this.#press(change, { row: each.findIndex((tab) => tab.label === label) });
    }

    async fill(label, value) {
        const field = this.#fields().find((field) => field.label === label || field.id === label);
        if (!field) throw new Error(`No field is called "${label}": ${named(Object.keys(this.fields))}`);
        if (field.off) throw new Error(`The field "${label}" can't be changed now`);
        const chosen = field.of?.find((choice) => choice.value === String(value) || choice.label === value);
        if (field.of && !chosen) throw new Error(`"${value}" is none of the choices of "${label}"`);
        const { min = -Infinity, max = Infinity } = field;
        const held = typeof value === "number" ? Math.min(Math.max(value, min), max) : value;
        this.#held.set(field.id, chosen ? chosen.value : held);
        if (field.change) await this.#press(field.change);
    }

    async tick(...rows) {
        await this.#first("pick").tick(...rows);
    }

    async untick(...rows) {
        await this.#first("pick").untick(...rows);
    }

    async open(row) {
        await this.#first("open").open(row);
    }

    async order(...tiles) {
        await this.#first("order").order(...tiles);
    }

    async drag(across, down = 0) {
        await this.#press(this.#moves("drag"), { by: [across, down] });
    }

    async pan(across, down = 0) {
        await this.#press(this.#moves("pan"), { by: [across, down] });
    }

    async zoom(times, { across = 0.5, down = 0.5 } = {}) {
        await this.#press(this.#moves("zoom"), { by: { times, across, down } });
    }

    async move(handle, across, down) {
        await this.#press(this.#moves("move"), { by: { handle, across, down } });
    }

    async draw(line, { begins = true, ends = true } = {}) {
        await this.#press(this.#moves("draw"), { by: { line, begins, ends } });
    }

    async drop(...paths) {
        const each = this.#each().flatMap(({ dropped }) => dropped ?? []);
        const isOf = (path, types) => types.some((type) => path.toLowerCase().endsWith(`.${type.toLowerCase()}`));
        for (const { types, press } of each) {
            const taken = types?.length ? paths.filter((path) => isOf(path, types)) : paths;
            if (taken.length) return await this.#press(press, { items: this.#gives(taken) });
        }
        throw new Error(`Nothing on the page takes ${paths.join(", ")}`);
    }

    /** Another look is there that the plugin didn't put on. */
    async looksChange() {
        for (const { changed } of this.#each()) if (changed) await this.#press(changed);
    }

    async until(is) {
        while (!is(this)) {
            if (!this.#running.size) {
                throw this.#failure ?? new Error("That won't come any more: no function of the page runs");
            }
            await new Promise((hears) => this.#waiting.push(hears));
        }
    }

    stop(at) {
        if (at) {
            this.#stopsAt = at;
            return;
        }
        // The person stops what they pressed, if that runs, or else the function that shows the page.
        const number = [...this.#running.keys()].at(-1);
        if (number !== undefined) this.#talk.tell("cancel", { id: number });
    }

    async close() {
        if (this.isOpen) {
            this.isOpen = false;
            for (const id of this.#running.keys()) this.#talk.tell("cancel", { id });
            this.#closed = this.#talk.ask("closed", { page: this.#number }).finally(this.#closes);
            this.#changes();
        }
        await this.#closed;
    }

    #shows({ version, shown }, bytes) {
        this.#version = version;
        this.title = shown.title;
        this.blocks = shown.blocks;
        this.pictures = bytes;
        // While the person has changed more than what is told just now, the plugin doesn't know what is there.
        const isLate = [...this.#running.values()].filter((press) => press === CHANGE).length > 1;
        const fields = this.#fields();
        for (const { id, value, of } of fields) {
            const isThere = this.#held.has(id) && (!of || of.some((choice) => choice.value === this.#held.get(id)));
            if (!isThere || (!isLate && this.#said.get(id) !== value)) this.#held.set(id, value);
            if (!isLate) this.#said.set(id, value);
        }
        const lists = this.#each().flatMap(({ id, table, tiles }) => (table || tiles ? [[id, table ?? tiles]] : []));
        this.#lists = new Map(
            lists.map(([id, about]) => {
                const list = this.#lists.get(id) ?? new List(id, (...what) => this.#press(...what));
                list.takes(about, isLate);
                return [id, list];
            }),
        );
    }

    async #press(press, more) {
        if (!this.isOpen) throw new Error("The page is closed");
        this.#acts = 0;
        const about = { page: this.#number, version: this.#version, press, ...more };
        await this.#ask("press", { ...about, fields: this.fields, picked: this.ticked }, this.#talk.number(), press);
    }

    async #ask(method, params, id, press) {
        this.#running.set(id, press);
        try {
            await this.#talk.ask(method, params, { id });
        } catch (error) {
            // It was stopped, and whoever did that knows it.
            if (error.name === "AbortError") return;
            this.#failure = error;
            throw error;
        } finally {
            this.#running.delete(id);
            this.#changes();
        }
    }

    /** Lets those look again who wait for something. */
    #changes() {
        for (const hears of this.#waiting.splice(0)) hears();
    }

    /** The first list with which the person can do this. */
    #first(what) {
        const list = this.#lists.values().find((list) => list.can(what));
        if (!list) throw new Error(`There is nothing to ${what} on the page`);
        return list;
    }

    /** What the first picture calls with which the person can do this. */
    #moves(what) {
        const picture = this.#each().find(({ picture }) => picture?.[what]);
        if (!picture) throw new Error(`There is no picture to ${what} on the page`);
        return picture.picture[what];
    }

    /** Its blocks, those in columns too. */
    #each(blocks = this.blocks) {
        return blocks.flatMap((block) => [block, ...(block.columns ?? []).flatMap((column) => this.#each(column))]);
    }

    #fields() {
        return this.#each().flatMap(({ form }) => form ?? []);
    }

    #buttons() {
        return this.#each().flatMap(({ buttons }) => buttons ?? []);
    }
}

function named(names) {
    return [...names].join(", ") || "there is none";
}
