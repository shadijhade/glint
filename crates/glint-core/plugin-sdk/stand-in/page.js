// The page of a command, a preview or a place in a test, and the person in front of it.

import { isSign, perhaps } from "../check/signs.js";
import { Refused } from "../talk.js";
import { List } from "./list.js";

/** How often one function can open something, copy it or ask the person. */
const MOST_ACTS = 10;

/** What Glint presses when the person has filled in or ticked something. */
const CHANGE = "change";

/** What stands for the presses that there are none of: a tile or a picture is moved, or another look is there. */
const MOVE = "move";
const LOOK = "look";

/** What none of the person's presses is. */
const IN_PASSING = new Set([CHANGE, MOVE, LOOK]);

/** Waits until all has come that is on its way. It takes no timer, as a test can have those in its own hands. */
function settled() {
    return new Promise((ends) => {
        const { port1, port2 } = new MessageChannel();
        port1.onmessage = () => {
            port1.close();
            port2.close();
            ends();
        };
        port2.postMessage(null);
    });
}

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
    /** What to do when one of its functions has failed. It gets the number of the call. */
    #fails;
    #version;
    /** What the page began with: "command", or what else plugin.json has. */
    #kind;
    /** The calls that haven't ended yet, by their numbers, with what was pressed. The page's own function has none. */
    #running = new Map();
    /** How many agents are at work beside these. */
    #beside = 0;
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
    /** The numbers of the calls that tell of what the person has changed last in each field and list, by their ids. */
    #changed = new Map();
    /** Its tables and tiles, by their ids. */
    #lists = new Map();
    /** The name of a sign that it has shown and that no sign has. */
    #unknown;
    #isInSight = true;

    constructor(talk, number, { gives, closes, fails }) {
        this.#talk = talk;
        this.#number = number;
        this.#gives = gives;
        this.#closes = closes;
        this.#fails = fails;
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

    /**
     * The plugin does something in the window, or asks the person. It is let only for what somebody waits for. What
     * costs the person something (`isCostly`) is let only for what they have pressed. Gives the number of that call.
     */
    acts(isCostly = false) {
        const pressed = [...this.#running].filter(([, press]) => press && !(isCostly && IN_PASSING.has(press)));
        const isShowing = this.#running.size > 0 && this.#kind !== "preview" && !isCostly;
        this.#acts += 1;
        if ((!pressed.length && !isShowing) || this.#acts > MOST_ACTS) {
            const what = isCostly
                ? "after a press on a button"
                : "that somebody waits for, as after a press on a button";
            throw new Refused(`that is for a function ${what}, and ${MOST_ACTS} times at most`);
        }
        return pressed.at(-1)?.[0];
    }

    /** An agent is at work for the page until `work` is done. */
    async beside(work) {
        this.#beside += 1;
        try {
            await work;
        } finally {
            this.#beside -= 1;
            this.#changes();
        }
    }

    get isInSight() {
        return this.#isInSight;
    }

    set isInSight(isInSight) {
        this.#isInSight = isInSight;
        this.#talk.tell("sight", { page: this.#number, isInSight });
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
        if (field.change) await this.#change(field.id, field.change);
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

    menu(row) {
        return this.#first("menu").menu(row);
    }

    async choose(label, row) {
        await this.#first("menu").choose(label, row);
    }

    async order(...tiles) {
        await this.#first("order").order(...tiles);
    }

    async drag(across, down = 0) {
        await this.#moved("drag", [across, down]);
    }

    async pan(across, down = 0) {
        await this.#moved("pan", [across, down]);
    }

    async zoom(times, { across = 0.5, down = 0.5 } = {}) {
        await this.#moved("zoom", { times, across, down });
    }

    async move(handle, across, down) {
        await this.#moved("move", { handle, across, down });
    }

    async draw(line, { begins = true, ends = true } = {}) {
        await this.#moved("draw", { line, begins, ends });
    }

    async turn(handle, across, down) {
        await this.#onWheel("move", { handle, across, down });
    }

    async relight(light) {
        await this.#onWheel("relight", light);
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
        for (const { changed } of this.#each()) if (changed) await this.#press(changed, {}, LOOK);
    }

    async until(is) {
        while (!is(this)) {
            if (!this.#running.size && !this.#beside) {
                // The plugin may have heard only now that an agent has ended, and has yet to show what comes of it.
                await settled();
                if (is(this)) return;
                if (this.#running.size || this.#beside) continue;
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
        // The person stops what they pressed, if that runs, or else what runs for something that they changed, or the
        // function that shows the page.
        const all = [...this.#running];
        const last = all.findLast(([, press]) => press && !IN_PASSING.has(press)) ?? all.at(-1);
        if (last) this.#talk.tell("cancel", { id: last[0] });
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
        this.#unknown ??= this.#signs().find((name) => !isSign(name));
        const untold = this.#untold();
        const fields = this.#fields();
        for (const { id, value, of } of fields) {
            const isLate = untold.has(id);
            const isThere = this.#held.has(id) && (!of || of.some((choice) => choice.value === this.#held.get(id)));
            if (!isThere || (!isLate && this.#said.get(id) !== value)) this.#held.set(id, value);
            if (!isLate) this.#said.set(id, value);
        }
        const lists = this.#each().flatMap(({ id, table, tiles }) => (table || tiles ? [[id, table ?? tiles]] : []));
        this.#lists = new Map(
            lists.map(([id, about]) => {
                const press = (does, ...more) =>
                    does === CHANGE ? this.#change(id, does) : this.#press(does, ...more);
                const list = this.#lists.get(id) ?? new List(id, press);
                list.takes(about, untold.has(id));
                return [id, list];
            }),
        );
    }

    async #press(press, more, isFor = press, number = this.#talk.number()) {
        if (!this.isOpen) throw new Error("The page is closed");
        this.#acts = 0;
        const about = { page: this.#number, version: this.#version, press, ...more };
        await this.#ask("press", { ...about, fields: this.fields, picked: this.ticked }, number, isFor);
    }

    /** The person has changed what is in a field, or what is ticked in a list. */
    async #change(id, change) {
        const number = this.#talk.number();
        this.#changed.set(id, number);
        await this.#press(change, {}, change, number);
    }

    /**
     * The ids of the fields and lists that the person has changed without the plugin having heard of it: it hears of one
     * thing after another. What it says of those is too old.
     */
    #untold() {
        const presses = [...this.#running].filter(([, press]) => press);
        const waiting = new Set(presses.slice(1).map(([number]) => number));
        return new Set([...this.#changed].filter(([, number]) => waiting.has(number)).map(([id]) => id));
    }

    async #ask(method, params, id, press) {
        this.#running.set(id, press);
        try {
            await this.#talk.ask(method, params, { id });
            // Glint shows none then, or a common one, and nobody would notice.
            if (this.#unknown !== undefined) {
                const what = `no sign "${this.#unknown}" at https://lucide.dev/icons`;
                throw new Error(`There is ${what}${perhaps(this.#unknown)}`);
            }
        } catch (error) {
            this.#fails(id);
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
        if (!list) throw new Error(`There is nothing ${what === "menu" ? "with a menu" : `to ${what}`} on the page`);
        return list;
    }

    /** The person moves what is in the first picture with which they can do this. */
    async #moved(what, by) {
        const picture = this.#each().find(({ picture }) => picture?.[what]);
        if (!picture) throw new Error(`There is no picture to ${what} on the page`);
        await this.#press(picture.picture[what], { by }, MOVE);
    }

    /** The person moves what is on the first wheel of colors with which they can do this. */
    async #onWheel(what, by) {
        const wheel = this.#each().find(({ surface }) => surface?.[what]);
        if (!wheel) throw new Error(`There is no wheel to ${what} on the page`);
        await this.#press(wheel.surface[what], { by }, MOVE);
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

    /** The names of the signs on it, and of those in the menus of its rows. */
    #signs() {
        const lists = this.#each().flatMap(({ table, tiles }) => table ?? tiles ?? []);
        const entries = lists.flatMap(({ menu }) => menu ?? []);
        const tabs = this.#each().flatMap(({ tabs }) => tabs?.each ?? []);
        return [...this.#buttons(), ...tabs, ...entries].flatMap(({ icon }) => icon ?? []);
    }
}

function named(names) {
    return [...names].join(", ") || "there is none";
}
