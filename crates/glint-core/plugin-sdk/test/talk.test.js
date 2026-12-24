// The conversation with Glint: messages arrive whole, answers find their calls, and nobody waits for what was stopped.

import assert from "node:assert/strict";
import { test } from "node:test";
import { Refused, Talk, isForPerson } from "../talk.js";

const text = (bytes) => new TextDecoder().decode(bytes);
const bytes = (text) => new TextEncoder().encode(text);

/** One side of a conversation. At the other one `asked` does what is asked for. */
function pair({ asked }) {
    const here = new Talk((pieces) => pieces.forEach((piece) => there.hear(piece)), {});
    const there = new Talk((pieces) => pieces.forEach((piece) => here.hear(piece)), { asked });
    return here;
}

test("a message arrives as it was sent, in whatever parts a pipe brings it", async () => {
    const told = [];
    const all = [];
    const talk = new Talk((pieces) => all.push(...pieces), {});
    talk.tell("first", { text: "Zwei\nZeilen, 漢字" });
    talk.tell("second", '{"json":[1,2]}', bytes("some\n"), new Uint8Array(), bytes("{more}"));
    talk.tell("third", {});
    const whole = Buffer.concat(all);
    for (const size of [1, 7, 64, whole.length]) {
        told.length = 0;
        const other = new Talk(() => {}, { told: (...what) => told.push(what) });
        const memory = new Uint8Array(size);
        for (let at = 0; at < whole.length; at += size) {
            // Whoever reads fills the same memory again and again.
            memory.set(whole.subarray(at, at + size));
            other.hear(memory.subarray(0, Math.min(size, whole.length - at)));
        }
        const seen = told.map(([method, params, bytes]) => [method, params, text(bytes)]);
        assert.deepEqual(seen, [
            ["first", { text: "Zwei\nZeilen, 漢字" }, ""],
            ["second", { json: [1, 2] }, "some\n{more}"],
            ["third", {}, ""],
        ]);
    }
});

test("half a character goes out as a sign for that", async () => {
    const [half, other] = ["漢😀".slice(0, 2), "😀".slice(1)];
    const talk = pair({ asked: (_, params) => Promise.resolve({ answer: params }) });
    const said = { [`${half}`]: `${other}!`, whole: "😀", path: "C:\\ud83d\\u", escaped: "\\\\ud83d" };
    const { answer } = await talk.ask("say", said);
    assert.deepEqual(answer, { "漢\ufffd": "\ufffd!", whole: "😀", path: said.path, escaped: said.escaped });
});

test("bytes that came are the message's own", () => {
    const got = [];
    const talk = new Talk(() => {}, { told: (_, __, bytes) => got.push(bytes) });
    const chunk = bytes('{"method":"a","bytes":2}\nhi{"method":"b","bytes":2}\nho');
    talk.hear(chunk);
    chunk.fill(0);
    assert.deepEqual(got.map(text), ["hi", "ho"]);
    assert.equal(got[0].buffer.byteLength, 2);
});

test("each answer goes to who asked", async () => {
    const waiting = [];
    const talk = pair({
        asked: (method, params) => new Promise((done) => waiting.push(() => done({ answer: params.n }))),
    });
    const answers = Promise.all([1, 2, 3].map((n) => talk.ask("number", { n })));
    waiting.reverse().forEach((answer) => answer());
    assert.deepEqual(
        (await answers).map(({ answer }) => answer),
        [1, 2, 3],
    );
});

test("an answer brings bytes, or nothing at all", async () => {
    const talk = pair({ asked: (method, _, { bytes }) => (method === "echo" ? { answer: "yes", bytes } : undefined) });
    const { answer, bytes: back } = await talk.ask("echo", {}, { bytes: bytes("abc") });
    assert.deepEqual([answer, text(back)], ["yes", "abc"]);
    assert.equal((await talk.ask("other", {})).answer, null);
});

test("a failure is the same kind of error on the other side", async () => {
    const fail = (error) => pair({ asked: () => Promise.reject(error) }).ask("it", {});
    await assert.rejects(fail(new Error("No tables")), { name: "Error", message: "No tables" });
    await assert.rejects(
        fail(new Refused("not that one")),
        (error) => error instanceof Refused && error.message === "not that one",
    );
    // A fault in a plugin has no words for who uses it.
    await assert.rejects(fail(new ReferenceError("x is not defined")), {
        name: "TypeError",
        message: "ReferenceError: x is not defined",
    });
    // One that was given too much isn't at fault.
    const full = { name: "Error", message: "The plugin ran out of memory" };
    await assert.rejects(pair({ asked: async () => new Uint8Array(2 ** 50) }).ask("it", {}), full);
    await assert.rejects(pair({ asked: async () => "a".repeat(2 ** 30) }).ask("it", {}), full);
    await assert.rejects(fail("thrown"), { name: "TypeError", message: "thrown" });
    await assert.rejects(fail(new Error()), { name: "TypeError", message: "Error" });
});

test("an error is for the person, or tells of a fault or a stop", () => {
    const others = [
        new TypeError("a"),
        new Refused("b"),
        new DOMException("c", "AbortError"),
        new Error(),
        "thrown",
        undefined,
    ];
    assert.deepEqual(others.filter(isForPerson), []);
    assert.ok(isForPerson(new Error("There are no tables in it")));
    assert.ok(isForPerson(new DOMException("It took too long", "TimeoutError")));
});

test("an error tells which line asked", async () => {
    const talk = pair({ asked: () => Promise.reject(new Error("no")) });
    async function theOneWhoAsked() {
        await talk.ask("it", {});
    }
    await assert.rejects(theOneWhoAsked(), (error) => error.stack.includes("theOneWhoAsked"));
});

test("a call that is stopped has no fault when it fails, and an answer when it has one", async () => {
    const stopped = async (end) => {
        const talk = pair({
            asked: (_, __, { stop }) =>
                new Promise((done, fail) => stop.signal.addEventListener("abort", () => end(done, fail))),
        });
        const id = talk.number();
        const answer = talk.ask("it", {}, { id });
        talk.tell("cancel", { id });
        return answer;
    };
    await assert.rejects(
        stopped((_, fail) => fail(new TypeError("half done"))),
        { name: "AbortError" },
    );
    assert.equal((await stopped((done) => done({ answer: 1 }))).answer, 1);
});

test("what a stopped call has asked for ends too, and it can ask for nothing more", async () => {
    const asked = [];
    const here = new Talk((pieces) => pieces.forEach((piece) => there.hear(piece)), {
        async asked(_, __, { stop: { signal } }) {
            await assert.rejects(here.ask("first", {}, { signal }), { name: "AbortError" });
            await here.ask("second", {}, { signal });
        },
    });
    const there = new Talk((pieces) => pieces.forEach((piece) => here.hear(piece)), {
        asked: (method) => new Promise(() => asked.push(method)),
    });
    const id = there.number();
    const answer = there.ask("work", {}, { id });
    there.tell("cancel", { id });
    await assert.rejects(answer, { name: "AbortError" });
    assert.deepEqual(asked, ["first"]);
});

test("a message that Glint would hang up at isn't sent", async () => {
    const sent = [];
    const talk = new Talk((pieces) => sent.push(pieces), {});
    assert.throws(() => talk.tell("show", { text: "x".repeat(8 << 20) }), /8388\d+ bytes of JSON in one message/);
    assert.throws(() => talk.tell("show", {}, new Uint8Array((64 << 20) + 1)), /67108865 bytes beside it/);
    await assert.rejects(talk.ask("store.set", { value: "x".repeat(8 << 20) }), RangeError);
    assert.deepEqual(sent, []);
});
