// The person in a test: what they pick, what they agree to, and what a plugin opens and copies for them.

import { Refused } from "../talk.js";

/** What a plugin keeps: `store.get` and `store.set`, and the same of `secret`. */
export class Kept {
    values;

    constructor(values) {
        this.values = new Map(Object.entries(values));
    }

    get({ key }) {
        return { answer: this.values.get(key) };
    }

    set({ key, value }) {
        if (value === null) this.values.delete(key);
        else this.values.set(key, value);
    }
}

/** What the person picks for the plugin: `folders.pick` and so on, or `files.pick`. */
export class Picks {
    #files;
    #isFolder;
    /** The paths of what they pick next. */
    #next;

    constructor(files, isFolder, next) {
        this.#files = files;
        this.#isFolder = isFolder;
        this.#next = next;
    }

    pick(_, __, acts) {
        if (!this.#files.takesPicks) throw new Refused('nothing in "may" is about what is "picked"');
        acts();
        const what = this.#isFolder ? "folder" : "file";
        if (!this.#next.length) throw new Error(`The plugin asks for a ${what}, and the test has none in \`picks\``);
        const path = this.#next.shift();
        const item = path && this.#files.pick(path);
        if (item && item.isFolder !== this.#isFolder) throw new Error(`The plugin asks for a ${what}: ${path} is none`);
        return { answer: item };
    }

    all() {
        return { answer: this.#files.picked().filter(({ isFolder }) => isFolder === this.#isFolder) };
    }

    forget({ path }) {
        this.#files.unpick(path);
    }
}

/** The servers that the person lets the plugin reach: `servers.add` and so on. */
export class Servers {
    /** Their addresses. It is the same list for as long as the test runs. */
    list;
    #may;
    #agrees;

    constructor(servers, may, agrees) {
        this.list = servers.map((address) => new URL(address).origin);
        this.#may = may;
        this.#agrees = agrees;
    }

    add({ address }, _, acts) {
        if (!this.#may.some(({ reach }) => [reach].flat().includes("added"))) {
            throw new Refused('nothing in "may" is about "added" servers');
        }
        if (this.list.includes(address)) return { answer: true };
        acts();
        const isAgreed = Boolean(this.#agrees({ server: address }));
        if (isAgreed) this.list.push(address);
        return { answer: isAgreed };
    }

    all() {
        return { answer: this.list };
    }

    forget({ address }) {
        const at = this.list.indexOf(address);
        if (at >= 0) this.list.splice(at, 1);
    }
}

/** What a plugin does for the person: `open`, `reveal`, `visit`, `copy`, `plan` and `renew`. */
export class Person {
    opened = [];
    revealed = [];
    copied = [];
    plans = [];
    renewals = 0;
    #files;
    #programs;
    #net;
    #may;
    #agrees;

    constructor(files, programs, net, may, agrees) {
        this.#files = files;
        this.#programs = programs;
        this.#net = net;
        this.#may = may;
        this.#agrees = agrees;
    }

    async open({ path, with: program, args = [] }, _, acts) {
        const does = program && this.#programs.named(program);
        const found = does ? this.#files.toShow(path) : this.#files.toOpen(path);
        acts();
        this.opened.push(found.path);
        if (does) await does([...args, found.path], {});
    }

    reveal({ path }, _, acts) {
        const found = this.#files.toShow(path);
        acts();
        this.revealed.push(found.path);
    }

    visit({ address }, _, acts) {
        acts();
        // The person sees where any other leads before it is opened.
        if (this.#net.lets(address) || this.#agrees({ address })) this.opened.push(address);
    }

    copy({ text }, _, acts) {
        acts();
        this.copied.push(text);
    }

    plan({ title, steps }, _, acts) {
        if (!this.#may.some(({ plan }) => plan)) {
            throw new Refused(`${title}: nothing in "may" lets the plugin have a \`plan\``);
        }
        const planned = this.#files.planned(steps);
        acts();
        this.plans.push({ title, steps });
        const agreed = this.#agrees({ title, steps });
        const numbers = Array.isArray(agreed) ? agreed : agreed ? [...steps.keys()] : [];
        planned(numbers);
        return { answer: numbers };
    }

    renew(_, __, acts) {
        acts();
        this.renewals += 1;
    }
}
