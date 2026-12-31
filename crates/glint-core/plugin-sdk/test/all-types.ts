import {
    agents,
    app,
    Exited,
    fetch,
    find,
    folders,
    format,
    itemAt,
    itemsAt,
    looks,
    nearby,
    pictureOf,
    plan,
    plugin,
    renewThumbnails,
    Refused,
    run,
    secrets,
    servers,
    store,
    ui,
    words,
} from "glint";
import type { Agent, AgentTool, Door, Item, LookOption, Marks, Pixels, Said, Sign, Theme, Value } from "glint";
import { startGlint } from "glint/test";

const say = words({
    en: { "{n} files": { one: "{n} file", other: "{n} files" } },
    ar: { "{n} files": { zero: "0", one: "1", two: "2", few: "{n}", many: "{n}", other: "{n}" }, Write: "x" },
    // @ts-expect-error: there has to be a form for the rest
    de: { "{n} files": { one: "{n} Datei" } },
});

interface Found {
    name: string;
    size: number;
    item: Item;
}

export default plugin({
    commands: {
        async first({ items, signal, show, progress, notify, open, copy, close }) {
            const [first] = items;
            if (!first) return;
            const bytes: Uint8Array = await first.bytes(0, 100);
            const head = new DataView((await first.bytes()).buffer);
            for await (const part of first.stream()) bytes.set(part);
            for await (const line of first.lines()) await progress(line.length);
            for await (const part of first.texts("windows-1252")) await progress(part.length);
            for await (const item of first.walk({
                missed: (folder, error) => notify(`${folder.name}: ${error.message}`),
            })) {
                signal.throwIfAborted();
                await progress(1, 2, item.name);
            }
            await progress("Reading");
            const found: Found[] = items.map((item) => ({ name: item.name, size: item.size, item }));
            let quality = 80;
            let kind = "png";
            show(() =>
                ui.page(
                    say("{n} files", { n: items.length }),
                    "A text",
                    found.length > 1 && ui.note("Several", "warn"),
                    ui.text`**${first.name}** of ${items.length}`,
                    ui.facts({ Pages: head.getUint32(28), Changed: first.modified, Size: { size: first.size } }),
                    ui.facts([["Made by", { code: "zip -9" }]]),
                    ui.facts([
                        ["Name", first],
                        ["Long", { duration: 90 }],
                    ]),
                    ui.table(
                        ["Name", { title: "Size", kind: "size" }],
                        [
                            ["a", 1],
                            ["b", 2],
                        ],
                    ),
                    ui.table(
                        [
                            { title: "Name", value: "name" },
                            { title: "Size", value: (row) => ({ size: row.size }) },
                            { title: "Path", kind: "code", value: ({ item }) => item.path },
                        ],
                        found,
                        {
                            pick: "many",
                            open: (row, { picked }) => open(row.item, { with: "code", args: ["--line", 5] }),
                        },
                    ),
                    ui.table([{ title: "Name", value: "name" }], new Set(items)),
                    ui.picture(bytes, "A picture", {
                        drag: (across, down, { signal }) => void (quality += signal.aborted ? 0 : across + down),
                        pan: (across, down, { signal }) => void (quality += signal.aborted ? 0 : across + down),
                        zoom: (times, { across, down, fields }) =>
                            void (quality *= fields.Fast ? times : across + down),
                    }),
                    ui.picture({ data: new Uint8ClampedArray(4), width: 1, height: 1 }),
                    ui.picture(({ isMoving }) => (isMoving ? bytes : pictureOf(bytes).fit(8)), "Either"),
                    ui.progress(1, 2),
                    ui.progress("Reading"),
                    ui.columns("a", [ui.note("b"), "c"]),
                    ui.slider("Quality", quality, { min: 1, max: 100, unit: "%", change: (to) => void (quality = to) }),
                    ui.choice("Kind", kind, ["png", { value: "jpeg", label: "JPEG" }], {
                        change: (to) => void (kind = to),
                    }),
                    ui.choice("Width", 640, [320, 640]),
                    ui.number("Width", null, { unit: "px", change: (to) => void (quality = to ?? 0) }),
                    ui.input("Name", "a", { lines: 3, hint: "Of the file", code: true }),
                    ui.secret("Password", "", { placeholder: "Of the server", change: (to) => void (kind = to) }),
                    ui.switch("Smaller only", true),
                    [
                        ui.button("Write", async ({ fields }) => copy(fields.Name), { main: true, closes: true }),
                        ui.button("Close"),
                    ],
                ),
            );
            await first.beside("a.txt").write("text", { over: true, downloaded: true });
            await first.inside("b").makeFolder();
            const { readable, writable } = new CompressionStream("gzip");
            first.stream().pipeTo(writable);
            await first.beside("a.gz").write(readable);
            await first.replace([new Uint8Array(2), "text"]);
            await first.replace(new Blob(["a"]));
            close();
        },
        second: () => "Only a text",
        third: async ({ items }) => items.length > 0 && ui.note("Something"),
        fourth: () => () => ui.page("Title", "x"),
        // @ts-expect-error: a number is no text
        fifth: () => 5,
        // @ts-expect-error: a page stands alone
        sixth: () => [ui.page("a"), "b"],
        seventh: () => {
            // @ts-expect-error: there is no such key in a row
            ui.table([{ title: "Name", value: "nome" }], [{ name: "a" }]);
            // @ts-expect-error: there is no such tone
            ui.note("a", "loud");
            // Lucide called it "trash-2" once.
            const signs: Sign[] = ["trash", "trash-2"];
            signs.map((icon) => ui.button("a", () => {}, { icon }));
            // @ts-expect-error: there is no such sign
            ui.button("a", () => {}, { icon: "trash-can" });
            // @ts-expect-error: blocks are made by `ui`
            const block: import("glint").Block = { note: "a" };
            return block;
        },
        async eighth({ items: [folder], show }) {
            const { stdout } = await tried(folder!);
            const picked = await folders.pick("Where to?");
            const copies: Item[] = [];
            for await (const item of find(folder!, { names: ["*.png"], types: ["jpg"], skip: ["node_modules"] }))
                copies.push(item);
            const done = await plan(
                "Tidy up",
                copies.map((item) => ({ recycle: item, why: "It is there twice" })),
            );
            await plan(
                "Sort them",
                copies.map((item) => ({ move: item, to: folder!.inside("2026\\05") })),
            );
            const first: string | undefined = done[0]?.why;
            // @ts-expect-error: nothing is deleted for good
            await plan("Tidy up", [{ delete: folder! }]);
            const { size, files } = await folder!.total();
            show([
                ui.table(
                    ["Name", "State"],
                    copies.map((item): Value[] => [item, { chip: "new", tone: "good" }]),
                    {
                        picked: [],
                        group: ([, state]) => String(state),
                        total: files,
                    },
                ),
                ui.table([{ title: "Name", value: (item) => item }], copies, {
                    picked: copies.slice(1),
                    pick: "many",
                    change: (items, { picked }) => void (copies.length = items.length + picked.length),
                }),
                ui.code("-a", "diff"),
                ui.tiles(copies, {
                    picture: (item) => item.picture().fit(200),
                    title: (item) => item.stem,
                    detail: (item) => format.size(item.size),
                    pick: "many",
                    size: "large",
                    ratio: 16 / 9,
                    order: (items) => void copies.splice(0, copies.length, ...items),
                    open: (item) => ui.picture(item),
                    item: (item) => item.beside("b.jpg"),
                    menu: [
                        folder && { label: "Turn", icon: "rotate-cw", press: (item) => ui.picture(item) },
                        {
                            label: "Forget",
                            danger: true,
                            when: ({ isOnline }) => !isOnline,
                            press: (item, { picked, signal }) => void (picked.includes(item) && signal.aborted),
                        },
                    ],
                }),
                ui.table([{ title: "Name", value: ({ name, path }) => ({ file: name, path }) }], copies, {
                    item: ({ path, isFolder, size }) => (isFolder ? { path, isFolder } : size > 0 && path),
                }),
                ui.bars(
                    [
                        ["Pictures", { size }],
                        ["Files", files],
                    ],
                    { most: 10 },
                ),
                ui.compare(
                    copies[0]!,
                    copies[0]!.picture({ page: 2 }).turn(90).put(new Uint8Array(4), 0, 0, 50),
                    "A cat",
                ),
                ui.secret("Password", "", { change: (to) => secrets.set("password", to) }),
                stdout + (first ?? "") + (picked?.parent ?? ""),
            ]);
        },
    },
    previews: {
        // @ts-expect-error: a preview is of one file, and can't close itself
        wrong: ({ items }) => items.length > 0 && "x",
        show: async ({ item, signal }) => (signal.aborted ? "" : ui.picture(item, item.name)),
    },
    places: {
        mine: ({ show, close }) => show(() => ui.button("Close", close, { small: true, icon: "x", keys: "Ctrl+W" })),
        look: async ({ show }) => {
            const { theme, isDark }: { theme: Theme; isDark: boolean } = await looks.now();
            let tab: "colors" | "draw" = "colors";
            const colors: Record<string, string> = await looks.colors(theme, isDark);
            const options: LookOption[] = await looks.options();
            const [idea] = await looks.ideas({ count: 1, seed: 5, colors: Object.values(colors), isDark });
            const wears = async (accent: string) =>
                looks.wear({ ...theme, style: { dark: { accent } } }, { isDark: true });
            show(() => [
                ui.tabs(
                    tab,
                    [
                        { value: "colors", label: "Colors", icon: "palette" },
                        { value: "draw", label: "Draw" },
                    ],
                    (value) => {
                        tab = value;
                    },
                ),
                // @ts-expect-error: no tab has this value
                ui.tabs("other", [{ value: "colors", label: "Colors" }], () => {}),
                ui.dropped("Read it", async ([item]) => console.log(await item?.text()), { types: ["json"] }),
                ui.color("Accent", "#1d4ed8", { change: wears }),
                ui.picture(looks.picture(idea ?? theme, { isDark, shows: "tiles" }), "Idea", {
                    handles: [{ across: 0, down: 1, label: "Accent", color: "#1d4ed8" }],
                    move: (handle, across, down) => console.log(handle, across, down),
                    draw: (line, { begins, ends }) => console.log(line[0]?.[0], begins, ends),
                }),
                ui.tiles(["star"], { picture: (sign) => looks.sign(sign, { theme, color: "#ffffff" }), size: "small" }),
                looks.rows(options.map(({ id }) => id)),
                looks.section("weather"),
                looks.wheel([{ across: 0.75, down: 0.5, light: 0.7, label: "Accent", sets: ["accent"] }], {
                    turns: [0],
                    move: (handle, across, down) => console.log(handle, across, down),
                    relight: (light, { signal }) => console.log(light, signal.aborted),
                }),
                looks.fill("window"),
                looks.readings(),
                looks.blocks(),
                looks.specks(),
                looks.day(),
                looks.places(),
                looks.handles(),
                looks.handles("light"),
                looks.pad("scene"),
                looks.changed(({ signal }) => signal.throwIfAborted()),
                ui.button("Save", async () => console.log(await looks.save(theme, { over: true }))),
                ui.button("Point", async () => console.log((await looks.point())?.options[0])),
            ]);
            // @ts-expect-error: what Glint draws can only be shown
            pictureOf(looks.picture(theme));
        },
        agent: async ({ show }) => {
            let accent = "";
            const tools: AgentTool[] = [
                {
                    name: "set_accent",
                    about: "Sets the accent",
                    takes: { type: "object", properties: { color: { type: "string" } } },
                    does: ({ color }, { agent, signal }) => (signal.aborted ? agent : (accent = color)),
                },
                {
                    name: "see",
                    about: "Shows it",
                    reads: true,
                    does: async () => ({ text: accent, pictures: [new Uint8Array()] }),
                },
                // @ts-expect-error: an agent gets a text
                { name: "wrong", about: "Gives a number", does: () => 5 },
            ];
            const about = "A page that makes themes";
            const { command, args }: Door = await agents.offer({
                about,
                tools,
                changes: (here) => console.log(here[0]),
            });
            const [first]: Agent[] = await agents.found();
            let last: string | undefined;
            const asks = async () => {
                const asked = agents.ask(first?.id ?? "claude", "Make it warmer", { goesOn: last });
                const said: Said[] = [];
                for await (const one of asked) said.push(one);
                for (const { says, does, input } of said as any[]) console.log(says, does, input);
                asked.stop();
                const { id, text }: { id: string; text: string } = await asked;
                last = id;
                show([text, command, ...args]);
            };
            show(() => ui.button("Ask", asks));
        },
    },
    thumbnails: {
        page: (item) => item.picture({ page: 1 }),
        drawn: async (item, { size, signal }) => {
            if (signal.aborted) return;
            return item.size > 5 ? { data: new Uint8Array(size * 4), width: size, height: 1 } : null;
        },
        // @ts-expect-error: only a window draws that
        wrong: () => looks.picture(looks.now().theme),
    },
    columns: {
        lines: async (item, { signal }) => (signal.aborted ? null : (await item.text()).split("\n").length),
        hash: (item) => item.hash(0, 4096),
        // @ts-expect-error: a list is no value
        wrong: () => ["a"],
    },
    marks: {
        state: async (folder): Promise<Marks> => ({
            ".": { text: "main", tone: "info", tip: folder.path },
            "a.txt": "new",
        }),
    },
    search: {
        projects: async (text) => [
            { title: text, open: "C:\\a" },
            { title: "b", detail: "C:\\b", open: (await itemAt("C:\\b"))! },
        ],
    },
});

async function tried(folder: Item) {
    const lines: string[] = [];
    for await (const line of run("git", ["log", "-n", 5], { in: folder }).lines()) lines.push(line);
    try {
        const { code, text, bytes } = await run("ffmpeg", [], {
            input: folder.stream(),
            env: { A: "b" },
            codes: [0, 1],
        });
        const read: Uint8Array = bytes;
        lines.push(text, String(code), String(read.length));
    } catch (error) {
        if (!(error instanceof Exited) || error.code !== 1) throw error;
        lines.push(error.errors);
    }
    const answer: Response = await fetch("https://api.example.com/a", { method: "PUT", body: folder.stream() });
    if (await servers.add("https://files.example.com")) lines.push(...(await servers.all()), await answer.text());
    for (const address of await nearby(8123)) lines.push(await (await fetch(`http://${address}:8123`)).text());
    const token: string | null = await secrets.get("token");
    const pixels: Pixels = await folder
        .picture({ at: 2.5 })
        .crop(0, 0, 10, 10)
        .adjust({ contrast: 5 })
        .sharpen()
        .pixels();
    const { width, pages } = await pictureOf(pixels).on(200, 200, "#ffffff").flip("sideways").size();
    lines.push(`${pages} pages`);
    await folder.inside("a.jpg").write(await pictureOf(folder).resize(width, 5).encode("jpeg", { quality: 80 }));
    await folder.beside("a.mp3").write((path) => run("ffmpeg", ["-i", folder.path, path]), { over: true });
    // @ts-expect-error: Glint doesn't write it
    await pictureOf(folder).encode("webp");
    return { stdout: lines.join() + (token ?? "") };
}

const value: Value = 5n;
await store.set("a", { value: String(value) });
const renews: Promise<void> = renewThumbnails();
const kept = await store.get("a");
const there = await itemAt("C:\\a");
const beside: Item | null = await itemAt(there!.beside("b"));
if (there === null) throw new Refused(kept.value);
for (const item of await itemsAt("%APPDATA%/a.json")) console.log(`${item}`, (await item.json()).name);
console.log(format.number(1.5, 1), format.size(1), format.date(there.modified), format.duration(5), app.language);
console.log(format.date(new Date(), { time: false }), format.date(new Date(), { seconds: true }));
// @ts-expect-error: Glint says it
app.language = "de";

const glint = await startGlint({
    plugin: plugin({}),
    manifest: { commands: [{ label: "Show" }], may: [{ read: "chosen", why: "To show it" }] },
    files: { "C:\\a.txt": "text", "C:\\b\\": null, "C:\\c.bin": { data: new Uint8Array(3), modified: new Date() } },
});
const page = await glint.run("Show", "C:\\a.txt");
await page.press("Write");
await page.fill("Name", "b");
await page.tick(0, 1);
await page.untick(1);
console.log(page.rows[0]?.[0], page.facts.Pages, glint.text("C:\\a.txt"), glint.stored.get("a"));

const more = await startGlint({
    plugin: plugin({}),
    look: { isDark: true, wallpaper: ["#1d4ed8"], points: [null] },
    agents: {
        claude: {
            name: "Claude Code",
            async *does(wish, { call, goesOn }) {
                yield { says: goesOn ?? wish };
                const { text, pictures } = await call("set_accent", { color: "#ff8800" });
                return `${text} ${pictures.length}`;
            },
        },
        codex: { name: "Codex", does: async (wish) => wish },
    },
    manifest: {
        columns: [{ label: "Lines", call: "lines", types: ["txt"] }],
        marks: [{ call: "state" }],
        thumbnails: [{ call: "page", types: ["pdf"] }],
        search: [{ call: "projects" }],
    },
    files: { "C:\\a.jpg": { width: 400, height: 300 } },
    secrets: { token: "t" },
    picked: ["C:\\Work"],
    picks: ["C:\\Other", null],
    encodes: ({ as, width, height }) => `${as}: ${width} × ${height}`,
    partSize: 3,
    servers: ["https://a.example"],
    agrees: ({ steps, address }) => (steps ? steps.length < 5 : address !== "http://bad.example/"),
    programs: {
        git: (args, { folder }) => `${folder} ${args.join(" ")}`,
        ffmpeg: async (args, { read, write }) => {
            write(args.at(-1)!, read(args[1]!));
            return { errors: "no", code: 1 };
        },
    },
    network: async (request) => Response.json(await request.json(), { status: 201 }),
});
const same: boolean = (await more.item("C:\\a.jpg").text()).length === more.reads["C:\\a.jpg"];
const [found] = await more.search("a");
await more.wear(more.look.saved[0] ?? more.look.theme, false);
const looked = await more.preview("Show", "C:\\a.jpg");
await looked.order(1, 0);
await looked.choose(looked.menu(0)[0]!, 0);
await looked.list("tiles").choose("Forget", looked.list("tiles").items.indexOf("C:\\a.jpg"));
await looked.tab("Colors");
await looked.move(0, 0.5, 0.5);
await looked.pan(0.5);
await looked.zoom(2, { across: 0.25 });
await looked.draw([[0, 0.5]], { ends: false });
const { text, pictures } = await more.agents.call("see", {}, { agent: "Cursor" });
await more.agents.goes("Cursor");
console.log(text, pictures[0]?.length, more.agents.tools.see?.about, more.agents.asked[0]?.goesOn);
await (await more.place("Mine")).open(0);
console.log(
    found?.open,
    (await more.columns("C:\\a.jpg")).Lines,
    (await more.marks("C:\\"))["."]?.tone,
    (await more.thumbnail("C:\\a.pdf", { size: 512 }))?.page,
    more.plans[0]?.title,
    more.renewals.toFixed(),
    renews,
);
console.log(looked.ticked, looked.tiles[0]?.title, more.servers, more.secrets.get("token"), same);
