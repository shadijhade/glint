// The programs that a plugin runs, and what they say.

import { PIECE, pieces, together } from "./bytes.js";
import { ask, begin, calls, evenSo } from "./now.js";

/** How much is kept of what a program says of its errors: the end of it. */
const MOST_ERRORS = 64 << 10;

/** What ends a line. */
const LINE_FEED = 10;
const RETURN = 13;

/** A program ended with a code that says it failed. */
export class Exited extends Error {
    name = "Exited";

    constructor(program, code, errors, text) {
        // Some say in their output what went wrong.
        const last = (errors.trim() || text.trim()).split(/\r?\n/).at(-1);
        super(last ? `${program}: ${last}` : `${program} ended with the code ${code}`);
        this.code = code;
        this.errors = errors;
        this.text = text;
    }
}

/** Runs a program that plugin.json names. It starts once somebody waits for it, or for what it says. */
export function run(program, args = [], options = {}) {
    return new Running(program, args.map(String), options);
}

/** Whether a program that plugin.json names is on this PC. */
export async function canRun(program) {
    const { answer } = await ask("run.find", { program });
    return answer;
}

class Running {
    #program;
    #args;
    #options;
    /** How it ended, and the last parts of what it said of its errors. */
    #code = null;
    #errors = [];

    constructor(program, args, options) {
        this.#program = program;
        this.#args = args;
        this.#options = options;
    }

    // It is a promise too, as most plugins just wait for its end.
    then(done, failed) {
        return this.#whole().then(done, failed);
    }

    catch(failed) {
        return this.then(undefined, failed);
    }

    finally(ended) {
        return this.#whole().finally(ended);
    }

    get [Symbol.toStringTag]() {
        return "Running";
    }

    async *stream() {
        for await (const { out } of this.#said()) if (out.length) yield out;
        await this.#endsWell();
    }

    async *lines({ errors: hasErrors = false } = {}) {
        const lines = new Lines();
        const errorLines = new Lines();
        for await (const { out, errors } of this.#said()) {
            yield* await lines.of(out);
            if (hasErrors) yield* await errorLines.of(errors);
        }
        yield* await lines.last();
        yield* await errorLines.last();
        await this.#endsWell();
    }

    async #whole() {
        const parts = [];
        for await (const { out } of this.#said()) parts.push(out);
        const bytes = together(parts);
        const text = await textOf(bytes);
        const errors = await this.#endsWell(text);
        return { code: this.#code, bytes, text, errors };
    }

    /** What it says, as it comes: its output, and what it says of its errors. */
    async *#said() {
        const { in: folder, input, env, toEnd, signal } = this.#options;
        const call = calls.getStore();
        const signals = [call?.signal, signal].filter(Boolean);
        const within = (does) => calls.run({ ...call, signal: AbortSignal.any(signals) }, does);
        const about = { program: this.#program, args: this.#args, folder: folder?.path ?? folder, env, toEnd };
        const { answer: run } = await within(() => begin("run.start", { ...about, input: input !== undefined }));
        // Meanwhile, or both would wait for each other. A program needn't read all there is.
        if (input !== undefined) within(() => feed(run, input)).catch(() => {});
        try {
            while (this.#code === null) {
                const { answer, bytes } = await within(() => ask("run.read", { run }));
                const errors = bytes.subarray(answer.out);
                if (errors.length) this.#keeps(errors);
                this.#code = answer.code;
                yield { out: bytes.subarray(0, answer.out), errors };
            }
        } finally {
            if (this.#code === null) evenSo(() => ask("run.stop", { run })).catch(() => {});
        }
    }

    /** Keeps the end of what it says of its errors. */
    #keeps(errors) {
        this.#errors.push(errors);
        let length = this.#errors.reduce((sum, { length }) => sum + length, 0);
        while (length - this.#errors[0].length >= MOST_ERRORS) length -= this.#errors.shift().length;
    }

    /** What it said of its errors, once it has ended with a code that says all went well. It wrote this `text`. */
    async #endsWell(text = "") {
        const all = together(this.#errors);
        // From a whole line on, where that isn't all.
        const cut = Math.max(0, all.length - MOST_ERRORS);
        const errors = await textOf(all.subarray(cut && (all.indexOf(LINE_FEED, cut) + 1 || cut)));
        const { codes = [0] } = this.#options;
        if (!codes.includes(this.#code)) throw new Exited(this.#program, this.#code, errors, text);
        return errors;
    }
}

/** The lines in what comes bit by bit. */
class Lines {
    /** The parts of one that hasn't ended yet. */
    #begun = [];

    /** The lines that are whole with these `bytes`. */
    async of(bytes) {
        // Some write one line over another: a `\r` alone ends one too, once it is certain that no `\n` follows.
        let end = bytes.length;
        while (end && bytes[end - 1] !== LINE_FEED && (bytes[end - 1] !== RETURN || end === bytes.length)) end -= 1;
        const isAfterReturn = this.#begun.at(-1)?.at(-1) === RETURN && bytes.length && bytes[0] !== LINE_FEED;
        if (!end && !isAfterReturn) {
            if (bytes.length) this.#begun.push(bytes);
            return [];
        }
        const whole = together([...this.#begun, bytes.subarray(0, end)]);
        this.#begun = end < bytes.length ? [bytes.subarray(end)] : [];
        const lines = (await textOf(whole)).split(/\r\n|\n|\r/);
        // After the last break there is nothing.
        lines.pop();
        return lines;
    }

    /** The last line, when nothing ended it. */
    async last() {
        const text = await textOf(together(this.#begun));
        return text ? [text.replace(/\r$/, "")] : [];
    }
}

/** The text that a program wrote as `bytes`: in UTF-8, or else with the letters of Windows' console. */
async function textOf(bytes) {
    try {
        return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    } catch {
        // A picture or the like is no text at all, and whoever wants it takes the bytes.
        if (bytes.length > PIECE || bytes.includes(0)) return new TextDecoder().decode(bytes);
        const { answer } = await ask("run.text", {}, bytes);
        return answer;
    }
}

/** Gives a program its `input`, and then says that this was all. */
async function feed(run, input) {
    // What comes bit by bit goes on like that, as the program may answer each.
    const parts = typeof input === "object" && Symbol.asyncIterator in input ? input : [input];
    for await (const part of parts) {
        for await (const piece of pieces(part)) await ask("run.write", { run }, piece);
    }
    await ask("run.end", { run });
}
