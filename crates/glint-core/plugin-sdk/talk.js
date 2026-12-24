// What Glint and the process of a plugin's code say to each other: JSON-RPC 2.0, one message a line. A line with
// `"bytes": 1024` in it has that many bytes after it, as they are. Glint's side of this is
// `glint_model::plugins::wire`.

import { together } from "./bytes.js";
import { faultIn, placeOf } from "./place.js";

/** The most bytes of a line, and the most that come after one. Glint hangs up when there are more. */
const MOST_LINE = 8 << 20;
const MOST_BYTES = 64 << 20;

/** What the code of a failure means. All others are faults in the code that asked or that was asked. */
const SAID = 1;
const REFUSED = 2;
const CANCELLED = 3;
const FULL = 4;
const BROKEN = -32_000;

const LINE_BREAK = 10;

/** Glint didn't do what the plugin asked for, as that isn't among its permissions (`may` in plugin.json). */
export class Refused extends Error {
    name = "Refused";
}

/** One side of the conversation. */
export class Talk {
    #write;
    #hears;
    /** The number of the last call. */
    #last = 0;
    /** What to do with the answers to the calls that have none yet, by their numbers. */
    #waiting = new Map();
    /** What stops the calls that are being answered, by their numbers. */
    #answering = new Map();
    /** The parts of a line that hasn't ended yet. */
    #line = [];
    /** A message whose bytes are still coming, and how many of them are here. */
    #message = null;
    #here = 0;

    /**
     * @param {(pieces: Uint8Array[]) => void} write Sends bytes to the other side.
     * @param {{
     *     asked(method: string, params: any, call: { id: number, bytes: Uint8Array, stop: AbortController }): any,
     *     told(method: string, params: any, bytes: Uint8Array): void,
     * }} hears Does what the other side asks for, and hears what it tells. An answer is `{ answer, bytes }` or nothing.
     * Its `bytes` can be a list of them.
     */
    constructor(write, hears) {
        this.#write = write;
        this.#hears = hears;
    }

    /** A number for the next call, which no other has. */
    number() {
        this.#last += 1;
        return this.#last;
    }

    /**
     * Asks the other side for something, as the call with the number `id`. `signal` is that of the call which is being
     * answered with it: once nobody waits for that any more, this ends too. `bytes` can be a list of them.
     *
     * @returns {Promise<{ answer: any, bytes: Uint8Array }>}
     */
    async ask(method, params, { id = this.number(), bytes, signal } = {}) {
        signal?.throwIfAborted();
        const { promise: answered, resolve: done } = Promise.withResolvers();
        const nobodyWaits = () => done({});
        this.#waiting.set(id, done);
        signal?.addEventListener("abort", nobodyWaits, { once: true });
        try {
            const asked = `"id":${id},"method":${JSON.stringify(method)},"params":${JSON.stringify(params)}`;
            this.#send(asked, ...[bytes].flat());
            const { error, ...answer } = await answered;
            signal?.throwIfAborted();
            // Made here and not where the answer came in: so it tells which line of the plugin asked.
            if (error) throw failed(error);
            return answer;
        } finally {
            this.#waiting.delete(id);
            signal?.removeEventListener("abort", nobodyWaits);
        }
    }

    /** Tells the other side something. `params` can be JSON already. */
    tell(method, params, ...bytes) {
        const json = typeof params === "string" ? params : JSON.stringify(params);
        this.#send(`"method":${JSON.stringify(method)},"params":${json}`, ...bytes);
    }

    /** Takes what came from the other side: messages, parts of one, or both. */
    hear(chunk) {
        let at = 0;
        while (at < chunk.length) {
            if (this.#message) {
                const { bytes } = this.#message;
                const part = chunk.subarray(at, at + bytes.length - this.#here);
                bytes.set(part, this.#here);
                this.#here += part.length;
                at += part.length;
                if (this.#here === bytes.length) this.#take();
                continue;
            }
            const end = chunk.indexOf(LINE_BREAK, at);
            // Copied, as whoever reads may fill the same memory again.
            this.#line.push(new Uint8Array(chunk.subarray(at, end < 0 ? chunk.length : end)));
            if (end < 0) return;
            at = end + 1;
            const line = JSON.parse(new TextDecoder().decode(together(this.#line)));
            this.#line = [];
            this.#message = { line, bytes: new Uint8Array(line.bytes ?? 0) };
            this.#here = 0;
            if (!line.bytes) this.#take();
        }
    }

    /** Does with the message what is to be done with it, now that it is whole. */
    #take() {
        const { line, bytes } = this.#message;
        this.#message = null;
        const { id, method, params, result, error } = line;
        if (method === undefined) {
            this.#waiting.get(id)?.(error ? { error } : { answer: result ?? null, bytes });
        } else if (id !== undefined) {
            this.#answer(id, method, params, bytes);
        } else if (method === "cancel") {
            this.#answering.get(params.id)?.abort();
        } else {
            this.#hears.told(method, params, bytes);
        }
    }

    async #answer(id, method, params, bytes) {
        const stop = new AbortController();
        this.#answering.set(id, stop);
        try {
            const answered = await this.#hears.asked(method, params, { id, bytes, stop });
            const result = JSON.stringify(answered?.answer ?? null);
            this.#send(`"id":${id},"result":${result}`, ...[answered?.bytes].flat());
        } catch (error) {
            const failure = stop.signal.aborted ? { code: CANCELLED, message: "cancelled" } : failureOf(error);
            this.#send(`"id":${id},"error":${JSON.stringify(failure)}`);
        } finally {
            this.#answering.delete(id);
        }
    }

    #send(said, ...pieces) {
        const bytes = pieces.filter((piece) => piece?.length);
        const length = bytes.reduce((sum, piece) => sum + piece.length, 0);
        const count = length ? `,"bytes":${length}` : "";
        const line = new TextEncoder().encode(`{"jsonrpc":"2.0",${whole(said)}${count}}\n`);
        if (line.length > MOST_LINE) throw tooMany(line.length, "of JSON", MOST_LINE);
        if (length > MOST_BYTES) throw tooMany(length, "beside it", MOST_BYTES);
        this.#write([line, ...bytes]);
    }
}

/**
 * `json` with a sign for each half of a character, which Glint can't read. A name that was cut or read as something
 * else has such, and in what `JSON.stringify` writes they alone are written as `\ud83d`.
 */
function whole(json) {
    if (!json.includes("\\ud")) return json;
    return json.replace(/\\(ud...|.)/g, (escaped, what) => (what.length > 1 ? "\\ufffd" : escaped));
}

function tooMany(count, what, most) {
    return new RangeError(`${count} bytes ${what} in one message: there can be ${most}`);
}

/** What the engine says of bytes, and of a text, that there is no memory for. */
const NO_ROOM = ["Array buffer allocation failed", "Invalid string length"];

/**
 * Whether `error` tells of a fault in the plugin. Any other has words for the person: `throw new Error("No tables")`.
 */
function isFault(error) {
    const faults = [TypeError, ReferenceError, RangeError, SyntaxError, URIError, EvalError];
    return !(error instanceof Error) || !error.message || faults.some((fault) => error instanceof fault);
}

/** Whether `error` has words for the person. It tells of no fault then, and of nothing that was stopped. */
export function isForPerson(error) {
    return !isFault(error) && error.name !== "AbortError" && !(error instanceof Refused);
}

/** How `error` goes to the other side. */
function failureOf(error) {
    // What the plugin stopped itself, nobody has to hear of.
    if (error?.name === "AbortError") return { code: CANCELLED, message: "cancelled" };
    // The code has no fault then: what it was given is too large.
    if (NO_ROOM.includes(error?.message)) return { code: FULL, message: error.message };
    if (error instanceof Refused) return { code: REFUSED, message: error.message, data: placeOf(error) };
    if (!isFault(error)) return { code: SAID, message: error.message };
    return { code: BROKEN, message: faultIn(error), data: placeOf(error) };
}

/** The error that a failure from the other side is here. A fault there says where it is, if that is known. */
function failed({ code, message, data }) {
    const fault = data ? `${message} (${data.file}, line ${data.line})` : message;
    switch (code) {
        case SAID:
            return new Error(message);
        case REFUSED:
            return new Refused(fault);
        case CANCELLED:
            return new DOMException(message, "AbortError");
        case FULL:
            return new Error("The plugin ran out of memory");
        default:
            return new TypeError(fault);
    }
}
