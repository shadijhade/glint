// Files as a plugin has them, and what it may do with them in a test: the same as in Glint
// (`crates/glint-core/src/plugins/files.rs`).

import assert from "node:assert/strict";
import { test } from "node:test";
import { Refused, app, find, itemAt, itemsAt, plugin, temporaryFolder, ui } from "../glint.js";
import { startGlint } from "../test.js";

const FILES = {
    "D:\\Work\\a.txt": "Hello",
    "D:\\Work\\b.json": '{"n":1}',
    "D:\\Work\\Photos\\c.jpg": new Uint8Array([1, 2, 3]),
    "D:\\Work\\Photos\\Old\\d.jpg": { data: "d", modified: Date.UTC(2020, 1, 2) },
    "C:\\Users\\You\\AppData\\Roaming\\Code\\storage.json": "[]",
    "C:\\Users\\You\\AppData\\Roaming\\Code\\other.json": "[]",
};

const READS = { read: "chosen", why: "Reads them" };
const ADDS = { write: "beside", why: "Adds a file" };
const WRITES = { write: "chosen", why: "Writes them" };

/** What `run` makes of the items at `paths` with these permissions, and Glint after it. */
async function has(may, paths, run, files = FILES) {
    let made;
    const commands = { run: async ({ items }) => void (made = await run(...items)) };
    const manifest = { commands: [{ label: "Run", call: "run" }], may };
    const glint = await startGlint({ plugin: plugin({ commands }), manifest, files });
    await glint.run("Run", ...paths);
    return { made, glint };
}

/** Awaits that `run` is refused, in the plugin or as the test of a plugin sees it. */
const refused = (run) => assert.rejects(run, /nothing in "may" lets|no plugin writes (programs|what Windows)/);

test("an item has its name, its type and what is in it", async () => {
    const { made } = await has(
        [READS],
        ["D:/Work/a.txt", "D:\\Work\\b.json", "D:\\Work"],
        async (text, json, folder) => [
            [text.name, text.stem, text.type, text.size, text.isFolder, await text.text(), `${text}`],
            await json.json(),
            [folder.name, folder.stem, folder.type, folder.isFolder],
        ],
    );
    assert.deepEqual(made, [["a.txt", "a", "txt", 5, false, "Hello", "a.txt"], { n: 1 }, ["Work", "Work", "", true]]);
});

test("an item says that it is hidden, and that only the web has what is in it", async () => {
    const files = { "D:\\a.txt": { data: "a", isHidden: true }, "D:\\b.txt": { data: "b", isOnline: true } };
    const about = ({ isHidden, isOnline }) => [isHidden, isOnline];
    const { made } = await has(
        [READS],
        Object.keys(files),
        async (a, b) => [about(a), about(b), await b.text()],
        files,
    );
    assert.deepEqual(made, [[true, false], [false, true], "b"]);
    // To see it isn't to download it.
    const glint = await startGlint({
        plugin: plugin({ columns: { first: (item) => item.text() } }),
        manifest: { columns: [{ label: "First", call: "first" }], may: [{ read: "shown", why: "Reads them" }] },
        files,
    });
    assert.deepEqual(await glint.columns("D:\\a.txt"), { First: "a" });
    assert.deepEqual(await glint.columns("D:\\b.txt"), { First: null });
    assert.match(String(glint.log[0]), /would have to be downloaded/);
});

test("an item says where it is, seen from a folder", async () => {
    const files = { "D:\\a.txt": "", "D:\\Work\\Old\\b.txt": "", "D:\\Workshop\\c.txt": "" };
    const { made } = await has(
        [READS],
        ["D:\\", "D:\\Work", ...Object.keys(files)],
        (drive, folder, ...items) => [
            [drive.path, drive.name, drive.parent],
            ...[drive, folder, "d:\\work\\"].map((from) => items.map((item) => item.within(from))),
        ],
        files,
    );
    assert.deepEqual(made, [
        ["D:\\", "D:\\", ""],
        ["a.txt", "Work\\Old\\b.txt", "Workshop\\c.txt"],
        ["", "Old\\b.txt", ""],
        ["", "Old\\b.txt", ""],
    ]);
});

test("two names of one file are told from two files", async () => {
    const files = { "D:\\a.txt": "same", "D:\\b.txt": { sameAs: "D:\\a.txt" }, "D:\\c.txt": "same" };
    const { made } = await has(
        [READS],
        Object.keys(files),
        async (...items) => {
            const [a, b, c] = await Promise.all(items.map((item) => item.identity()));
            return [a.id === b.id, a.id === c.id, a.links, c.links, await items[1].text()];
        },
        files,
    );
    assert.deepEqual(made, [true, false, 2, 1, "same"]);
});

test("what can't be read or leads elsewhere says so", async () => {
    const files = {
        "D:\\Work\\a.txt": { data: "a", fails: "Access is denied" },
        "D:\\Work\\Shut": { data: null, fails: "Access is denied" },
        "D:\\Work\\Link": { data: null, isLink: true },
    };
    const { made } = await has(
        [READS],
        ["D:\\Work"],
        async (folder) => {
            const why = (does) => does.then(undefined, ({ name, message }) => [name, message]);
            const [text, shut, link] = await folder.list();
            const missed = [];
            for await (const _ of folder.walk({ missed: ({ name }) => missed.push(name) }));
            return [link.isLink, missed, await why(text.text()), await why(shut.list()), (await why(link.list()))[0]];
        },
        files,
    );
    const denied = (name) => ["Error", `${name}: Access is denied`];
    assert.deepEqual(made, [true, ["Shut"], denied("a.txt"), denied("Shut"), "Refused"]);
});

test("a type is what comes after the last dot, if there is a name before it", async () => {
    const files = { "D:\\a.TAR.GZ": "", "D:\\.gitignore": "", "D:\\README": "", "D:\\v1.2\\": null };
    const { made } = await has(
        [READS],
        Object.keys(files),
        (...items) => items.map(({ stem, type }) => [stem, type]),
        files,
    );
    assert.deepEqual(made, [
        ["a.TAR", "gz"],
        [".gitignore", ""],
        ["README", ""],
        ["v1.2", ""],
    ]);
});

test("a text is read by the mark it begins with", async () => {
    const files = {
        "D:\\8": "\ufeffäö",
        "D:\\16": new Uint8Array([0xff, 0xfe, 0xe4, 0]),
        "D:\\16be": new Uint8Array([0xfe, 0xff, 0, 0xe4]),
        "D:\\old": new Uint8Array([0xe4]),
    };
    const read = (...items) =>
        Promise.all(items.map((item) => item.text(item.name === "old" ? "windows-1252" : undefined)));
    assert.deepEqual((await has([READS], Object.keys(files), read, files)).made, ["äö", "ä", "ä", "ä"]);
});

test("a large file is read whole, in parts, and piece by piece", async () => {
    const data = new Uint8Array(9_000_000).map((_, at) => at % 251);
    const files = { "D:\\large": data };
    const { made } = await has(
        [READS],
        ["D:\\large"],
        async (item) => [
            await item.bytes(),
            await item.bytes(4_000_000, 2),
            await item.bytes(8_999_999),
            await item.bytes(9_000_000),
            await Array.fromAsync(item.stream()),
        ],
        files,
    );
    const [whole, middle, end, beyond, parts] = made;
    assert.equal(Buffer.compare(whole, data), 0);
    assert.deepEqual([...middle], [...data.subarray(4_000_000, 4_000_002)]);
    assert.deepEqual([...end], [data.at(-1)]);
    assert.equal(beyond.length, 0);
    assert.equal(Buffer.compare(Buffer.concat(parts), data), 0);
    // What is packed in one can be a thousand times as large.
    assert.equal(Math.max(...parts.map(({ length }) => length)), 64 << 10);
});

test("a text is read line by line, in whatever parts it comes", async () => {
    const text = "a\r\nb\n\ncä漢\rd\r\n\r";
    const lines = ["a", "b", "", "cä漢", "d", ""];
    const wide = Uint8Array.from([
        0xff,
        0xfe,
        ...new Uint8Array(Uint16Array.from([..."a\r\nb"], (c) => c.charCodeAt(0)).buffer),
    ]);
    const files = { "D:\\utf8": `\ufeff${text}`, "D:\\utf16": wide, "D:\\end": "a\nb", "D:\\none": "" };
    const command = async ({ items }) => {
        for (const item of items) {
            read[item.name] = { lines: await Array.fromAsync(item.lines()), text: "" };
            for await (const part of item.texts()) read[item.name].text += part;
        }
    };
    const read = {};
    for (const partSize of [1, 2, 3, 5, undefined]) {
        const manifest = { commands: [{ label: "Read", call: "read" }], may: [READS] };
        const glint = await startGlint({ plugin: plugin({ commands: { read: command } }), manifest, files, partSize });
        await glint.run("Read", ...Object.keys(files));
        assert.deepEqual(read, {
            utf8: { lines, text },
            utf16: { lines: ["a", "b"], text: "a\r\nb" },
            end: { lines: ["a", "b"], text: "a\nb" },
            none: { lines: [], text: "" },
        });
        assert.equal(glint.reads["D:\\end"], 10, "each time its mark first, and then all of it");
    }
});

test("a line can be as long as its file", async () => {
    const long = "0123456789".repeat(1_000_000);
    const files = { "D:\\long": `${long}\nend` };
    const { made } = await has([READS], ["D:\\long"], (item) => Array.fromAsync(item.lines()), files);
    assert.deepEqual([made.length, made[0] === long, made[1]], [2, true, "end"]);
});

test("a part of a file that there can't be is a mistake", async () => {
    const tries = async (item) => {
        const why = async (does) => does().then(undefined, ({ name, message }) => `${name}: ${message}`);
        return Promise.all([
            why(() => item.bytes(NaN, 4)),
            why(() => item.bytes(-1)),
            why(() => item.bytes(0, 1.5)),
            why(() => item.hash(2, -2)),
            why(async () => item.stream(0.5)),
            why(() => item.bytes(0, 0).then(({ length }) => Promise.reject(new Error(`${length} bytes`)))),
        ]);
    };
    const { made } = await has([READS], ["D:\\Work\\a.txt"], tries);
    assert.deepEqual(made, [
        "RangeError: No part of a file begins at NaN and has 4 bytes",
        "RangeError: No part of a file begins at -1 and has Infinity bytes",
        "RangeError: No part of a file begins at 0 and has 1.5 bytes",
        "RangeError: No part of a file begins at 2 and has -2 bytes",
        "RangeError: No part of a file begins at 0.5 and has Infinity bytes",
        "Error: 0 bytes",
    ]);
});

test("a function of the plugin gets an item without a command", async () => {
    const manifest = { may: [READS] };
    const glint = await startGlint({ plugin: plugin({}), manifest, files: FILES });
    const item = glint.item("D:\\Work\\a.txt");
    assert.deepEqual([item.name, await item.text(), item.beside("b.txt").path], ["a.txt", "Hello", "D:\\Work\\b.txt"]);
    assert.throws(() => glint.item("D:\\none"), /There is nothing at D:\\none/);
});

test("a test calls a function of the plugin itself, and what goes on after its call may do nothing", async () => {
    const READS_MORE = { read: ["%APPDATA%/app/list.txt"], why: "Knows the list" };
    const list = "C:\\Users\\You\\AppData\\Roaming\\app\\list.txt";
    const reads = async () => (await itemsAt("%APPDATA%/app/list.txt"))[0].text();
    let late;
    const text = async () => {
        late = new Promise((resume) => setTimeout(resume, 5)).then(reads);
        late.catch(() => {});
        return reads();
    };
    const manifest = { columns: [{ label: "Text", call: "text" }], may: [READS_MORE] };
    const files = { ...FILES, [list]: "a" };
    const glint = await startGlint({ plugin: plugin({ columns: { text } }), manifest, files });
    assert.equal(await reads(), "a");
    assert.deepEqual(await glint.columns("D:\\Work\\a.txt"), { Text: "a" });
    await assert.rejects(late, Refused);
    assert.equal(await reads(), "a");
});

test("files are dropped on a page, which has a function for each kind", async () => {
    const own = plugin({
        commands: {
            read: ({ items: [item], show }) => {
                let says = "";
                const reads = async (dropped, { signal }) => {
                    signal.throwIfAborted();
                    says = (await Promise.all([item, ...dropped].map((item) => item.text()))).join();
                };
                show(() => [
                    says,
                    ui.dropped("Count them", (dropped) => void (says = String(dropped.length)), { types: ["PNG"] }),
                    ui.dropped("Read them", reads),
                ]);
            },
        },
    });
    const files = { "C:\\a.txt": "a", "D:\\b.txt": "b", "D:\\c.png": "c", "D:\\d.png": "d" };
    const may = [{ read: "chosen", why: "To read them" }];
    const manifest = { commands: [{ label: "Read", call: "read" }], may };
    const glint = await startGlint({ plugin: own, manifest, files });
    const page = await glint.run("Read", "C:\\a.txt");
    await page.drop("D:\\b.txt");
    assert.deepEqual(page.texts, ["a,b"]);
    await page.drop("D:\\b.txt", "D:\\c.png", "D:\\d.png");
    assert.deepEqual(page.texts, ["2"]);
});

test("a folder is walked to its last file", async () => {
    const { made } = await has([READS], ["D:\\Work"], async (folder) => {
        const names = [];
        for await (const item of folder.walk()) names.push(item.name);
        return [names, (await folder.list()).length];
    });
    assert.deepEqual(made, [["a.txt", "b.json", "Photos", "c.jpg", "Old", "d.jpg"], 3]);
});

test("new files go beside the chosen ones, by a name that is free", async () => {
    const { glint, made } = await has([READS, ADDS], ["D:\\Work\\a.txt"], async (item) => {
        const first = await item.beside(`${item.stem}.txt`).write("again");
        const folder = await item.beside("Photos").makeFolder();
        // What it made itself is its own.
        await folder.inside("in.txt").write(["in ", new TextEncoder().encode("it")]);
        await first.replace("changed");
        return [first.name, folder.name, await first.text()];
    });
    assert.deepEqual(made, ["a (2).txt", "Photos (2)", "changed"]);
    assert.equal(glint.text("D:\\Work\\a.txt"), "Hello");
    assert.equal(glint.text("D:\\Work\\Photos (2)\\in.txt"), "in it");
});

test("a name that comes out of a sentence loses its marks", async () => {
    const { glint } = await has([ADDS], ["D:\\Work\\a.txt"], async (item) => {
        app.isRightToLeft = true;
        await item.beside("Copy of \u202aa.txt\u202c").write("b");
        app.isRightToLeft = false;
    });
    assert.equal(glint.text("D:\\Work\\Copy of a.txt"), "b");
});

test("new files go into the chosen folders too, and never over what is there", async () => {
    const { glint, made } = await has([READS, ADDS], ["D:\\Work\\Photos"], async (folder) => {
        const old = await itemAt("D:\\Work\\Photos\\Old\\d.jpg");
        const added = await old.beside("d.jpg").write("new", { modified: old.modified });
        await refused(old.replace(""));
        await folder.beside("Photos.zip").write("zip");
        return [added.path, added.modified.getTime()];
    });
    assert.deepEqual(made, ["D:\\Work\\Photos\\Old\\d (2).jpg", Date.UTC(2020, 1, 2)]);
    assert.ok(glint.has("D:\\Work\\Photos.zip"));
});

test("what a stranger sent is written as a download", async () => {
    const { glint } = await has([ADDS], ["D:\\Work\\a.txt"], async (item) => {
        await item.beside("Offer.docx").write("offer", { downloaded: true });
        await item.beside("Notes.txt").write("own");
    });
    assert.deepEqual(glint.downloads, ["D:\\Work\\Offer.docx"]);
});

test("a temporary folder is gone once the page is closed", async () => {
    let path;
    const commands = {
        async run({ show }) {
            const folder = await temporaryFolder();
            path = (await folder.inside("a.txt").write("a")).path;
            show("There it is");
        },
    };
    const glint = await startGlint({
        plugin: plugin({ commands }),
        manifest: { commands: [{ label: "Run", call: "run" }] },
    });
    const page = await glint.run("Run");
    assert.equal(glint.text(path), "a");
    await page.close();
    assert.deepEqual(glint.paths, []);
});

test("a file that is whole when somebody stops the function is there, and the plugin knows it", async () => {
    let made;
    const commands = {
        async run({ items: [item], signal }) {
            const data = (async function* () {
                yield "whole";
            })();
            made = await item.beside("new.txt").write(data);
            signal.throwIfAborted();
        },
    };
    const glint = await startGlint({
        plugin: plugin({ commands }),
        manifest: { commands: [{ label: "Run", call: "run" }], may: [READS, ADDS] },
        files: FILES,
    });
    const page = glint.begin("Run", "D:\\Work\\a.txt");
    // As the file comes to its place, the person presses Stop.
    while (!glint.has("D:\\Work\\new.txt")) await null;
    page.stop();
    await page.done;
    assert.deepEqual([made?.name, glint.log], ["new.txt", []]);
});

test("a file is written from whatever holds it", async () => {
    const bytes = new TextEncoder().encode("bytes");
    async function* made() {
        // The same memory for each part, as many writers do it.
        const part = new Uint8Array(1);
        for (const byte of bytes) {
            part[0] = byte;
            yield part;
        }
    }
    const all = [
        bytes,
        bytes.buffer.slice(0),
        new DataView(bytes.buffer.slice(0)),
        new Blob([bytes]),
        new Blob([bytes]).stream(),
        made(),
        ["by", "tes"],
    ];
    const { glint } = await has([READS, ADDS], ["D:\\Work\\a.txt"], async (item) => {
        for (const [number, data] of all.entries()) await item.beside(`${number}`).write(data);
        await item.beside("large").write(new Uint8Array(9_000_000).fill(7));
        await item.beside("empty").write("");
    });
    for (const number of all.keys()) assert.equal(glint.text(`D:\\Work\\${number}`), "bytes", `${number}`);
    assert.equal(glint.bytes("D:\\Work\\large").length, 9_000_000);
    assert.equal(glint.bytes("D:\\Work\\empty").length, 0);
});

test("nothing is left of a file that didn't become whole", async () => {
    const run = has([READS, ADDS], ["D:\\Work\\a.txt"], async (item) => {
        const parts = (async function* () {
            yield "half";
            throw new Error("The other half is gone");
        })();
        await assert.rejects(item.beside("new.txt").write(parts), /The other half is gone/);
    });
    assert.deepEqual((await run).glint.paths, Object.keys(FILES));
});

test("what no permission lets through is refused", async () => {
    const at = ["D:\\Work\\a.txt"];
    await refused(has([], at, (item) => item.text()));
    await refused(has([READS], at, () => itemAt("D:\\Work\\b.json")));
    await refused(has([READS], at, (item) => item.beside("new.txt").write("")));
    await refused(has([READS, ADDS], at, (item) => item.replace("")));
    await refused(has([READS, ADDS], at, (item) => item.beside("b.json").write("", { over: true })));
    await refused(has([READS, WRITES], at, (item) => item.beside("new.txt").write("")));
    await refused(has([READS, ADDS], at, (item) => item.beside("new.exe").write("")));
    await refused(has([READS, ADDS], at, (item) => item.beside("opencode.json").write("{}")));
    await refused(has([READS, ADDS], at, (item) => item.beside(".env").makeFolder()));
    const { glint } = await has([READS, WRITES], [...at, "D:\\Work\\Photos"], async (item, folder) => {
        await item.replace("Bye");
        await folder.inside("new.txt").write("in the chosen folder");
        await folder.inside("c.jpg").write("over it", { over: true });
    });
    assert.deepEqual(
        ["a.txt", "Photos\\new.txt", "Photos\\c.jpg"].map((name) => glint.text(`D:\\Work\\${name}`)),
        ["Bye", "in the chosen folder", "over it"],
    );
});

test("what lies beside a chosen file is read with a right of its own, and nothing further down", async () => {
    const beside = { read: "beside", why: "Reads what the file names" };
    const { made } = await has([READS, beside], ["D:\\Work\\a.txt"], async (item) => {
        const next = await itemAt(item.beside("b.json"));
        const [photo] = await (await itemAt(item.beside("Photos"))).list();
        await refused(itemAt(item.beside("Photos/Old/d.jpg")));
        await refused((await itemAt(item.beside("Photos"))).total());
        await refused(Array.fromAsync(find(await itemAt(item.parent))));
        await refused(item.beside("new.txt").write(""));
        const none = await itemAt(item.beside("none.txt"));
        return [await next.json(), photo.name, (await photo.bytes()).length, await next.total(), none];
    });
    assert.deepEqual(made, [{ n: 1 }, "c.jpg", 3, { size: 7, files: 1 }, null]);
});

test("what lies beside a file that is only shown is read with both rights", async () => {
    const [shown, beside] = ["shown", "beside"].map((read) => ({ read, why: "Reads it" }));
    const files = { "D:\\a.obj": "", "D:\\a.mtl": "red", "D:\\Maps\\a.txt": "", "D:\\far.mtl": { isOnline: true } };
    const look = async (name, may) => {
        let read;
        const reads = async (item) => {
            read = await (await itemAt(item.beside(name)))?.text();
        };
        const glint = await startGlint({
            plugin: plugin({ thumbnails: { reads } }),
            manifest: { thumbnails: [{ call: "reads", types: ["obj"] }], may },
            files,
        });
        await glint.thumbnail("D:\\a.obj");
        return read;
    };
    const read = await Promise.all(["a.mtl", "Maps/a.txt", "none.mtl"].map((name) => look(name, [shown, beside])));
    assert.deepEqual(read, ["red", "", undefined]);
    // Nobody waits for a download in a list.
    await refused(look("far.mtl", [shown, beside]));
    await refused(look("a.mtl", [shown]));
    await refused(look("a.mtl", [beside]));
});

test("a place that plugin.json names is read, and nothing beside it", async () => {
    const place = "%APPDATA%/*/storage.json";
    const { made } = await has([{ read: [place], why: "Finds projects" }], [], async () => {
        const [item] = await itemsAt(place);
        await refused(itemsAt("%APPDATA%/*/other.json"));
        await refused(itemAt(item.path.replace("storage", "other")));
        return [item.name, await item.json()];
    });
    assert.deepEqual(made, ["storage.json", []]);
});
