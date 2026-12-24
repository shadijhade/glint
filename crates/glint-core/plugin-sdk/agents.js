// The person's own agents: what a page has for them to work with, and what one of them does when it is asked.

import { bytesOf, together } from "./bytes.js";
import { ask, calls, evenSo } from "./now.js";
import { page } from "./person.js";
import { checkSchema, wrongIn } from "./schema.js";

/** The most tools that a page offers, and the most bytes of all that agents read of them. Glint takes no more. */
const MOST_TOOLS = 32;
const MOST_TEXT = 100 << 10;

/** The most bytes of the text in an answer. Of a longer one an agent gets only a part. */
const MOST_ANSWER = 60_000;

/** The most bytes of the pictures in an answer. In base64 and with the text they fit into one line for the agent. */
const MOST_PICTURES = 5 << 20;

/** What a tool can be called. */
const NAME = /^[a-z0-9_]{1,48}$/;

/** What something can be called that a tool takes. */
const KEY = /^[\w.-]{1,64}$/;

/** The kinds of pictures that agents look at, with what the bytes of each begin with. */
export const PICTURES = {
    "image/png": /^\x89PNG/,
    "image/jpeg": /^\xff\xd8\xff/,
    "image/webp": /^RIFF.{4}WEBP/s,
};

export const agents = {
    async offer({ about, tools, changes }) {
        const number = page();
        const written = tools.map(writtenOf);
        checkOffer(about, written);
        const { offers, signal } = calls.getStore();
        // Glint wouldn't hear of what a function offers that was stopped, and agents go on with what there was before.
        signal?.throwIfAborted();
        const isFirst = !offers.has(number);
        // It is here before Glint has it, as an agent may call a tool at once.
        const offer = { tools: new Map(tools.map((tool) => [tool.name, tool])), changes, here: undefined };
        offers.set(number, offer);
        const { answer } = await ask("agents.offer", { page: number, about, tools: written });
        // Another agent may have come or gone since, and `changes` was told of that. What it was told since a second offer
        // can be older than the answer, as it was for the first one.
        return { ...answer, here: (isFirst && offer.here) || answer.here };
    },
    async found() {
        const { answer } = await ask("agents.found");
        return answer;
    },
    ask: (agent, wish, { goesOn } = {}) => new Asked(agent, String(wish), goesOn),
};

/** A tool as Glint gets it: all but its function. */
function writtenOf({ name, about, takes, reads, does }) {
    if (typeof name !== "string" || !NAME.test(name)) {
        throw new TypeError(`A tool can't be called "${name}": it has up to 48 small letters, digits and _`);
    }
    if (typeof about !== "string" || !about.trim()) throw new TypeError(`The tool "${name}" doesn't say what it does`);
    if (typeof does !== "function") throw new TypeError(`The tool "${name}" has no function \`does\``);
    if (takes) {
        const at = `${name}.takes`;
        checkSchema(takes, at);
        // Some agents take no tool at all when one of them has a choice there.
        const other = ["anyOf", "oneOf", "allOf", "$ref", "enum"].find((key) => key in takes);
        if (takes.type !== "object" || other) {
            throw new TypeError(
                `${at}: it has to be { type: "object", properties: { … } }${other ? `, without ${other}` : ""}`,
            );
        }
        // Nor one with something else in the name of what it takes, and nobody is told of that.
        const odd = Object.keys(takes.properties ?? {}).find((key) => !KEY.test(key));
        if (odd !== undefined) {
            throw new TypeError(
                `${at}: "${odd}" can't be a name there: it has up to 64 letters of a to z, digits, _, . and -`,
            );
        }
    }
    return { name, about, takes, reads: Boolean(reads) };
}

function checkOffer(about, tools) {
    if (typeof about !== "string")
        throw new TypeError("An offer needs an `about`, which tells agents what the page is for");
    if (!tools.length || tools.length > MOST_TOOLS) {
        throw new RangeError(`A page offers 1 to ${MOST_TOOLS} tools, and not ${tools.length}`);
    }
    const names = tools.map(({ name }) => name);
    const twice = names.find((name, at) => names.indexOf(name) !== at);
    if (twice) throw new TypeError(`Two tools are called "${twice}"`);
    const { length } = bytesOf(JSON.stringify([about, tools]));
    if (length > MOST_TEXT) {
        throw new RangeError(`${length} bytes of what agents read about the tools: there can be ${MOST_TEXT}`);
    }
}

/**
 * Has a tool that is `offered` do what an `agent` calls it for, and gives what Glint tells the agent. What the agent did
 * wrong is no error of the plugin, so that is an answer too.
 */
export async function use(offered, { name, input, agent }, signal) {
    const tool = offered?.tools.get(name);
    const wrong = tool ? wrongIn(tool.takes ?? {}, input) : `There is no tool "${name}" now`;
    if (wrong) return { answer: { text: wrong, pictures: [], fails: true } };
    const given = await tool.does(input, { agent, signal });
    const { text, pictures = [] } = typeof given === "string" ? { text: given } : (given ?? {});
    if (typeof text !== "string")
        throw new TypeError(`The tool "${name}" says nothing to the agent: it has to give a text`);
    const { length } = bytesOf(text);
    if (length > MOST_ANSWER) throw new RangeError(`${length} bytes of text for an agent: there can be ${MOST_ANSWER}`);
    const parts = pictures.map(bytesOf);
    let at = 0;
    const places = parts.map((part) => {
        at += part.length;
        return [kindOf(part), at - part.length, part.length];
    });
    if (at > MOST_PICTURES) throw new RangeError(`${at} bytes of pictures for an agent: there can be ${MOST_PICTURES}`);
    // Together they are a copy, as the plugin can go on to draw in the same memory while this is on its way.
    return { answer: { text, pictures: places }, bytes: together([new Uint8Array(), ...parts]) };
}

/** Which kind of picture these bytes are. */
function kindOf(bytes) {
    const begins = String.fromCharCode(...bytes.subarray(0, 12));
    const kind = Object.keys(PICTURES).find((kind) => PICTURES[kind].test(begins));
    if (!kind) throw new TypeError("An agent can only look at a PNG, a JPEG or a WebP");
    return kind;
}

/** An agent at work. It begins at once, while Glint knows that the person has pressed something. */
class Asked {
    /** All that it has said and done so far, and whether that is all. */
    #said = [];
    #isOver = false;
    /** Whom to tell of more. */
    #waiting = [];
    /** What it ends with, or why it failed. */
    #end;
    #stops = new AbortController();

    constructor(agent, wish, goesOn) {
        const call = calls.getStore();
        const signals = [call?.signal, this.#stops.signal].filter(Boolean);
        this.#end = calls.run({ ...call, signal: AbortSignal.any(signals) }, () => this.#works(agent, wish, goesOn));
    }

    // It is a promise too, for who only waits for its end.
    then(done, failed) {
        return this.#end.then(done, failed);
    }

    /** What it says and does: from the beginning, whoever asks for that and whenever they do. */
    async *[Symbol.asyncIterator]() {
        // Why it failed is thrown here, once all is said.
        this.#end.catch(() => {});
        for (let at = 0; ; at += 1) {
            while (at === this.#said.length && !this.#isOver) await new Promise((hears) => this.#waiting.push(hears));
            if (at === this.#said.length) break;
            yield this.#said[at];
        }
        await this.#end;
    }

    stop() {
        this.#stops.abort();
    }

    async #works(agent, wish, goesOn) {
        let [work, end] = [null, null];
        try {
            // A tool that waits for an agent would keep all others waiting, and with them that agent.
            if (!calls.getStore().isPress) {
                throw new TypeError("that is for a function after a press on a button, and not for a tool");
            }
            // Not given up halfway: an agent that nobody knows of would go on by itself.
            ({ answer: work } = await evenSo(() => ask("agents.ask", { page: page(), agent, wish, goesOn })));
            while (!end) {
                const { answer } = await ask("agents.read", { work });
                this.#said.push(...answer.said);
                end = answer.end;
                this.#tells();
            }
            return end;
        } finally {
            this.#isOver = true;
            this.#tells();
            if (work !== null && !end) evenSo(() => ask("agents.stop", { work })).catch(() => {});
        }
    }

    #tells() {
        for (const hears of this.#waiting.splice(0)) hears();
    }
}
