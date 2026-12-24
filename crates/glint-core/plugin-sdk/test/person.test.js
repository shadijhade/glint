// What only the person can give a plugin, and what it does with other programs and computers.

import assert from "node:assert/strict";
import { test } from "node:test";
import {
    Exited,
    Refused,
    canRun,
    fetch,
    files,
    find,
    folders,
    itemAt,
    nearby,
    plan,
    plugin,
    renewThumbnails,
    run,
    secrets,
    servers,
    temporaryFolder,
    tidy,
    ui,
} from "../glint.js";
import { startGlint } from "../test.js";

const FOLDER = "D:\\Work";
const FILES = { "D:\\Work\\a.txt": "Hello", "D:\\Work\\Old\\b.txt": "b", "D:\\Other\\c.txt": "c" };

/** Glint with a plugin that does `work` with the items at `paths`, and what came of it. */
async function does(work, { may = [], paths = [FOLDER], ...more } = {}) {
    let made;
    const command = async ({ items }) => void (made = await work(...items));
    const manifest = {
        commands: [{ label: "Do", call: "do" }],
        may: may.map((entry) => ({ ...entry, why: "To try" })),
    };
    const glint = await startGlint({ plugin: plugin({ commands: { do: command } }), manifest, files: FILES, ...more });
    await glint.run("Do", ...paths);
    return { made, glint };
}

test("a program is given what it needs, and says how it went", async () => {
    const seen = [];
    const programs = {
        git(args, { folder, env, input }) {
            seen.push({ args, folder, env, input });
            if (args[0] === "status") return { text: "M a.txt\r\n?? b.txt", errors: "" };
            if (args[0] === "diff") return { text: "different", code: 1 };
            return { errors: "warning: no\nfatal: not a repository\n", code: 128 };
        },
    };
    const { made } = await does(
        async (folder) => {
            const lines = [];
            for await (const line of run("git", ["status", 5], { in: folder, env: { LANG: "C" } }).lines())
                lines.push(line);
            const { text, code } = await run("git", ["diff"], { input: ["a", "b"], codes: [0, 1] });
            const failed = await run("git", ["log"]).then(undefined, (error) => error);
            return { lines, text, code, failed };
        },
        { may: [{ run: ["git"] }], programs },
    );
    assert.deepEqual(made.lines, ["M a.txt", "?? b.txt"]);
    assert.deepEqual([made.text, made.code], ["different", 1]);
    assert.ok(made.failed instanceof Exited);
    assert.deepEqual([made.failed.message, made.failed.code], ["git: fatal: not a repository", 128]);
    assert.deepEqual(seen, [
        { args: ["status", "5"], folder: FOLDER, env: { LANG: "C" }, input: undefined },
        { args: ["diff"], folder: undefined, env: undefined, input: "ab" },
        { args: ["log"], folder: undefined, env: undefined, input: undefined },
    ]);
});

test("a program runs in any folder that is there, whatever the plugin may read", async () => {
    const programs = { git: (args, { folder }) => folder };
    const files = { "D:\\Elsewhere\\a.txt": "a" };
    const { made } = await does(
        async () => {
            const { text } = await run("git", [], { in: "D:\\Elsewhere" });
            const faults = [];
            for (const folder of ["D:\\Elsewhere\\a.txt", "D:\\Nowhere"]) {
                await run("git", [], { in: folder }).catch(({ message }) => faults.push(message));
            }
            return { text, faults };
        },
        { may: [{ run: ["git"] }], programs, files: { ...FILES, ...files } },
    );
    assert.equal(made.text, "D:\\Elsewhere");
    assert.deepEqual(made.faults, ["D:\\Elsewhere\\a.txt: no folder", "D:\\Nowhere: no folder"]);
});

test("a program writes a file, which is there once it is whole", async () => {
    const programs = {
        ffmpeg(args, { read, write }) {
            if (args[1] === "fail") return { errors: "it broke", code: 1 };
            write(args.at(-1), `the sound of ${new TextDecoder().decode(read(args[1]))}`);
        },
    };
    const may = [{ run: ["ffmpeg"] }, { read: "chosen" }, { write: "beside" }];
    const { made, glint } = await does(
        async (item) => {
            let at;
            const sound = item.beside("b.mp3");
            const first = await sound.write((path) => run("ffmpeg", ["-i", item.path, (at = path)]));
            const second = await sound.write((path) => run("ffmpeg", ["-i", item.path, path]));
            await assert.rejects(
                sound.write((path) => run("ffmpeg", ["-i", "fail", path])),
                /ffmpeg: it broke/,
            );
            return [at, first.path, second.name, first.size];
        },
        { may, programs, paths: ["D:\\Work\\a.txt"] },
    );
    const [at, ...items] = made;
    assert.match(at, /^D:\\Work\\[^\\]+\.mp3$/);
    assert.deepEqual(items, ["D:\\Work\\b.mp3", "b (2).mp3", 18]);
    assert.equal(glint.text("D:\\Work\\b.mp3"), "the sound of Hello");
    assert.deepEqual(glint.paths.sort(), [...Object.keys(FILES), "D:\\Work\\b (2).mp3", "D:\\Work\\b.mp3"].sort());
});

test("a program that nothing names doesn't run", async () => {
    await assert.rejects(
        does(() => run("git")),
        /git: nothing in "may" lets the plugin run it/,
    );
    await assert.rejects(
        does(() => run("git"), { may: [{ run: ["git"] }] }),
        /git isn't on this PC/,
    );
});

test("a server is asked as in a browser", async () => {
    const network = async (request) => {
        if (request.url.endsWith("/none")) return new Response(null, { status: 204 });
        const { method, headers } = request;
        return Response.json([method, headers.get("x-key"), await request.text()], {
            status: 201,
            headers: { "x-a": "b" },
        });
    };
    const { made } = await does(
        async () => {
            const answer = await fetch("https://api.example.com/things", {
                method: "POST",
                headers: { "X-Key": "k" },
                body: new Blob(["thing"]).stream(),
            });
            const none = await fetch(new URL("https://api.example.com/none"));
            const about = [answer.status, answer.ok, answer.headers.get("x-a"), answer.url];
            return { about, says: await answer.json(), none: [none.status, await none.text()] };
        },
        { may: [{ reach: ["api.example.com"] }], network },
    );
    assert.deepEqual(made.about, [201, true, "b", "https://api.example.com/things"]);
    assert.deepEqual(made.says, ["POST", "k", "thing"]);
    assert.deepEqual(made.none, [204, ""]);
});

test("a server hears how much comes, if that is known", async () => {
    const network = async ({ headers, body }) => {
        const { length } = new Uint8Array(await new Response(body).arrayBuffer());
        return Response.json([headers.get("content-length"), length]);
    };
    const { made } = await does(
        async () => {
            const form = new FormData();
            form.append("a", "b");
            const sent = async (body, headers) => {
                const answer = await fetch("https://api.example.com/", { method: "PUT", body, headers });
                return answer.json();
            };
            const stream = () => new Blob(["1234567"]).stream();
            return {
                text: await sent("äöü"),
                bytes: await sent(new Uint8Array(5)),
                blob: await sent(new Blob(["12", "3"])),
                nothing: await sent(""),
                form: await sent(form),
                stream: await sent(stream()),
                said: await sent(stream(), { "Content-Length": "7" }),
            };
        },
        { may: [{ reach: ["api.example.com"] }], network },
    );
    const { form, ...others } = made;
    assert.equal(form[0], String(form[1]));
    assert.deepEqual(others, {
        text: ["6", 6],
        bytes: ["5", 5],
        blob: ["3", 3],
        nothing: ["0", 0],
        stream: [null, 7],
        said: ["7", 7],
    });
});

test("a server is one that plugin.json names, or that the person lets the plugin reach", async () => {
    const network = () => new Response("here");
    const asked = [];
    const agrees = ({ server }) => {
        asked.push(server);
        return server.includes("good");
    };
    const { made, glint } = await does(
        async () => {
            const refused = await fetch("https://files.good.example/a").then(undefined, (error) => error);
            const added = [
                await servers.add("https://files.good.example/dav/"),
                await servers.add("http://bad.example"),
            ];
            const text = await (await fetch("https://files.good.example/a")).text();
            return { refused, added, text, all: await servers.all() };
        },
        { may: [{ reach: "added" }], network, agrees },
    );
    assert.ok(made.refused instanceof Refused);
    assert.deepEqual([made.added, made.text, made.all], [[true, false], "here", ["https://files.good.example"]]);
    assert.deepEqual(asked, ["https://files.good.example", "http://bad.example"]);
    assert.deepEqual(glint.servers, ["https://files.good.example"]);
    const http = () => fetch("http://api.example.com/");
    await assert.rejects(does(http, { may: [{ reach: ["api.example.com"] }], network }), /nothing in "may"/);
});

test("a device nearby is reached by its address", async () => {
    const network = ({ url }) => new Response(new URL(url).host);
    const says = async (address) => (await fetch(address)).text();
    const about = { may: [{ reach: "nearby" }], network, nearby: ["192.168.1.7", "192.168.1.20"] };
    const { made } = await does(async () => {
        const devices = await nearby(8123);
        const refused = [];
        for (const address of ["http://93.184.216.34", "https://example.com", "http://10.example.com", "http://nas"]) {
            await says(address).catch((error) => refused.push(error instanceof Refused));
        }
        const [first] = devices;
        return { devices, refused, said: [await says(`http://${first}:8123/`), await says("https://10.0.0.2/")] };
    }, about);
    assert.deepEqual(made.devices, ["192.168.1.7", "192.168.1.20"]);
    assert.deepEqual(
        [made.said, made.refused],
        [
            ["192.168.1.7:8123", "10.0.0.2"],
            [true, true, true, true],
        ],
    );
    const others = { ...about, may: [{ reach: "added" }] };
    await assert.rejects(
        does(() => nearby(8123), others),
        /reach devices nearby/,
    );
    await assert.rejects(
        does(() => says("http://192.168.1.7"), others),
        /nothing in "may"/,
    );
});

test("a program answers what it is asked bit by bit", async () => {
    const programs = {
        async *sftp(_, { reads }) {
            yield "ready\n";
            for await (const part of reads) yield { text: `you said ${new TextDecoder().decode(part)}`, errors: "." };
            return { errors: "bye", code: 3 };
        },
    };
    const said = [];
    const { made } = await does(
        async () => {
            const { promise: ready, resolve } = Promise.withResolvers();
            const input = async function* () {
                await ready;
                yield "one\r\n";
                yield "two\r\n";
            };
            const running = run("sftp", [], { input: input(), codes: [3] });
            for await (const line of running.lines({ errors: true })) {
                said.push(line);
                resolve();
            }
            return (await run("sftp", [], { input: [], codes: [3] })).errors;
        },
        { may: [{ run: ["sftp"] }], programs },
    );
    // Those of its errors come once they are whole.
    assert.deepEqual(said, ["ready", "you said one", "you said two", "..bye"]);
    assert.equal(made, "bye");
});

test("a line ends as its program ends it", async () => {
    const parts = ["a\r", "\nb\rc", "\r", "d\n\ne"];
    const programs = {
        *tool() {
            for (const part of parts) yield part;
        },
    };
    const work = async () => {
        const lines = [];
        for await (const line of run("tool").lines()) lines.push(line);
        return lines;
    };
    const { made } = await does(work, { may: [{ run: ["tool"] }], programs });
    assert.deepEqual(made, ["a", "b", "c", "d", "", "e"]);
});

test("what a program writes in the letters of the console is read too", async () => {
    const written = new Uint8Array([0x47, 0x72, 0xfc, 0xdf, 0x65]);
    const programs = { tool: ([way]) => (way === "say" ? written : { text: written, code: 1 }) };
    const { made } = await does(
        async () => {
            const { text, bytes } = await run("tool", ["say"]);
            const failed = await run("tool", ["fail"]).then(undefined, (error) => error);
            return [text, bytes.length, failed.message, failed.text];
        },
        { may: [{ run: ["tool"] }], programs },
    );
    assert.deepEqual(made, ["Grüße", 5, "tool: Grüße", "Grüße"]);
});

test("a program ends with the function that runs it, or goes on to its own end", async () => {
    const ended = [];
    const programs = {
        async *slow([name]) {
            try {
                for (let at = 0; at < 3; at += 1) yield `${at}\n`;
                ended.push(`${name} at its end`);
            } finally {
                ended.push(name);
            }
        },
    };
    const first = async (name, options) => {
        for await (const line of run("slow", [name], options).lines()) return line;
    };
    const { made } = await does(
        async () => {
            const stop = AbortSignal.abort();
            await assert.rejects(run("slow", ["never"], { signal: stop }), { name: "AbortError" });
            return [await first("cut"), await first("whole", { toEnd: true })];
        },
        { may: [{ run: ["slow"] }], programs },
    );
    assert.deepEqual(made, ["0", "0"]);
    assert.deepEqual(ended, ["cut", "whole at its end", "whole"]);
});

test("a plugin can ask whether a program is there", async () => {
    const work = async () => [await canRun("git"), await canRun("scoop")];
    const { made } = await does(work, { may: [{ run: ["git", "scoop"] }], programs: { git: () => "" } });
    assert.deepEqual(made, [true, false]);
    await assert.rejects(
        does(() => canRun("git")),
        /git: nothing in "may" lets the plugin run it/,
    );
});

test("what only programs need goes with the function that needs it", async () => {
    const programs = { ffmpeg: (args, { write }) => write(args.at(-1), "log") };
    const { made, glint } = await does(
        async () => {
            const folder = await temporaryFolder();
            await run("ffmpeg", ["-passlogfile", folder.inside("pass.log").path]);
            const [log] = await folder.list();
            return [folder.path, await log.text()];
        },
        { may: [{ run: ["ffmpeg"] }], programs },
    );
    assert.equal(made[1], "log");
    assert.ok(!glint.has(made[0]));
});

test("a plugin tidies up though nobody waits for it", async () => {
    const programs = { git: ([what], { write }) => write(`D:\\Work\\${what}`, "") };
    const command = async ({ signal, show }) => {
        show("Going on");
        try {
            await new Promise((_, stops) => signal.addEventListener("abort", () => stops(signal.reason)));
        } finally {
            await assert.rejects(run("git", ["never"]), { name: "AbortError" });
            await tidy(() => run("git", ["unlock"]));
        }
    };
    const glint = await startGlint({
        plugin: plugin({ commands: { do: command } }),
        manifest: { commands: [{ label: "Do", call: "do" }], may: [{ run: ["git"] }] },
        programs,
        files: FILES,
    });
    for (const ends of [(page) => (page.stop(), page.done), (page) => page.close()]) {
        const page = glint.begin("Do", FOLDER);
        await page.until(() => page.texts.length);
        await ends(page);
        assert.deepEqual([glint.has("D:\\Work\\unlock"), glint.has("D:\\Work\\never")], [true, false]);
        glint.remove("D:\\Work\\unlock");
    }
});

test("a folder that the person picked is the plugin's until it is taken away", async () => {
    const may = [{ read: "picked" }, { write: "picked" }];
    const { made } = await does(
        async () => {
            const picked = await folders.pick("Where are they?");
            const none = await folders.pick();
            await picked.inside("d.txt").write("d");
            const names = (await picked.list()).map(({ name }) => name);
            const all = (await folders.all()).map(({ path }) => path);
            await folders.forget(picked);
            const gone = await itemAt(`${picked.path}\\c.txt`).then(undefined, ({ name }) => name);
            return { none, names, all, gone };
        },
        { may, picks: ["D:\\Other", null] },
    );
    assert.deepEqual(made, { none: null, names: ["c.txt", "d.txt"], all: ["D:\\Other"], gone: "Refused" });
});

test("a file that the person picks is the plugin's, and nothing beside it", async () => {
    const { made } = await does(
        async () => {
            const picked = await files.pick("Which logo?", ["txt"]);
            const beside = await itemAt("D:\\Work\\a.txt").catch(({ name }) => name);
            const all = [await files.all(), await folders.all()].map((items) => items.map(({ path }) => path));
            await files.forget(picked);
            return [await files.pick(), picked.name, beside, all, (await files.all()).length];
        },
        { may: [{ read: "picked" }], paths: [], picked: ["D:\\Work\\Old"], picks: ["D:\\Other\\c.txt", null] },
    );
    assert.deepEqual(made, [null, "c.txt", "Refused", [["D:\\Other\\c.txt"], ["D:\\Work\\Old"]], 0]);
    const asks = () => files.pick();
    await assert.rejects(
        does(asks, { may: [{ read: "picked" }], picks: [FOLDER] }),
        /asks for a file: D:\\Work is none/,
    );
    await assert.rejects(does(asks, { may: [{ read: "picked" }] }), /the test has none in `picks`/);
});

const MAY_PLAN = [{ read: "chosen" }, { plan: true }];

test("what is planned is done once the person agrees", async () => {
    const steps = (folder) => [
        { recycle: `${folder.path}\\a.txt` },
        { move: `${folder.path}\\Old`, to: `${folder.path}\\New\\2026` },
        { copy: `${folder.path}\\c.txt`, to: folder },
        { rename: `${folder.path}\\c.txt`, to: "d.txt" },
    ];
    const work = async (folder) => (await plan("Tidy up", steps(folder))).length;
    const files = { ...FILES, "D:\\Work\\c.txt": "c" };
    const agreed = await does(work, { may: MAY_PLAN, files });
    assert.equal(agreed.made, 4);
    assert.deepEqual(agreed.glint.paths.sort(), [
        "D:\\Other\\c.txt",
        "D:\\Work\\New\\2026\\Old\\b.txt",
        "D:\\Work\\c (2).txt",
        "D:\\Work\\d.txt",
    ]);
    const not = await does(work, { may: MAY_PLAN, files, agrees: () => false });
    assert.equal(not.made, 0);
    assert.deepEqual(not.glint.paths.sort(), Object.keys(files).sort());
    assert.equal(not.glint.plans[0].title, "Tidy up");
    const may = MAY_PLAN.slice(0, 1);
    await assert.rejects(does(work, { may, files }), /nothing in "may" lets the plugin have a `plan`/);
});

test("the person can leave steps of a plan out", async () => {
    const names = ["a.txt", "b.txt", "c.txt"];
    const work = async (folder) => {
        const done = await plan(
            "Remove them",
            (await folder.list()).map((item) => ({ recycle: item })),
        );
        return done.map(({ recycle }) => recycle.name);
    };
    const all = Object.fromEntries(names.map((name) => [`D:\\Work\\${name}`, name]));
    const { made, glint } = await does(work, { may: MAY_PLAN, files: all, agrees: () => [0, 2] });
    assert.deepEqual([made, glint.paths], [["a.txt", "c.txt"], ["D:\\Work\\b.txt"]]);
});

test("a step is for the item that is there at first, wherever the ones before it put that", async () => {
    const steps = [
        { rename: "D:\\Work\\a.txt", to: "b.txt" },
        { move: "D:\\Work\\Old", to: "D:\\Work\\New" },
        { rename: "D:\\Work\\Old\\b.txt", to: "first.txt" },
        { move: "D:\\Work\\a.txt", to: "D:\\Work\\New" },
    ];
    const { glint } = await does(() => plan("Sort", steps), { may: MAY_PLAN });
    assert.deepEqual(glint.paths.sort(), ["D:\\Other\\c.txt", "D:\\Work\\New\\Old\\first.txt", "D:\\Work\\New\\b.txt"]);
    const into = [{ move: "D:\\Work\\Old", to: "D:\\Work\\Old\\In" }];
    await assert.rejects(
        does(() => plan("Sort", into), { may: MAY_PLAN }),
        /Old: it can't go into itself/,
    );
});

test("nobody is asked for a plan that can't be done", async () => {
    const files = { ...FILES, "D:\\Work\\tool.exe": "" };
    const tried = async (step) => {
        const agrees = () => assert.fail("the person was asked");
        const work = () => plan("Tidy up", [{ recycle: "D:\\Work\\a.txt" }, step]);
        return does(work, { may: MAY_PLAN, files, agrees }).then(undefined, ({ message }) => message);
    };
    const [rename, move] = ["D:\\Work\\a.txt", "D:\\Work\\tool.exe"];
    assert.match(
        await tried({ recycle: "D:\\Other\\c.txt" }),
        /D:\\Other\\c.txt: nothing in "may" lets the plugin read it/,
    );
    assert.match(await tried({ recycle: "D:\\Work\\none.txt" }), /none.txt: it isn't there/);
    for (const to of ["a?.txt", "nul", "a.", ""]) {
        assert.match(await tried({ rename, to }), /nothing can have this name/, to);
    }
    assert.match(await tried({ rename, to: "a.exe" }), /no plugin makes a program of something else/);
    assert.match(await tried({ move, to: "D:\\Other\\New" }), /lets the plugin add anything there/);
    assert.match(await tried({ move, to: "D:\\Work\\a.txt\\New" }), /no folder/);
    const deep = `D:\\Work\\${"n\\".repeat(11)}`;
    assert.match(await tried({ move, to: deep }), /over 10 new folders in one another/);
    const drive = { recycle: "D:\\" };
    await assert.rejects(
        does(() => plan("Tidy up", [drive]), { may: MAY_PLAN, files, paths: ["D:\\"] }),
        /a whole drive can't be part of a plan/,
    );
    const done = await does(() => plan("Name it", [{ rename: move, to: "tool 2.exe" }]), { may: MAY_PLAN, files });
    assert.ok(done.glint.paths.includes("D:\\Work\\tool 2.exe"));
});

test("a plan puts something into a folder that is in one the plugin may add to", async () => {
    const files = { "D:\\Work\\a.jpg": "a", "D:\\Work\\2026\\05\\b.jpg": "b", "D:\\Other\\c.txt": "c" };
    const more = { may: [...MAY_PLAN, { write: "beside" }], files, paths: ["D:\\Work\\a.jpg"] };
    const sorts = (to) => (item) => plan("Sort", [{ move: item, to: item.beside(to) }]);
    const { glint } = await does(sorts("2026\\05"), more);
    assert.ok(glint.has("D:\\Work\\2026\\05\\a.jpg"));
    await assert.rejects(does(sorts("..\\Other"), more), /add anything there|no folder/);
});

test("something is opened as Glint does it, or with a program", async () => {
    const started = [];
    const programs = { code: (args) => void started.push(args) };
    const files = { ...FILES, "D:\\Work\\setup.cmd": "" };
    const command = async ({ open }) => {
        await open("D:\\Work\\a.txt");
        await open(FOLDER, { with: "code", args: ["--line", 5] });
        await open("D:\\Work\\setup.cmd", { with: "code" });
        await assert.rejects(open("D:\\Work\\setup.cmd"), /to open it is to run it/);
        await assert.rejects(open("D:\\Other\\c.txt", { with: "code" }), Refused);
        await assert.rejects(open(FOLDER, { with: "cmd" }), /cmd: nothing in "may" lets the plugin run it/);
    };
    const glint = await startGlint({
        plugin: plugin({ commands: { do: command } }),
        manifest: { commands: [{ label: "Do", call: "do" }], may: [{ read: "chosen" }, { run: ["code"] }] },
        programs,
        files,
    });
    await glint.run("Do", FOLDER);
    assert.deepEqual(glint.opened, ["D:\\Work\\a.txt", FOLDER, "D:\\Work\\setup.cmd"]);
    assert.deepEqual(started, [["--line", "5", FOLDER], ["D:\\Work\\setup.cmd"]]);
});

test("a web address is opened, and something shown where it is", async () => {
    const asked = [];
    const agrees = ({ address }) => {
        asked.push(address);
        return !address.includes("bad");
    };
    const command = async ({ items: [item], open, reveal }) => {
        await open("https://github.com/a?b#c");
        await open("https://other.example/x");
        await open("http://bad.example");
        // Nobody else reads what goes to a server that the plugin may reach, but for this.
        await open("http://github.com/plain");
        await open("http://nas.local:8080/files");
        await reveal(item);
        await assert.rejects(reveal("D:\\Other\\c.txt"), Refused);
    };
    const glint = await startGlint({
        plugin: plugin({ commands: { do: command } }),
        manifest: {
            commands: [{ label: "Do", call: "do" }],
            may: [{ read: "chosen" }, { reach: ["github.com"] }, { reach: "added" }],
        },
        files: FILES,
        servers: ["http://nas.local:8080"],
        agrees,
    });
    await glint.run("Do", "D:\\Work\\a.txt");
    assert.deepEqual(asked, ["https://other.example/x", "http://bad.example/", "http://github.com/plain"]);
    assert.deepEqual(glint.opened, [
        "https://github.com/a?b#c",
        "https://other.example/x",
        "http://github.com/plain",
        "http://nas.local:8080/files",
    ]);
    assert.deepEqual(glint.revealed, ["D:\\Work\\a.txt"]);
});

test("a folder that the plugin may only put something in is shown, and no file there", async () => {
    const command = async ({ items: [item], reveal }) => {
        const made = await item.beside("b.txt").write("b");
        await reveal(made);
        await reveal(FOLDER);
        await assert.rejects(reveal(item), /lets the plugin open it/);
    };
    const glint = await startGlint({
        plugin: plugin({ commands: { do: command } }),
        manifest: { commands: [{ label: "Do", call: "do" }], may: [{ write: "beside" }] },
        files: FILES,
    });
    await glint.run("Do", "D:\\Work\\a.txt");
    assert.deepEqual(glint.revealed, ["D:\\Work\\b.txt", FOLDER]);
});

test("a plugin does something in the window only for what somebody waits for", async () => {
    const refusal = /that is for a function that somebody waits for/;
    const heard = [];
    const tries = async (does) =>
        heard.push(
            await does().then(
                () => "done",
                ({ message }) => refusal.test(message),
            ),
        );
    const glint = await startGlint({
        plugin: plugin({
            previews: {
                show: async ({ item, open, copy }) => {
                    await tries(() => open(item));
                    return ui.button("Open", () => tries(() => open(item)).then(() => tries(() => copy("a"))));
                },
            },
            commands: {
                many: async ({ copy }) => {
                    for (let at = 0; at < 11; at += 1) await tries(() => copy(`${at}`));
                },
            },
        }),
        manifest: {
            previews: [{ label: "Show", call: "show" }],
            commands: [{ label: "Many", call: "many" }],
            may: [{ read: "chosen" }],
        },
        files: FILES,
    });
    const page = await glint.preview("Show", "D:\\Work\\a.txt");
    assert.deepEqual([heard.splice(0), glint.opened], [[true], []]);
    await page.press("Open");
    assert.deepEqual([heard.splice(0), glint.opened, glint.copied], [["done", "done"], ["D:\\Work\\a.txt"], ["a"]]);
    await glint.run("Many");
    assert.deepEqual([heard.filter((how) => how === "done").length, heard.at(-1)], [10, true]);
});

test("thumbnails are drawn anew for something that the person has done", async () => {
    const glint = await startGlint({
        plugin: plugin({
            previews: {
                show: async () => {
                    await assert.rejects(renewThumbnails(), /that is for a function that somebody waits for/);
                    return ui.switch("Edges", false, { change: () => renewThumbnails() });
                },
            },
        }),
        manifest: { previews: [{ label: "Show", call: "show" }], may: [{ read: "chosen" }] },
        files: FILES,
    });
    const page = await glint.preview("Show", "D:\\Work\\a.txt");
    assert.equal(glint.renewals, 0);
    await page.fill("Edges", true);
    assert.equal(glint.renewals, 1);
    await assert.rejects(renewThumbnails(), /Nobody can be asked now/);
});

test("the person is asked for nothing that the plugin can't have", async () => {
    await assert.rejects(
        does(() => folders.pick(), { picks: ["D:\\Other"] }),
        /nothing in "may" is about what is "picked"/,
    );
    await assert.rejects(
        does(() => servers.add("https://a.example"), { may: [{ reach: ["b.example"] }] }),
        /nothing in "may" is about "added" servers/,
    );
});

test("the person is asked only where they look at something", async () => {
    let asked;
    const glint = await startGlint({
        plugin: plugin({ search: { ask: async () => void (asked = await folders.pick().catch((error) => error)) } }),
        manifest: { search: [{ call: "ask" }] },
        picks: [FOLDER],
        files: FILES,
    });
    await glint.search("a");
    assert.match(asked.message, /Nobody can be asked now/);
});

test("a secret is kept apart from what else the plugin keeps", async () => {
    const work = async () => {
        const before = await secrets.get("key");
        await secrets.set("key", null);
        await secrets.set("other", "o");
        return before;
    };
    const { made, glint } = await does(work, { secrets: { key: "k" } });
    assert.equal(made, "k");
    assert.deepEqual([[...glint.secrets], [...glint.stored]], [[["other", "o"]], []]);
});

test("files are found by their names and types", async () => {
    const files = {
        "D:\\Work\\package.json": "{}",
        "D:\\Work\\App.sln": "",
        "D:\\Work\\node_modules\\x\\package.json": "{}",
        "D:\\Work\\src\\main.ts": "",
        "D:\\Work\\src\\Main.TS.txt": "",
        "D:\\Work\\System": { data: null, fails: "access is denied" },
        "D:\\Work\\System\\a.md": "",
        "D:\\Work\\Link": { data: null, isLink: true },
    };
    const { made } = await does(
        async (folder) => {
            const found = async (what) => {
                const paths = [];
                for await (const item of find(folder, what)) paths.push(item.path.slice(FOLDER.length + 1));
                return paths;
            };
            const first = [];
            for await (const { name } of find(folder)) {
                first.push(name);
                break;
            }
            const missed = [];
            const noted = (folder, error) => missed.push([folder.name, error.message]);
            return {
                missed: [await found({ types: ["md"], missed: noted }), missed],
                named: await found({ names: ["PACKAGE.json", "*.sln"], skip: ["node_*"] }),
                typed: await found({ types: ["ts"] }),
                both: await found({ names: ["src"], types: ["sln"] }),
                first,
            };
        },
        { may: [{ read: "chosen" }], files },
    );
    assert.deepEqual(made, {
        missed: [[], [["System", "System: access is denied"]]],
        named: ["package.json", "App.sln"],
        typed: ["src\\main.ts"],
        both: ["App.sln", "src"],
        first: ["package.json"],
    });
});
