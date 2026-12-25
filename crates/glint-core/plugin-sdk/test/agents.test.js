// What the person's own agents do on a page of a plugin, as it runs in Glint: with Glint and the agents stood in for.

import assert from "node:assert/strict";
import { test } from "node:test";
import { together } from "../bytes.js";
import { agents, looks, pictureOf, plugin, store, ui } from "../glint.js";
import { checkSchema, wrongIn } from "../schema.js";
import { Served } from "../serve.js";
import { startGlint } from "../test.js";

const MAY = [{ agents: true, why: "To make themes" }];
const PNG = Uint8Array.from([0x89, 0x50, 0x4e, 0x47, 1, 2, 3]);
const WEBP = new TextEncoder().encode("RIFF1234WEBP");

/** The page that `show` makes in a plugin that `may` have to do with agents. */
async function shown(show, { may = MAY, ...more } = {}) {
    const places = [
        { label: "Studio", call: "studio" },
        { label: "Again", call: "studio" },
    ];
    const glint = await startGlint({
        plugin: plugin({ places: { studio: show } }),
        manifest: { places, may },
        ...more,
    });
    return { glint, page: await glint.place("Studio") };
}

/** A tool that does nothing, unless `more` says so. */
const tool = (more) => ({ name: "see", about: "Shows the page", does: () => "", ...more });
const offer = async (...tools) => {
    await agents.offer({ about: "A page that makes themes", tools: tools.map(tool) });
};
/** Shows a page that offers these. */
const offers =
    (...tools) =>
    async () => {
        await offer(...tools);
        return "There";
    };
const says = (message) => ({ message });

/** An agent that does what this function says. */
const claude = (does) => ({ claude: { name: "Claude Code", does } });

/** A page with a button that asks Claude, and with what came of it. */
function asking({ tools = [{}], wish = "Go" } = {}) {
    return async () => {
        await offer(...tools);
        let [last, text, heard] = [undefined, "", []];
        const asks = async () => {
            const asked = agents.ask("claude", wish, { goesOn: last });
            heard = [];
            for await (const { says, does, input } of asked) heard.push(says ?? `${does} ${JSON.stringify(input)}`);
            ({ id: last, text } = await asked);
        };
        return () => [text, ...heard.map((one) => ui.note(one)), ui.button("Ask", asks)];
    };
}

test("an agent uses what the page offers, and the page shows what came of it", async () => {
    let accent = "blue";
    const { glint, page } = await shown(async () => {
        await agents.offer({
            about: "A page that makes themes",
            tools: [
                {
                    name: "set_accent",
                    about: "Sets the accent",
                    takes: { type: "object", properties: { color: { type: "string" } }, required: ["color"] },
                    does: ({ color }, { agent }) => `${agent} made it ${(accent = color)}`,
                },
                { name: "see", about: "Shows it", reads: true, does: () => ({ text: "Here", pictures: [PNG, WEBP] }) },
            ],
        });
        return () => accent;
    });
    assert.deepEqual(Object.keys(glint.agents.tools), ["set_accent", "see"]);
    assert.deepEqual(glint.agents.tools.see, { about: "Shows it", reads: true });
    const { text } = await glint.agents.call("set_accent", { color: "red" }, { agent: "Cursor" });
    assert.equal(text, "Cursor made it red");
    assert.deepEqual(page.texts, ["red"]);
    assert.deepEqual(await glint.agents.call("see"), { text: "Here", pictures: [PNG, WEBP] });
});

test("an agent looks at what is made of a picture", async () => {
    const picture = pictureOf({ data: new Uint8Array(8 * 6 * 4), width: 8, height: 6 }).fit(4);
    const does = async ({ as }) => ({ text: "", pictures: [await picture.encode(as)] });
    const { glint } = await shown(offers({ takes: { type: "object" }, does }));
    for (const as of ["jpeg", "png"]) {
        const [bytes] = (await glint.agents.call("see", { as })).pictures;
        const made = JSON.parse(new TextDecoder().decode(bytes));
        assert.deepEqual([made.as, made.width, made.height], [as, 4, 3]);
    }
    const why = /An agent can only look at a PNG, a JPEG or a WebP/;
    await assert.rejects(glint.agents.call("see", { as: "bmp" }), why);
});

test("an agent hears what it did wrong, and that is no fault of the plugin", async () => {
    const takes = { type: "object", properties: { color: { type: "string" } }, required: ["color"] };
    const { glint } = await shown(offers({ name: "set_accent", takes }, { name: "blue", does: () => 5 }));
    const { agents } = glint;
    await assert.rejects(agents.call("set_accent", {}), says("color: this is missing"));
    await assert.rejects(agents.call("set_accent", { color: 5 }), says("color: 5 is no string"));
    await assert.rejects(agents.call("paint"), says('There is no tool "paint" now'));
    assert.deepEqual(glint.log, []);
    await assert.rejects(agents.call("blue"), /The tool "blue" says nothing to the agent/);
    assert.equal(glint.log.length, 1);
});

test("what a tool throws is told to the agent", async () => {
    const fails = () => {
        throw new Error("There is no such color");
    };
    const { glint } = await shown(offers({ does: fails }));
    await assert.rejects(glint.agents.call("see"), says("There is no such color"));
    const other = await shown(offers({ does: () => ({ text: "", pictures: [Uint8Array.of(1, 2)] }) }));
    await assert.rejects(other.glint.agents.call("see"), /An agent can only look at a PNG, a JPEG or a WebP/);
    const long = await shown(offers({ takes: { type: "object" }, does: ({ count }) => "ä".repeat(count) }));
    assert.equal((await long.glint.agents.call("see", { count: 30_000 })).text.length, 30_000);
    const why = /60002 bytes of text for an agent: there can be 60000/;
    await assert.rejects(long.glint.agents.call("see", { count: 30_001 }), why);
});

test("what a function offers after it was stopped takes the place of nothing", async () => {
    const [begun, more, over] = [Promise.withResolvers(), Promise.withResolvers(), Promise.withResolvers()];
    const again = async () => {
        begun.resolve();
        // This doesn't hear that nobody waits for it any more.
        await more.promise;
        await offer({ does: () => "New" }).catch(over.resolve);
    };
    const { glint, page } = await shown(async () => (await offer({ does: () => "Old" }), ui.button("Again", again)));
    const pressed = page.press("Again");
    await begun.promise;
    page.stop();
    more.resolve();
    assert.equal((await over.promise).name, "AbortError");
    await pressed;
    assert.equal((await glint.agents.call("see")).text, "Old");
});

test("one tool runs after another, also when the first one takes longer", async () => {
    const done = [];
    const wait = ({ long }) => new Promise((ends) => setTimeout(ends, long));
    const does = async (input) => {
        done.push(`${input.name} begins`);
        await wait(input);
        done.push(`${input.name} ends`);
        return "";
    };
    const { glint } = await shown(offers({ does }));
    const calls = [
        { name: "a", long: 20 },
        { name: "b", long: 0 },
    ];
    await Promise.all(calls.map((input) => glint.agents.call("see", input)));
    assert.deepEqual(done, ["a begins", "a ends", "b begins", "b ends"]);
});

test("a plugin hears at once what can't be offered", async () => {
    const wrong = [
        [[], /A page offers 1 to 32 tools, and not 0/],
        [Array.from({ length: 33 }, (_, at) => ({ name: `t${at}` })), /and not 33/],
        [[{ name: "Set color" }], /A tool can't be called "Set color"/],
        [[{}, {}], /Two tools are called "see"/],
        [[{ about: " " }], /doesn't say what it does/],
        [[{ does: undefined }], /has no function `does`/],
        [[{ about: "a".repeat(110_000) }], /there can be 102400/],
        [[{ takes: { type: "string" } }], /see\.takes: it has to be \{ type: "object"/],
        [[{ takes: { type: "object", anyOf: [{}] } }], /without anyOf/],
        [[{ takes: { type: "object", properties: { "font size": {} } } }], /see\.takes: "font size" can't be a name/],
        [
            [{ takes: { type: "object", properties: { a: { type: "color" } } } }],
            /see\.takes\.properties\.a: "color" can't be its "type"/,
        ],
        [
            [{ takes: { type: "object", patternProperties: {} } }],
            /see\.takes: Glint doesn't look at "patternProperties"/,
        ],
        [[{ takes: { type: "object", required: "color" } }], /see\.takes: "color" can't be its "required"/],
        [
            [{ takes: { type: "object", properties: { a: { $ref: "#/$defs/b" } } } }],
            /"#\/\$defs\/b" can't be its "\$ref"/,
        ],
    ];
    for (const [tools, why] of wrong) await assert.rejects(shown(offers(...tools)), why);
});

test("the plugin asks an agent, hears what it does, and goes on with it", async () => {
    let step = 0;
    const does = async function* (wish, { call, goesOn }) {
        yield { says: `${wish}, ${goesOn ? "again" : "for the first time"}` };
        const { text } = await call("see", { step: (step += 1) });
        yield { says: text };
        return goesOn && "Done";
    };
    const { glint, page } = await shown(asking({ tools: [{ does: ({ step }) => `Step ${step}` }] }), {
        agents: claude(does),
    });
    await page.press("Ask");
    // An agent that has nothing more to say has said last what it ends with.
    assert.deepEqual(page.texts, ["Step 1", "Go, for the first time", 'see {"step":1}', "Step 1"]);
    await page.press("Ask");
    assert.deepEqual(page.texts, ["Done", "Go, again", 'see {"step":2}', "Step 2"]);
    const [first, second] = glint.agents.asked;
    assert.deepEqual(first, { agent: "claude", wish: "Go", goesOn: undefined });
    assert.equal(typeof second.goesOn, "string");
});

test("why an agent fails is told after all that it said", async () => {
    const does = function* () {
        yield { says: "I begin." };
        throw new Error("Claude Code isn't signed in");
    };
    const heard = [];
    const asks = async () => {
        for await (const { says } of agents.ask("claude", "Go")) heard.push(says);
    };
    const show = async () => {
        await offer({});
        return ui.button("Ask", asks);
    };
    const { page } = await shown(show, { agents: claude(does) });
    await assert.rejects(page.press("Ask"), says("Claude Code isn't signed in"));
    assert.deepEqual(heard, ["I begin."]);
});

test("the person stops an agent, or the plugin does, and it does nothing more", async () => {
    const [begun, over] = [Promise.withResolvers(), Promise.withResolvers()];
    let used = 0;
    // One that hears that nobody waits for it any more.
    const waits = (_, { signal }) => {
        used += 1;
        begun.resolve();
        return new Promise((_, fails) => signal.addEventListener("abort", () => fails(signal.reason)));
    };
    const does = async (_, { call }) => {
        const names = [];
        for (let times = 0; times < 2; times += 1) await call("see").catch(({ name }) => names.push(name));
        over.resolve(names);
    };
    const { page } = await shown(asking({ tools: [{ does: waits }] }), { agents: claude(does) });
    const pressed = page.press("Ask");
    await begun.promise;
    page.stop();
    await pressed;
    assert.deepEqual([await over.promise, used], [["AbortError", "AbortError"], 1]);

    let error;
    const stops = async () => {
        const asked = agents.ask("claude", "Go");
        setTimeout(() => asked.stop());
        await asked.then(undefined, (why) => (error = why));
    };
    const { promise: never } = Promise.withResolvers();
    const other = await shown(async () => (await offer({}), ui.button("Ask", stops)), { agents: claude(() => never) });
    await other.page.press("Ask");
    assert.equal(error.name, "AbortError");
});

test("an agent ends when the function fails that asked it", async () => {
    const [begun, over] = [Promise.withResolvers(), Promise.withResolvers()];
    const { promise: never } = Promise.withResolvers();
    const does = () => (begun.resolve(), never);
    const asks = async () => {
        agents.ask("claude", "Go").then(undefined, over.resolve);
        await begun.promise;
        throw new Error("No more");
    };
    const { page } = await shown(async () => (await offer({}), ui.button("Ask", asks)), { agents: claude(does) });
    await assert.rejects(page.press("Ask"), says("No more"));
    assert.equal((await over.promise).name, "AbortError");
});

test("all agents end that a function has asked which stops one of them and fails with it", async () => {
    const over = Promise.withResolvers();
    const { promise: never } = Promise.withResolvers();
    const asks = async () => {
        const [one, other] = [agents.ask("claude", "One"), agents.ask("claude", "Other")];
        other.then(undefined, over.resolve);
        one.stop();
        await one;
    };
    const show = async () => (await offer({}), ui.button("Ask", asks));
    const { page } = await shown(show, { agents: claude(() => never) });
    await page.press("Ask");
    assert.equal((await over.promise).name, "AbortError");
});

test("a test waits for what the plugin shows of an agent that has ended", async () => {
    const show = async ({ show }) => {
        await offer({});
        let said = "";
        const asks = () => {
            const shows = async ({ id, text }) => {
                for (const name of ["last", "best", "first"]) await store.set(name, id);
                said = text;
                show();
            };
            void agents.ask("claude", "Go").then(shows);
        };
        return () => [said, ui.button("Ask", asks)];
    };
    const { page } = await shown(show, { agents: claude(() => "Done") });
    await page.press("Ask");
    await page.until(({ texts }) => texts[0] === "Done");
});

test("an agent goes on after the function that asked it, until the page is closed", async () => {
    const [more, over] = [Promise.withResolvers(), Promise.withResolvers()];
    const { promise: never } = Promise.withResolvers();
    const does = async function* (_, { call }) {
        yield { says: "I begin." };
        await more.promise;
        await call("see");
        await never;
    };
    const { page } = await shown(
        async ({ show }) => {
            await offer({});
            const heard = [];
            const follows = async (asked) => {
                for await (const { says, does } of asked) {
                    heard.push(says ?? does);
                    show();
                }
            };
            const asks = () => void follows(agents.ask("claude", "Go")).catch(over.resolve);
            return () => [heard.join(), ui.button("Ask", asks)];
        },
        { agents: claude(does) },
    );
    await page.press("Ask");
    more.resolve();
    await page.until(({ texts }) => texts[0] === "I begin.,see");
    await page.close();
    assert.equal((await over.promise).name, "AbortError");
});

test("a page goes on out of sight while an agent works for it, and knows that nobody sees it", async () => {
    const more = Promise.withResolvers();
    const does = async function* () {
        yield { says: "I begin." };
        await more.promise;
        return "It is there.";
    };
    const { page } = await shown(
        async (given) => {
            await offer({});
            let said = "";
            const tells = (text) => {
                said = text;
                if (!given.isInSight) given.notify(text);
                given.show();
            };
            const follows = async (asked) => {
                for await (const { says } of asked) tells(says);
                tells((await asked).text);
            };
            return () => [said, ui.button("Ask", () => void follows(agents.ask("claude", "Go")))];
        },
        { agents: claude(does) },
    );
    await page.press("Ask");
    await page.until(({ texts }) => texts[0] === "I begin.");
    page.isInSight = false;
    more.resolve();
    await page.until(({ texts }) => texts[0] === "It is there.");
    assert.deepEqual([page.isOpen, page.isInSight, page.notices], [true, false, ["It is there."]]);
    page.isInSight = true;
    await page.press("Ask");
    await page.until(({ texts }) => texts[0] === "It is there.");
    assert.equal(page.notices.length, 1, "it is seen again");
});

test("the page hears who is here", async () => {
    const heard = [];
    const show = async () => {
        const { command, args, here } = await agents.offer({
            about: "",
            tools: [tool()],
            changes: (here) => void heard.push(here.join()),
        });
        heard.push(`${/[^\\]+$/.exec(command)} ${args[0]}: ${here.join() || "nobody"}`);
        return ui.button("Ask", async () => void (await agents.ask("claude", "Go")));
    };
    const { glint, page } = await shown(show, { agents: claude(() => "") });
    await glint.agents.comes("Cursor");
    await page.press("Ask");
    await glint.agents.goes("Cursor");
    assert.deepEqual(heard, ["Glint.exe agent: nobody", "Cursor", "Cursor,Claude Code", "Cursor", ""]);

    // Those that the person has connected work with the page that offered last.
    heard.length = 0;
    await glint.agents.comes("Cursor");
    const second = await glint.place("Again");
    assert.deepEqual(heard, ["Cursor", "", "Glint.exe agent: Cursor"]);
    await second.close();
    await glint.agents.call("see", {}, { agent: "Cursor" });
    assert.equal(heard.at(-1), "Cursor");
    await page.close();
    assert.deepEqual(glint.agents.tools, {});
    await assert.rejects(glint.agents.call("see"), /No page that is open offers anything to agents/);
});

test("the page knows who is here, also when somebody comes together with the answer to its offer", async () => {
    const over = Promise.withResolvers();
    const studio = async () => {
        const heard = [];
        const offers = () => agents.offer({ about: "", tools: [tool()], changes: (now) => void heard.push(now) });
        const [first, second] = [await offers(), await offers()];
        over.resolve({ heard, first: first.here, second: second.here });
    };
    const line = (message) => new TextEncoder().encode(`${JSON.stringify(message)}\n`);
    let count = 0;
    const says = ([written]) => {
        const { id, method, params } = JSON.parse(new TextDecoder().decode(written));
        if (method !== "agents.offer") return;
        count += 1;
        const answer = (...here) => ({ id, result: { command: "Glint.exe", args: [], here } });
        const comes = (...here) => ({ id: 2 + count, method: "agents", params: { page: params.page, here } });
        // What was so first comes first. The module reads both in one piece.
        const both = count === 1 ? [answer(), comes("Codex")] : [comes("Codex"), answer("Codex", "Claude Code")];
        setTimeout(() => served.hear(together(both.map(line))));
    };
    const served = new Served(says, async () => ({ default: plugin({ places: { studio } }) }), over.reject);
    served.hear(line({ id: 1, method: "start", params: {} }));
    served.hear(line({ id: 2, method: "place", params: { name: "studio" } }));
    const { heard, first, second } = await over.promise;
    assert.deepEqual([first, second], [["Codex"], ["Codex", "Claude Code"]]);
    assert.deepEqual(heard[0], ["Codex"]);
});

test("an agent is asked only for what the person has pressed", async () => {
    const ask = async () => void (await agents.ask("claude", "Go"));
    let heard;
    const does = async (_, { call }) => (await call("see").catch(({ message }) => (heard = message)), "");
    const options = { agents: claude(does), may: [...MAY, { looks: true, why: "To change it" }] };
    const why = /that is for a function after a press on a button/;
    await assert.rejects(
        shown(async () => (await offer({}), await ask(), "x"), options),
        why,
    );
    // Another look isn't something that they have pressed, and neither is what they write or move.
    const { glint, page } = await shown(async () => {
        await offer({ does: async () => (await ask(), "") });
        const tiles = ui.tiles([{ title: "1" }, { title: "2" }], { order: ask });
        return [looks.changed(ask), ui.input("Wish", "", { change: ask }), tiles, ui.button("Ask", ask)];
    }, options);
    await assert.rejects(glint.wear(glint.look.theme), why);
    await assert.rejects(page.order(1, 0), why);
    await assert.rejects(page.fill("Wish", "Warmer"), why);
    await assert.rejects(glint.agents.call("see"), why);
    assert.deepEqual(glint.agents.asked, []);
    await page.press("Ask");
    assert.ok(glint.agents.asked.length);
    // A tool can't do it either while the function of a press waits for the agent that uses it.
    assert.match(heard, /and not for a tool/);
});

test("the agent that was asked last comes first", async () => {
    const all = Object.fromEntries(["claude", "codex", "gemini"].map((id) => [id, { name: id, does: () => "" }]));
    let ids;
    const finds = async () => (ids = (await agents.found()).map(({ id }) => id).join());
    const show = async () => {
        await offer({});
        await finds();
        return ui.button("Ask", async () => (await agents.ask("gemini", "Go"), void (await finds())));
    };
    const { page } = await shown(show, { agents: all });
    assert.equal(ids, "claude,codex,gemini");
    await page.press("Ask");
    assert.equal(ids, "gemini,claude,codex");
});

test("a plugin that doesn't ask for agents has nothing to do with them", async () => {
    const why = /nothing in "may" lets the plugin have to do with the `agents` of the person/;
    await assert.rejects(shown(offers({}), { may: [] }), why);
    await assert.rejects(
        shown(() => agents.found(), { may: [] }),
        why,
    );
});

test("what an agent gives is held against the schema", () => {
    const schema = {
        type: "object",
        properties: {
            mode: { enum: ["light", "dark"] },
            width: { type: ["integer", "null"], minimum: 1, maximum: 24 },
            size: { type: "number", exclusiveMinimum: 0, exclusiveMaximum: 1 },
            name: { type: "string", minLength: 2, maxLength: 4, pattern: "^[a-zé]+$" },
            colors: { type: "array", items: { $ref: "#/$defs/color" }, minItems: 1, maxItems: 2 },
            style: { type: "object", additionalProperties: { $ref: "#/$defs/color" } },
            sign: { oneOf: [{ type: "string" }, { type: "object", required: ["art"] }] },
            always: { const: { a: [1] } },
            both: { allOf: [{ type: "string" }, { minLength: 2 }] },
        },
        required: ["mode"],
        additionalProperties: false,
        $defs: { color: { type: "string", pattern: "^#[0-9a-f]{6}$" } },
    };
    checkSchema(schema, "takes");
    const wrong = (more) => wrongIn(schema, { mode: "dark", ...more });
    const fine = [
        {},
        { width: null, size: 0.5, name: "éé", colors: ["#ffffff"], style: { text: "#000000" }, both: "ab" },
        { sign: "star", always: { a: [1] } },
        { sign: { art: 1 }, width: 24 },
    ];
    for (const more of fine) assert.equal(wrong(more), "", JSON.stringify(more));
    const faults = [
        [{ mode: "blue" }, 'mode: "blue" is none of "light", "dark"'],
        [{ width: 1.5 }, "width: 1.5 is no integer and no null"],
        [{ width: 0 }, "width: 0 is less than 1"],
        [{ width: 25 }, "width: 25 is more than 24"],
        [{ size: 0 }, "size: 0 isn't more than 0"],
        [{ size: 1 }, "size: 1 isn't less than 1"],
        [{ name: "a" }, "name: it needs 2 characters"],
        [{ name: "abcde" }, "name: it has over 4 characters"],
        [{ name: "a1" }, 'name: "a1" doesn\'t fit ^[a-zé]+$'],
        [{ colors: [] }, "colors: it needs 1 items"],
        [{ colors: ["red"] }, 'colors[0]: "red" doesn\'t fit ^#[0-9a-f]{6}$'],
        [{ style: { text: 5 } }, "style.text: 5 is no string"],
        [{ sign: {} }, "sign: it is nothing that it can be\nsign.art: this is missing"],
        [{ always: { a: [2] } }, 'always: it has to be {"a":[1]}'],
        [{ both: "a" }, "both: it needs 2 characters"],
    ];
    for (const [more, what] of faults) assert.equal(wrong(more), what);
    assert.match(wrong({ toString: 1 }), /^toString: there is no such key here, only mode, width/);
    assert.equal(wrongIn(schema, null), "null is no object");
    assert.equal(wrongIn(schema, {}), "mode: this is missing");
    // The agent has the schema, and hears only the first of many names.
    const many = Array.from({ length: 600 }, (_, number) => `name-${number}`);
    const first = many.slice(0, 30);
    const named = { type: "array", items: { enum: many } };
    const [why, ...others] = wrongIn(named, Array(12).fill("no")).split("\n");
    assert.equal(why, `[0]: "no" is none of ${first.map((name) => JSON.stringify(name)).join(", ")} and 570 more`);
    assert.equal(others.length, 10);
    const properties = Object.fromEntries(many.map((name) => [name, {}]));
    const keys = { type: "object", properties, additionalProperties: false };
    assert.equal(wrongIn(keys, { no: 1 }), `no: there is no such key here, only ${first.join(", ")} and 570 more`);
    const long = wrongIn({ enum: Array(30).fill("x".repeat(5_000)) }, "no");
    assert.ok(long.length <= 1_501, `${long.length}`);
    assert.equal(
        wrongIn({ items: { type: "string" } }, Array(12).fill(1))
            .split("\n")
            .at(-1),
        "And 2 more",
    );
});
