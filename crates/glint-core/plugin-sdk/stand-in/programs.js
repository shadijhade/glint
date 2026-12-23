// Programs that a test made up: functions that say what the program would.

import { bytesOf, together } from "../bytes.js";
import { Refused } from "../talk.js";

const NONE = new Uint8Array();

/** What a function gave for a program, or what one that is a generator gave last, as what a program says. */
function saying(given) {
    if (typeof given === "string" || ArrayBuffer.isView(given)) given = { text: given };
    else if (typeof given === "number") given = { code: given };
    const { text = NONE, errors = NONE, code = 0 } = given ?? {};
    return { out: bytesOf(text), errors: bytesOf(errors), code };
}

/** What a program gets to read. */
class Input {
    #parts = [];
    #isWhole = false;
    /** Is called when there is something new. */
    #hears = () => {};

    give(bytes) {
        this.#parts.push(bytes);
        this.#hears();
    }

    ends() {
        this.#isWhole = true;
        this.#hears();
    }

    async *[Symbol.asyncIterator]() {
        while (true) {
            while (this.#parts.length) yield this.#parts.shift();
            if (this.#isWhole) return;
            await new Promise((hears) => (this.#hears = hears));
        }
    }

    async text() {
        const parts = [];
        for await (const part of this) parts.push(part);
        return new TextDecoder().decode(together(parts));
    }
}

export class Programs {
    #programs;
    #may;
    #files;
    #running = new Map();
    #last = 0;

    constructor(programs, may, files) {
        this.#programs = programs;
        this.#may = may;
        this.#files = files;
    }

    /** What runs the `program`, if the plugin may do that. */
    named(program) {
        this.#checks(program);
        const does = this.#programs[program];
        if (!does) throw new Error(`${program} isn't on this PC`);
        // A program can read and write whatever there is.
        const read = (path) => this.#files.bytesAt(path);
        const write = (path, data) => this.#files.writes(path, data);
        return (args, about) => does(args, { ...about, read, write });
    }

    find({ program }) {
        this.#checks(program);
        return { answer: Boolean(this.#programs[program]) };
    }

    start({ program, args, folder, env, input: hasInput, toEnd }) {
        const does = this.named(program);
        if (folder && !this.#files.isFolder(folder)) throw new Error(`${folder}: no folder`);
        const input = new Input();
        if (!hasInput) input.ends();
        const about = { folder, env, reads: input };
        // One that says something bit by bit may do so before it has all that it reads.
        const isGenerator = /^\[object (Async)?GeneratorFunction\]$/.test(
            Object.prototype.toString.call(this.#programs[program]),
        );
        const says = isGenerator ? does(args, about) : this.#atOnce(does, args, about, hasInput);
        this.#running.set((this.#last += 1), { input, says, toEnd });
        return { answer: this.#last };
    }

    /** The same for a program that is a plain function: it gets all there is to read, and says all at once. */
    async *#atOnce(does, args, { reads, ...about }, hasInput) {
        return await does(args, { ...about, reads, input: hasInput ? await reads.text() : undefined });
    }

    write({ run }, bytes) {
        this.#at(run).input.give(bytes);
    }

    end({ run }) {
        this.#at(run).input.ends();
    }

    async read({ run }) {
        const { value, done } = await this.#at(run).says.next();
        const { out, errors, code } = saying(value);
        if (done) this.#running.delete(run);
        return { answer: { out: out.length, code: done ? code : null }, bytes: together([out, errors]) };
    }

    async stop({ run }) {
        const { says, toEnd } = this.#running.get(run) ?? {};
        this.#running.delete(run);
        if (toEnd) while (!(await says.next()).done);
        else await says?.return();
    }

    /** Text that isn't in UTF-8. */
    text(_, bytes) {
        return { answer: new TextDecoder("windows-1252").decode(bytes) };
    }

    #checks(program) {
        if (!this.#may.some(({ run }) => run?.includes(program))) {
            throw new Refused(`${program}: nothing in "may" lets the plugin run it`);
        }
    }

    #at(run) {
        const running = this.#running.get(run);
        if (!running) throw new TypeError("no program with this number runs");
        return running;
    }
}
