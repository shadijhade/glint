// The person's own agents in a test: a function stands in for each of those on the PC, and the test itself for those that
// the person has connected. All of them have the tools of a page, and nothing else.

import { Refused } from "../talk.js";

/** What an agent has to run that the person connects. */
const DOOR = { command: "C:\\Program Files\\Glint\\Glint.exe", args: ["agent", "the-plugin"] };

/** How many are at work at once. */
const MOST_AT_WORK = 4;

/** What becomes of what one does that was stopped. */
const stopped = () => new DOMException("The agent was stopped", "AbortError");

export class Agents {
    /** What the plugin has asked them for. */
    asked = [];
    #agents;
    #may;
    /** Gives the conversation with the plugin, and the open page that has a number. */
    #talk;
    #pageAt;
    /** The ids of those on the PC, the one that was asked last first. */
    #ids;
    /** The names of those that the person has connected. */
    #connected = new Set();
    /**
     * What each page offers, by the pages' numbers, and who is here as far as the page knows. The last one has the tools
     * for those that the person has connected.
     */
    #offers = new Map();
    /** Those at work, by their numbers. */
    #works = new Map();
    #last = 0;

    constructor(agents, may, talk, pageAt) {
        this.#agents = agents;
        this.#may = may;
        this.#talk = talk;
        this.#pageAt = pageAt;
        this.#ids = Object.keys(agents);
    }

    get tools() {
        const { tools = [] } = [...this.#offers.values()].at(-1) ?? {};
        return Object.fromEntries(tools.map(({ name, ...about }) => [name, about]));
    }

    async call(tool, input = {}, { agent = "An agent" } = {}) {
        const page = [...this.#offers.keys()].at(-1);
        if (page === undefined) throw new Error("No page that is open offers anything to agents");
        // It comes first, and doesn't wait for what the page does about that.
        const [, answer] = await Promise.all([this.comes(agent), this.#uses(page, tool, input, agent)]);
        return answer;
    }

    async comes(agent) {
        this.#connected.add(agent);
        await this.#tells();
    }

    async goes(agent) {
        this.#connected.delete(agent);
        await this.#tells();
    }

    offer({ page, tools }) {
        this.#checks();
        // It is the last one now, wherever it was before.
        this.#offers.delete(page);
        const offer = { tools, here: [] };
        this.#offers.set(page, offer);
        offer.here = this.#hereFor(page);
        this.#tells().catch(() => {});
        return { answer: { ...DOOR, here: offer.here } };
    }

    found() {
        this.#checks();
        return { answer: this.#ids.map((id) => ({ id, name: this.#agents[id].name })) };
    }

    ask({ page, agent, wish, goesOn }, _, acts) {
        this.#checks();
        if (!this.#offers.has(page)) throw new TypeError("a page has to offer something before it asks an agent");
        const press = acts(true);
        if (!Object.hasOwn(this.#agents, agent)) throw new TypeError(`no agent on this PC has the id "${agent}"`);
        if (this.#works.size >= MOST_AT_WORK) throw new TypeError(`over ${MOST_AT_WORK} of these at once: an agent`);
        this.#ids = [agent, ...this.#ids.filter((id) => id !== agent)];
        this.asked.push({ agent, wish, goesOn });
        const { name, does } = this.#agents[agent];
        const number = (this.#last += 1);
        const work = new Work(page, press, name);
        this.#works.set(number, work);
        const call = async (tool, input = {}) => {
            work.says({ does: tool, input });
            return this.#uses(page, tool, input, name, work);
        };
        const tells = () => this.#tells().catch(() => {});
        tells();
        const runs = work.runs(() => does(wish, { call, goesOn }), goesOn ?? `conversation-${number}`);
        this.#pageAt(page)?.beside(runs.then(tells));
        return { answer: number };
    }

    async read({ work: number }) {
        const work = this.#works.get(number);
        if (!work) throw stopped();
        let answer;
        try {
            answer = await work.next();
        } finally {
            if (!answer || answer.end) this.#works.delete(number);
        }
        return { answer };
    }

    stop({ work: number }) {
        const work = this.#works.get(number);
        this.#works.delete(number);
        for (const id of work?.stops() ?? []) this.#talk().tell("cancel", { id });
    }

    /** The function of the call `press` has failed, and those end that it has asked. */
    fails(press) {
        for (const [number, work] of this.#works) if (work.press === press) this.stop({ work: number });
    }

    /** The page is closed, and all that goes on for it ends. */
    closes(page) {
        for (const [number, work] of this.#works) if (work.page === page) this.stop({ work: number });
        if (this.#offers.delete(page)) this.#tells().catch(() => {});
    }

    /** Has a tool of the `page` do something for the `agent`, which is at this `work` if the plugin has asked it. */
    async #uses(page, name, input, agent, work) {
        const talk = this.#talk();
        const id = talk.number();
        work?.calls.add(id);
        try {
            const { answer, bytes } = await talk.ask("tool", { page, name, input, agent }, { id });
            const { text, pictures, fails } = answer;
            if (fails) throw new Error(text);
            return { text, pictures: pictures.map(([, at, length]) => bytes.slice(at, at + length)) };
        } finally {
            work?.calls.delete(id);
        }
    }

    /** The names of those that work with what the `page` offers. */
    #hereFor(page) {
        const isLast = page === [...this.#offers.keys()].at(-1);
        const working = [...this.#works.values()].filter((work) => work.page === page && !work.isOver);
        return [...new Set([...(isLast ? this.#connected : []), ...working.map(({ name }) => name)])];
    }

    /** Tells the pages who is here, where that has changed. */
    async #tells() {
        const each = [...this.#offers].map(async ([page, offer]) => {
            const here = this.#hereFor(page);
            if (JSON.stringify(here) === JSON.stringify(offer.here)) return;
            offer.here = here;
            await this.#talk().ask("agents", { page, here });
        });
        await Promise.all(each);
    }

    #checks() {
        if (!this.#may.some(({ agents }) => agents)) {
            throw new Refused('nothing in "may" lets the plugin have to do with the `agents` of the person');
        }
    }
}

/** An agent at work, and what it says and does until the plugin hears it. */
class Work {
    isOver = false;
    /** The numbers of the calls of tools that it waits for. */
    calls = new Set();
    #said = [];
    /** What it says when it has said all, if it says no more. */
    #lastly = "";
    /** What it ends with, or why it fails. */
    #end = null;
    /** Whom to tell of news, and of its stop. */
    #hears = () => {};
    #stopped = Promise.withResolvers();

    /** One with this `name`, which the function of the call `press` has asked for the `page`. */
    constructor(page, press, name) {
        this.page = page;
        this.press = press;
        this.name = name;
    }

    /** Has the function run that stands in for the agent, in the conversation with this `id`. */
    async runs(does, id) {
        try {
            const text = await Promise.race([this.#follows(does), this.#stopped.promise]);
            this.#end = { id, text: text ?? this.#lastly };
        } catch (error) {
            this.#end = { error };
        }
        this.isOver = true;
        this.#hears();
    }

    /** Hears what the function `does` say, and gives what it returns. */
    async #follows(does) {
        const says = await does();
        if (typeof says?.next !== "function") return says;
        while (true) {
            const { value, done } = await says.next();
            if (done) return value;
            this.#lastly = value.says ?? this.#lastly;
            this.says(value);
        }
    }

    says(said) {
        // It was stopped, whatever its function goes on to do.
        if (this.isOver) throw stopped();
        this.#said.push(said);
        this.#hears();
    }

    /** Stops it, and gives the numbers of the calls that nobody waits for any more. */
    stops() {
        this.isOver = true;
        this.#stopped.reject(stopped());
        return this.calls;
    }

    /** What is new since the last time. The end comes with the last of it, and why it failed after that. */
    async next() {
        while (!this.#said.length && !this.#end) await new Promise((hears) => (this.#hears = hears));
        const said = this.#said.splice(0);
        if (!this.#end?.error) return { said, end: this.#end };
        if (said.length) return { said, end: null };
        throw this.#end.error;
    }
}
