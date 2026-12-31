// The module `glint`: all that the code of a plugin has beside the language itself. Glint carries it, so a plugin
// imports it by its name and has nothing to install.

import type { Sign } from "./signs.d.ts";

export type { Sign };

/**
 * What the file exports that `main` names in plugin.json: `export default plugin({ … })`. Each part has functions, by
 * the names that `"call"` has in plugin.json.
 */
export interface Plugin {
    /** What the commands of the right-click menus do. */
    commands?: Record<string, Shows<Call>>;
    /** What shows a file in the pane beside the files, once the person chooses it there. */
    previews?: Record<string, Shows<Look>>;
    /**
     * A picture of a file, which stands in the place of its icon as it does with photos: where files are tiles, say. It
     * is asked for once somebody sees the file, and needs no more than `size` pixels each way: a larger one is made
     * smaller. What was drawn is kept until the file or the plugin changes, or until {@link renewThumbnails}. The same
     * picture is there in light and in dark, so what is around a thing is best see-through.
     *
     * It is for a plugin that has `"read": "shown"`. One that has `"read": "beside"` too gets what lies next to the file
     * as well, such as the colors of a model, once that is on this PC.
     *
     * Where there is nothing to see, return nothing. The file has what Windows has for it then, and also when the
     * function fails or takes longer than twenty seconds.
     */
    thumbnails?: Record<
        string,
        (item: Item, about: { size: number; signal: AbortSignal }) => Thumbnail | Promise<Thumbnail>
    >;
    /**
     * What shows a page of the plugin's own, which the person opens from the sidebar. It is in a tab, or beside the files
     * with `"beside": true` in plugin.json.
     */
    places?: Record<string, Shows<Stay>>;
    /**
     * What stands in a column of the plugin's: a value for each file or folder. It is asked for once a row is in sight,
     * and for every row once the person sorts by the column. Glint asks again when something in the folder has changed,
     * when a command of the plugin has run, and when the person comes back to Glint. After ten seconds the row stays
     * empty.
     */
    columns?: Record<string, (item: Item, about: { signal: AbortSignal }) => Value | Promise<Value>>;
    /**
     * What marks the files and folders of a folder, by their names there. A mark for "." is that of the folder itself,
     * and stands above its files. It is asked for when the folder is opened, and again when something in it has
     * changed, when a command of the plugin has run, and when the person comes back to Glint.
     */
    marks?: Record<string, (folder: Item, about: { signal: AbortSignal }) => Marks | Promise<Marks>>;
    /** What is found for a text that the person types in Ctrl+K. */
    search?: Record<string, (text: string, about: { signal: AbortSignal }) => Found[] | Promise<Found[]>>;
}

/** Says what a plugin is. */
export function plugin(plugin: Plugin): Plugin;

/**
 * A function that shows something: what it returns is its page. A command that returns nothing just does its work, and
 * Glint shows that something is under way, with a button to stop it, once that takes a while.
 *
 * What it throws, the person reads: `throw new Error("There are no tables in it")`. A fault in the code, such as a
 * `TypeError`, goes to the plugin's log, and the person reads only that the plugin has a fault.
 */
export type Shows<Given extends Showing> = (given: Given) => View | void | Promise<View | void>;

/** What the function of a command gets. */
export interface Call extends Showing {
    /** What the person chose: files, folders or both, as the command is for. */
    items: Item[];
    /** Closes the page. */
    close(): void;
}

/** What the function of a preview gets. */
export interface Look extends Showing {
    /** The file that is shown. */
    item: Item;
}

/** What the function of a place gets. */
export interface Stay extends Showing {
    /** Closes the page. */
    close(): void;
}

/** What each function gets that shows something. */
export interface Showing {
    /**
     * Is aborted once the person stops the function or closes its page. What the plugin asks of Glint ends by itself
     * then, and so does the function that waits for it. Only a long calculation has to look at this, or to say its
     * {@link progress}.
     */
    signal: AbortSignal;
    /**
     * Whether the person sees the page now. One in a tab goes on while another tab is in front of it. One beside the files
     * goes on when they close it while an agent of theirs works for it ({@link agents.ask}). What is new then is something to
     * {@link notify} them of, and beside the files that leads back to the page.
     *
     *     given.isInSight ? show() : given.notify("The theme is there")
     */
    readonly isInSight: boolean;
    /**
     * Shows a page. Give it a function that says how the page looks now: Glint calls it again after each function of
     * the page has run, and so the buttons only have to change the plugin's own variables.
     *
     *     let count = 0;
     *     show(() => [`Pressed ${count} times`, ui.button("Again", () => void (count += 1))]);
     *
     * Without a view, it shows what the last one says now. That is for something that changes while a function runs,
     * and can be called as often as that does: Glint draws the page ten times a second at most.
     *
     * A page that is shown while the command's own function still runs can be used already. So its buttons can change
     * what that function goes on with. They wait only for each other.
     */
    show(view?: View): void;
    /**
     * Says how far the function is: `await progress(3, 10, "a.png")`. When it is awaited, a long calculation can be
     * stopped there.
     */
    progress(done: number, of?: number, text?: string): Promise<void>;
    /** Says what is under way, when nobody knows how long it takes. */
    progress(text: string): Promise<void>;
    /** Tells the person something in a corner of the window, for what is done without a page. */
    notify(text: string): void;
    /**
     * Opens a file in its program or a folder in Glint, for a button that the person pressed. `with` is another program
     * that opens it, one that `"run"` names in plugin.json. It gets the `args` and then the path, and goes on when the
     * plugin is long done.
     *
     *     ui.button("Open in the editor", () => open(folder, { with: "code", args: ["--new-window"] }))
     *
     * A web address opens in the browser: `open("https://github.com")`. When `"reach"` doesn't name its server, Glint
     * shows the person where it leads, and asks first.
     *
     * This, {@link reveal}, {@link copy} and all that asks the person work only in a function that somebody waits for:
     * that of a command, or of a button that was pressed.
     */
    open(what: Item | string, by?: { with: string; args?: readonly (string | number)[] }): Promise<void>;
    /** Shows a file or a folder where it is, in Glint. */
    reveal(what: Item | string): Promise<void>;
    /** Puts a text on the clipboard. */
    copy(text: string): Promise<void>;
}

/**
 * The marks of what is in a folder, by the names there: a word or two each, as "new", or that with more about it. On an
 * item there is room for 12 characters, and for 40 above the files, where the mark called "." stands. A longer one is
 * cut in the middle. The `tip` is shown when somebody points at the mark, and is read out in its place. It has ten
 * lines at most.
 */
export type Marks = Record<string, string | { text: string; tone?: Tone; tip?: string }>;

/** What a plugin finds in Ctrl+K. When the person chooses it, it is opened, or shows a page as a command does. */
export type Found = {
    title: string;
    /** What stands behind the title, in gray. */
    detail?: string;
} & ({ /** A file in its program, or a folder in Glint. */ open: Item | string } | { run: Shows<Stay> });

/** Of what kind something is that stands out. */
export type Tone = "info" | "good" | "warn" | "bad";

// ------------------------------------------------------------------------------------------------------------- Files

/**
 * A file or a folder. What the plugin can do with it is what `"may"` says in plugin.json, and what the person chose.
 */
export interface Item {
    /** Where it is: `C:\Pictures\Cat.JPG`. */
    readonly path: string;
    /** `Cat.JPG`. */
    readonly name: string;
    /** Its name without the type: `Cat`. */
    readonly stem: string;
    /** What stands behind the last dot, in small letters: `jpg`. It is empty for a folder. */
    readonly type: string;
    /** The path of the folder it is in. It is empty for a drive. */
    readonly parent: string;
    /** Its bytes. A folder has 0. */
    readonly size: number;
    /** When it was changed last. */
    readonly modified: Date;
    readonly isFolder: boolean;
    /** Whether it leads to something elsewhere. */
    readonly isLink: boolean;
    /** Whether Windows hides it. */
    readonly isHidden: boolean;
    /**
     * Whether what is in it is only online, as with OneDrive. To read it is to download it. A plugin can do that with
     * what the person chose, but not for a column or a mark.
     */
    readonly isOnline: boolean;

    /** Its bytes: all of them, up to 256 MB, or `length` of them from `at` on. A file that ends before has fewer. */
    bytes(at?: number, length?: number): Promise<Uint8Array<ArrayBuffer>>;
    /**
     * Its text line by line, for files of any size: `for await (const line of item.lines())`. Without an `encoding` it
     * is read as with {@link text}.
     */
    lines(encoding?: string): AsyncIterableIterator<string>;
    /** Its text in parts, for who looks at each character: a part has 64,000 of them at most, and ends anywhere. */
    texts(encoding?: string): AsyncIterableIterator<string>;
    /** Its bytes one part after another, for files of any size: `for await (const part of item.stream())`. */
    stream(at?: number): ReadableStream<Uint8Array<ArrayBuffer>> & AsyncIterable<Uint8Array<ArrayBuffer>>;
    /**
     * Its text. Without an `encoding` (as "windows-1252") it is read as UTF-8, or as UTF-16 when it begins with that
     * mark.
     */
    text(encoding?: string): Promise<string>;
    /** What it says as JSON. */
    json<Json = any>(): Promise<Json>;
    /** What is in the folder. */
    list(): Promise<Item[]>;
    /**
     * All that is in the folder and in the folders below it: `for await (const item of folder.walk())`. It doesn't
     * follow links. A folder that can't be read ends it with an error, unless there is `missed` to tell.
     */
    walk(options?: { missed?(folder: Item, error: Error): void }): AsyncIterableIterator<Item>;
    /** How many bytes there are in all files of the folder and of those below it, and how many files that are. */
    total(): Promise<{ size: number; files: number }>;
    /**
     * The BLAKE3 hash of its bytes, or of `length` of them from `at` on. Files with the same one are the same. Glint
     * calculates it, which is faster than to read the file.
     */
    hash(at?: number, length?: number): Promise<string>;
    /**
     * By what Windows knows a file or a folder. Two with the same `id` are one and the same, though they have two
     * paths, and `links` says how many names it has on its drive. Look at this before one of two "copies" is taken
     * away.
     */
    identity(): Promise<{ id: string; links: number }>;
    /**
     * What there is to see in it: a photo or another picture, a page of a PDF, a TIFF or a GIF (1 unless `page` says
     * another), or how a video looks after `at` seconds. A photo stands as the camera was held, and has the colors of a
     * usual display.
     */
    picture(which?: { page?: number; at?: number }): Picture;

    /** A place for something new in the same folder: `await item.beside("small.png").write(bytes)`. */
    beside(name: string): Place;
    /** A place for something new in this folder. */
    inside(name: string): Place;
    /** Its path from this folder on: `docs\a.txt`. It is empty when it isn't in there. */
    within(folder: Item | string): string;
    /**
     * Writes the file anew. It keeps what is in it until all of `data` is there, so nothing is lost when this fails
     * halfway.
     */
    replace(data: Data | ByProgram, options?: { modified?: Date | number }): Promise<Item>;

    /** Its name. */
    toString(): string;
}

/** Where something new goes. */
export interface Place {
    readonly name: string;
    readonly path: string;
    /**
     * Writes a file there, and gives what came of it. When the name is taken, that is `small (2).png`. With `over`, it
     * takes the place of the file that is there. `modified` says when it was changed last, for a copy of something.
     *
     * Say `downloaded` of what a stranger sent, as the files in a mail. Such a file has Windows' mark for what came from
     * the internet, and Word and Excel run nothing that is in it.
     */
    write(
        data: Data | ByProgram,
        options?: { over?: boolean; modified?: Date | number; downloaded?: boolean },
    ): Promise<Item>;
    /** Makes a folder there. When the name is taken, it is another one, as with a file. */
    makeFolder(): Promise<Item>;
}

/**
 * Has a program write a file: `await item.beside("a.mp3").write((path) => run("ffmpeg", ["-y", "-i", item.path,
 * path]))`. The `path` has the type of the file, and is another one until the function has ended. When it fails, there
 * is no file.
 */
export type ByProgram = (path: string) => PromiseLike<unknown>;

/** Bytes, in whatever they are held. */
export type Bytes = ArrayBuffer | ArrayBufferView<ArrayBufferLike>;

/** What can be written: a text, bytes, or parts that come one after another, as from {@link Item.stream}. */
export type Data = string | Bytes | Blob | ReadableStream | Iterable<string | Bytes> | AsyncIterable<string | Bytes>;

/**
 * Unpacks what was packed with Deflate, as PNG, PDF, ZIP, GZIP and many other formats have it inside. It takes the
 * bytes that `packed` begins with and says how many those are, as others can follow. Of what is cut off or broken it
 * gives all that comes before that.
 *
 * A file that is packed as a whole can be large: read that piece by piece, with {@link Item.stream} and
 * `DecompressionStream`.
 */
export function inflate(
    packed: Uint8Array,
    options?: {
        /**
         * What is around the packed bytes: that of zlib, as in a PNG or a PDF, that of GZIP, or nothing, as in a ZIP.
         */
        format?: "zlib" | "gzip" | "raw";
        /**
         * The most bytes to unpack, as a small file can hold more than there is memory for: 256 MB if nothing is said.
         */
        most?: number;
    },
): {
    bytes: Uint8Array<ArrayBuffer>;
    /** How many of the packed bytes belong to it. */
    length: number;
    /** Whether this is all of it, and the sum behind it is right. */
    isWhole: boolean;
};

/**
 * The item at a path or a place, or `null` when there is none. With `"read": "beside"` that can be what lies next to a
 * file that the person chose: `await itemAt(film.beside(`${film.stem}.srt`))`.
 */
export function itemAt(where: string | Place): Promise<Item | null>;

/** The items at a place that `"read"` names in plugin.json: `await itemsAt("%APPDATA%/Code/storage.json")`. */
export function itemsAt(place: string): Promise<Item[]>;

/**
 * A new folder with nothing in it, for what only the plugin's programs need. It is gone once the page of the command is
 * closed, or once a command without a page has ended.
 */
export function temporaryFolder(): Promise<Item>;

/**
 * Finds what is below a folder, by names in which a `*` stands for any text, by types, or by both. Glint looks through
 * the folders itself, so this is much faster than {@link Item.walk}.
 *
 *     for await (const item of find(folder, { names: ["package.json", "*.sln"], skip: ["node_modules"] })) …
 *
 * What it finds comes in no order. Folders and links are found too, and links aren't followed.
 */
export function find(
    folder: Item,
    options?: {
        names?: readonly string[];
        /** Types as {@link Item.type} has them. */
        types?: readonly string[];
        /** The names of folders in which nothing is looked for. They themselves are found. */
        skip?: readonly string[];
        /** What is called for each folder that can't be read. */
        missed?(folder: Item, error: Error): void;
    },
): AsyncIterableIterator<Item>;

/**
 * Glint didn't do what the plugin asked for: nothing in its `"may"` allows that, or the person didn't choose the item.
 * It has words only for who writes the plugin. The person reads that the plugin has a fault.
 */
export class Refused extends Error {}

/**
 * Whether an error has words for the person, as "a.txt: Access is denied". It hasn't when it comes from a fault in the
 * code, or because the person stopped the function: what goes on after an error should throw such a one again.
 *
 *     for (const item of items) {
 *         try {
 *             await shrink(item);
 *         } catch (error) {
 *             if (!isForPerson(error)) throw error;
 *             failed.push([item, error.message]);
 *         }
 *     }
 */
export function isForPerson(error: unknown): error is Error;

/**
 * Does something that has to be done though the person has stopped the function or closed its page: everything else
 * that a plugin asks of Glint ends then. It has ten seconds for that.
 *
 *     try {
 *         await run("git", ["rebase", "main"], { in: folder });
 *     } catch (error) {
 *         await tidy(() => run("git", ["rebase", "--abort"], { in: folder }));
 *         throw error;
 *     }
 */
export function tidy<Of>(work: () => Of | PromiseLike<Of>): Promise<Of>;

/**
 * Suggests what is to be done with files, for `"plan": true` in plugin.json. Glint shows the person each step, and does
 * them once they agree. They can take it back with Ctrl+Z. It gives the steps that were done.
 *
 * Each step is for something that is there before any of them is done.
 *
 *     const done = await plan("Remove 3 copies", copies.map((item) => ({ recycle: item })));
 */
export function plan<Of extends Step>(title: string, steps: readonly Of[]): Promise<Of[]>;

/**
 * One thing that is done with a file or a folder. The folder that something goes `to` can be a new one, which Glint
 * makes: `{ move: photo, to: folder.inside("2026") }`. It is one that the plugin may read, or in one where it may write
 * something.
 */
export type Step =
    | { recycle: Item | string }
    | { rename: Item | string; to: string }
    | { move: Item | string; to: Item | Place | string }
    | { copy: Item | string; to: Item | Place | string };

/** What the plugin keeps from one time to the next: a thousand values and 10 MB in all. */
export const store: {
    /** What is kept as `key`, or `null`. */
    get<Kept = any>(key: string): Promise<Kept | null>;
    /** Keeps `value` as `key`. It can be all that JSON can. `null` takes away what was kept. */
    set(key: string, value: unknown): Promise<void>;
};

/**
 * Has Glint draw all thumbnails of the plugin's anew, once a setting has changed that they go by. That is for a function
 * that the person waits for.
 *
 *     const change = async (hasEdges) => {
 *         await store.set("edges", hasEdges);
 *         await renewThumbnails();
 *     };
 *     return ui.switch("Edges", (await store.get("edges")) ?? false, { change });
 */
export function renewThumbnails(): Promise<void>;

/**
 * The folders that the person picked for the plugin, for `"picked"` in plugin.json. It can come back to them whenever
 * it runs, until the person takes them away.
 */
export const folders: {
    /** Has the person pick one. It is `null` when they don't. */
    pick(title?: string): Promise<Item | null>;
    /** Those that are there. One on a drive that isn't plugged in comes back with it. */
    all(): Promise<Item[]>;
    forget(folder: Item | string): Promise<void>;
};

/** The same for single files, as a logo or a list. */
export const files: {
    /** Has the person pick one, which can be of these `types`: `files.pick("Which logo?", ["png", "svg"])`. */
    pick(title?: string, types?: readonly string[]): Promise<Item | null>;
    all(): Promise<Item[]>;
    forget(file: Item | string): Promise<void>;
};

// ---------------------------------------------------------------------------------------------------------- Pictures

/**
 * A picture, and what is to be done with it. Each step gives another picture, and nothing is done before one is shown,
 * written or looked at: then Glint does all steps at once.
 *
 *     const small = item.picture().fit(1600).sharpen(20);
 *     await item.beside(`${item.stem}.jpg`).write(await small.encode("jpeg", { quality: 80 }));
 */
export interface Picture {
    /** Makes it smaller, so that it fits into so many pixels. One that fits already stays as it is. */
    fit(width: number, height?: number): Picture;
    /** Makes it as large as this, whatever its shape is. */
    resize(width: number, height: number): Picture;
    /** Takes a part of it, which begins `x` pixels from the left and `y` from the top. */
    crop(x: number, y: number, width: number, height: number): Picture;
    /** Turns it to the right, by 90 degrees or by 180 or 270. */
    turn(degrees: number): Picture;
    /** Swaps its left with its right, or its top with its bottom. */
    flip(way: "sideways" | "upside down"): Picture;
    /** Changes its light and its colors, each from -100 to 100. At 0 it stays as it is. */
    adjust(by: { brightness?: number; contrast?: number; saturation?: number }): Picture;
    /** Makes its edges clearer, from 0 to 100. */
    sharpen(amount?: number): Picture;
    /**
     * Puts it in the middle of a ground that is as large as this, in a color as "#1d4ed8". That is white without one.
     */
    on(width: number, height: number, color?: string): Picture;
    /**
     * Puts another picture over it, `x` pixels from the left and `y` from the top, as `solid` as this from 0 to 100.
     */
    put(picture: Seen, x: number, y: number, solid?: number): Picture;

    /**
     * How large it is in pixels, after all its steps, and how many `pages` there are in the file that it comes from.
     */
    size(): Promise<{ width: number; height: number; pages: number }>;
    /** Its pixels, up to 16 million: four bytes each, for red, green, blue and how solid it is. */
    pixels(): Promise<Pixels>;
    /**
     * Its bytes as a file has them. The `quality` is for JPEG and HEIC, from 0 to 100, and 85 unless it is given. HEIC
     * is there only on a PC that has it. A JPEG is white where the picture is see-through. What a camera wrote into the
     * file isn't in the new one.
     */
    encode(
        type: "png" | "jpeg" | "tiff" | "bmp" | "gif" | "heic",
        options?: { quality?: number },
    ): Promise<Uint8Array<ArrayBuffer>>;
}

/** A picture as pixels, row by row, each of them four bytes: red, green, blue and how solid it is. */
export interface Pixels {
    data: Uint8ClampedArray<ArrayBuffer>;
    width: number;
    height: number;
}

/**
 * What can be shown as a picture: one, a file, the bytes of a file (PNG, JPEG, WebP, GIF, BMP or SVG), pixels, or what
 * {@link looks} draws.
 */
export type Seen = Picture | Item | Bytes | { data: Bytes; width: number; height: number } | Drawn;

/** What there is to see of a file in the place of its icon, if anything. */
export type Thumbnail = Exclude<Seen, Drawn> | null | undefined | void;

/** The picture that bytes or pixels are, for what can be done with one. */
export function pictureOf(picture: Exclude<Seen, Drawn>): Picture;

// -------------------------------------------------------------------------------------------- Programs and the network

/**
 * Runs a program that `"run"` names in plugin.json. Glint takes its own copy of one that is among its tools, and else
 * the one that Windows finds. No shell comes between: each of the `args` is what the program gets, with nothing to
 * escape.
 *
 *     const { text } = await run("git", ["status", "--short"], { in: folder });
 *     for await (const line of run("git", ["log", "--oneline"], { in: folder }).lines()) …
 *
 * It throws an {@link Exited} when the program ends with another code than 0. The program is stopped with the function
 * that runs it. Eight can run at once for a plugin, and any other waits for one of them to end.
 */
export function run(program: string, args?: readonly (string | number)[], options?: RunOptions): Running;

export interface RunOptions {
    /** The folder it runs in, whatever the plugin may read itself: else the one that Windows is in. */
    in?: Item | string;
    /** What it reads. Parts that come one after another go to it as they come, so that it can be asked and answer. */
    input?: Data;
    /** What stands in its environment besides what Glint has there. */
    env?: Record<string, string>;
    /** The codes with which all is well, when 0 isn't the only one: `[0, 1]`. */
    codes?: readonly number[];
    /** Stops it once this is aborted, though the function goes on: `AbortSignal.timeout(5_000)`. */
    signal?: AbortSignal;
    /** Whether it runs to its end though the person stops the function, as something should that installs a program. */
    toEnd?: boolean;
}

/** Whether a program that `"run"` names in plugin.json is on this PC. */
export function canRun(program: string): Promise<boolean>;

/** A program that runs. It is awaited, or read while it runs. */
export interface Running extends Promise<Ran> {
    /**
     * What it writes, line by line as it comes. With `errors` that is also what it says of its errors, and how far it
     * is.
     */
    lines(options?: { errors?: boolean }): AsyncIterableIterator<string>;
    /** What it writes, as bytes. */
    stream(): AsyncIterableIterator<Uint8Array<ArrayBuffer>>;
}

/** What came of a program. */
export interface Ran {
    code: number;
    /** What it wrote, as a text and as bytes. */
    text: string;
    bytes: Uint8Array<ArrayBuffer>;
    /** The end of what it said of its errors. */
    errors: string;
}

/** A program ended with a code that says it failed. The person reads the last line of what it said of that. */
export class Exited extends Error {
    /** As Windows' command prompt shows it, where 0x8A15002B is -1978335189. */
    readonly code: number;
    readonly errors: string;
    /** What it wrote besides, when it was awaited: some say there what went wrong. */
    readonly text: string;
}

/**
 * Asks a server, as in a browser. It is one that `"reach"` names in plugin.json, by HTTPS, one of the {@link servers},
 * or a device {@link nearby}. No cookies are kept, and what a browser forbids for the sake of its pages (CORS) is no
 * matter here. When nobody answers, the error says why in words for the person.
 */
export const fetch: typeof globalThis.fetch;

/**
 * Looks for the devices in the person's network that answer at this `port`, for `"reach": "nearby"` in plugin.json: a
 * phone, a television, a printer, a disk in the next room. That takes two seconds, and gives their addresses, such as
 * "192.168.1.7". {@link fetch} reaches them by these:
 *
 *     for (const address of await nearby(8123)) {
 *         const answer = await fetch(`http://${address}:8123/manifest.json`);
 *     }
 *
 * With `https:` the way there is locked, though nobody has made sure whose certificate it is: such devices make their
 * own. Whatever is in the same network can say that it is the person's printer.
 */
export function nearby(port: number): Promise<string[]>;

/** The servers that the person lets the plugin reach, for `"reach": "added"` in plugin.json. */
export const servers: {
    /**
     * Asks the person whether it may reach the one at this address, as "https://files.example.com". For one that they
     * agreed to before, nobody is asked.
     */
    add(address: string): Promise<boolean>;
    all(): Promise<string[]>;
    forget(address: string): Promise<void>;
};

/** Passwords and keys. Windows keeps them, locked with the person's own sign-in. */
export const secrets: {
    /** What is kept by this name, or `null`. */
    get(name: string): Promise<string | null>;
    /** Keeps a secret. `null` takes away what was kept. */
    set(name: string, value: string | null): Promise<void>;
};

// ------------------------------------------------------------------------------------------------- The look of Glint

/**
 * A look of Glint's window, as the file of a theme has it. All that can stand in its `style` is listed at
 * https://github.com/shadijhade/glint-themes/blob/master/OPTIONS.md. What it doesn't say is as Glint comes.
 */
export interface Theme {
    glint: "theme";
    version: number;
    /** What it is called. A look that nobody has saved yet has an empty name. */
    name: string;
    author?: string;
    /** A line about it. */
    about?: string;
    tags?: string[];
    /** The side it is made for, if it isn't for both. */
    mode?: "light" | "dark" | "system";
    backdrop?: "mica" | "solid";
    /** The fonts of all text, of a folder's name over its files, and of code. */
    font?: string;
    headFont?: string;
    codeFont?: string;
    textWeight?: "regular" | "semibold" | "bold";
    stripes?: boolean;
    style?: Record<string, any>;
}

/** One thing that can be chosen about the look, as Glint's settings have it. */
export interface LookOption {
    /** Its name in {@link looks.rows}. */
    id: string;
    /** What it is called, in the person's language. */
    label: string;
    /** What there is to say of it. */
    hint?: string;
    /** The section that it is in, which {@link looks.section} draws. */
    section: string;
    sectionLabel: string;
    /** What can be chosen, for one of a few. */
    of?: string[];
}

/**
 * The look of Glint's window, for a plugin with `{ "looks": true }` in its `"may"`. All of it works in what shows a page
 * and in what a page calls, as Glint draws it.
 *
 * A theme is only what something looks like: there is no file, no program and no web address in it. So the themes of
 * others can be worn too.
 */
/** A handle on {@link looks.wheel}. */
export interface WheelHandle {
    /** How far it is from the left of the wheel, from 0 to 1. Its color is the wheel's at that place. */
    across: number;
    /** And from its top. */
    down: number;
    /** How light its color is, from 0.05 to 0.97. */
    light: number;
    /** What it is for. */
    label: string;
    /** The colors of the look that are this color as soon as it moves, by their names in a theme: `["accent"]`. */
    sets?: readonly string[];
}

/** How the handles of {@link looks.wheel} go together, and who hears of them. */
export interface WheelMore {
    id?: string;
    /**
     * How far each handle is from the first, in degrees round the wheel: the others turn with the one that is dragged,
     * and get stronger or paler as it does. Without it each moves by itself.
     */
    turns?: readonly number[];
    /** Whether all of them turn as one, each as far from the others as it is. */
    together?: boolean;
    /** The number of the handle that the slider is for. Without it that is the one that the person moved last. */
    held?: number;
    /** Hears which handle was moved, and where it is now: from the left and from the top, from 0 to 1. */
    move?: (handle: number, across: number, down: number, filled: Filled) => unknown;
    /** Hears how light the handle is now that was moved last, from 0 to 1. */
    relight?: (light: number, filled: Filled) => unknown;
}

export const looks: {
    /** The look that there is, and whether its dark side is seen. */
    now(): Promise<{ theme: Theme; isDark: boolean }>;
    /**
     * Has Glint look like `theme` from now on, at once: often enough for a slider that is dragged. `isDark` shows its
     * other side. The person can bring back the look that was there before the plugin's page was opened.
     */
    wear(theme: Theme, options?: { isDark?: boolean }): Promise<void>;
    /**
     * All colors of one side of a look as they are seen, by the names that a theme has for them: also those that Glint
     * works out, as the theme says nothing of them. A ground can be two: "#1b2430 to #402040 at 90".
     */
    colors(theme: Theme, isDark: boolean): Promise<Record<string, string>>;
    /** All that can be chosen about the look, for what looks through it. */
    options(): Promise<LookOption[]>;

    /** The themes that the person has saved. */
    saved(): Promise<Theme[]>;
    /**
     * Saves a theme, and says how it is called then: another with the same name stays, unless it is to be written `over`.
     */
    save(theme: Theme, options?: { over?: boolean }): Promise<string>;
    /** Takes away the saved theme that is called so. */
    forget(name: string): Promise<void>;
    /** The themes that others have shared, as Glint has them for its gallery. There are none until it has asked for them. */
    shared(): Promise<Theme[]>;

    /**
     * Themes that Glint thinks up, up to 24 at once. The same `seed` gives the same ones. They can go by `words` that
     * the person typed, or by `colors`, and be for one side only.
     */
    ideas(wanted?: {
        count?: number;
        seed?: number;
        words?: string;
        colors?: string[];
        isDark?: boolean;
    }): Promise<Theme[]>;
    /** Reads a theme: one of Glint's, or the colors of one for VS Code, Windows Terminal or base16. */
    read(text: string, name?: string): Promise<Theme>;
    /** The theme's file as a text, as {@link looks.read} reads it. */
    write(theme: Theme): Promise<string>;
    /** Has the person say where a theme's file is to be, and writes it there. */
    export(theme: Theme): Promise<void>;
    /** Copies a theme and opens the page where the person offers it to everyone. */
    share(theme: Theme): Promise<void>;
    /**
     * The strongest colors, up to 8, of the picture that the person has behind the window, or else of the one behind their
     * desktop. There can be none.
     */
    wallpaper(): Promise<string[]>;

    /**
     * Has the person press a part of the window, and says what it is called and which options there are for it. It is
     * `null` when they press Escape.
     */
    point(): Promise<{ label: string; options: string[] } | null>;

    /** Glint's window in a look, as a picture as large as there is room. It shows the files as a list or as tiles. */
    picture(theme: Theme, options?: { isDark?: boolean; shows?: "list" | "tiles" | "cover" }): Drawn;
    /** What can be stuck on the window, as a picture: "art:lighthouse", a sign's name, an emoji, or "words:Hello". */
    sign(sign: string, options?: { color?: string; theme?: Theme }): Drawn;

    /**
     * Options as Glint's settings have them, one under another: their names are the `id`s of {@link looks.options}. The
     * person changes the look with them, and Glint sees to all of that.
     */
    rows(options: readonly string[]): Block;
    /** A whole section of the options, with its title. Beside those, "fonts" and "stickers" are there. */
    section(section: string): Block;
    /**
     * The wheel that the colors of a look are chosen on, which Glint draws and moves itself: all colors of one
     * lightness, stronger outwards, with a handle for each of `handles` and a slider for how light the handle is that
     * was moved last. A handle follows the person's hand at once, and so do the colors of the look that it `sets`;
     * `move` and `relight` hear of it afterwards, no faster than they answer, and the page they show then says where
     * the handles are.
     */
    wheel(handles: readonly WheelHandle[], more?: WheelMore): Block;
    /**
     * One color of the look by its name in a theme, such as "window" or "accent", and the others that it goes over to:
     * along a line, out of a point, round one, or between the points of a grid. The person changes the look with it,
     * and {@link looks.changed} hears of that.
     */
    fill(of: string): Block;
    /**
     * How well everything that is read in the look is read on each part of the window, in numbers from 1 to 21, and
     * the eyes that the look can be seen with: without red, green or blue, without color, and in bright sun. What is
     * on {@link looks.wheel} and {@link looks.fill} on the same page is seen with that eye too.
     */
    readings(): Block;
    /**
     * The picture behind the window, made of blocks: clouds, stripes and rings that are moved, turned, bent and
     * painted, each with a small picture of what it does. The person changes the look with it.
     */
    blocks(): Block;
    /**
     * What falls, rises or drifts over the window: what it is, how much of it there is, in which colors, and the wind
     * that it goes with.
     */
    specks(): Block;
    /**
     * The day of the look, from midnight to midnight: the times at which it has other colors, and the time that the
     * window is seen at while this is on the page.
     */
    day(): Block;
    /**
     * The kinds of places that the look is another in, such as among music or pictures. The window is seen as it is in
     * the one that is chosen, while this is on the page.
     */
    places(): Block;
    /**
     * What is taken hold of in the window itself while this is on the page: the stickers, the place that the light comes
     * from and how strong it is, and the wind that things drift with. The page says which of them is chosen, and has the
     * same in rows for the keyboard. With `of` there is only that one.
     */
    handles(of?: "stickers" | "light" | "wind"): Block;
    /**
     * A pad to draw on by hand, for the drawing that the look has by this name, such as "scene", "folder" or
     * "frame-card": with a brush, lines from corner to corner, figures and pixels, in the colors of the look or in any
     * other, once or several times round the middle. What is drawn is in the window at once.
     */
    pad(of: string): Block;
    /**
     * Nothing that is seen: what is called when the look has changed, by the options on the page or anywhere else. What
     * the plugin has worn itself is no change.
     */
    changed(change: (filled: Filled) => unknown): Block;
};

/** What Glint draws for the plugin, made by {@link looks}: only it can show it. */
export interface Drawn {
    readonly [made]: "drawn";
}

// ----------------------------------------------------------------------------------------------- The person's agents

/**
 * Lets the person's own agent work on a page, such as Claude Code or Codex, for a plugin with `{ "agents": true }` in its
 * `"may"`. An agent gets there what the page offers and nothing else: no file, no program, nothing from the web.
 *
 *     let [accent, last] = ["#1d4ed8", undefined];
 *     await agents.offer({
 *         about: "A page on which a theme for a file explorer is made. Look at it with `see` after each change.",
 *         tools: [
 *             {
 *                 name: "set_accent",
 *                 about: "Sets the color of all that stands out, such as buttons.",
 *                 takes: { type: "object", properties: { color: { type: "string" } }, required: ["color"] },
 *                 does: ({ color }) => `It is ${(accent = color)} now`,
 *             },
 *         ],
 *     });
 *     const warmer = async () => void ({ id: last } = await agents.ask("claude", "Make it warmer", { goesOn: last }));
 *     show(() => ui.button("Make it warmer", warmer));
 */
export const agents: {
    /**
     * Offers what an agent can do on the page that is shown, for as long as that is open. A second offer takes the place
     * of the first. Besides those that {@link agents.ask} starts, any agent can come that the person has connected by
     * what {@link Door} says. With the page open in two windows, such an agent stays with the window that offered first,
     * until the page is closed there.
     */
    offer(offer: Offer): Promise<Door>;
    /** The agents on this PC that Glint knows how to start, the one that was asked last first. */
    found(): Promise<Agent[]>;
    /**
     * Has one of them do something with the tools that the page offers. An agent costs the person money, or a part of
     * what they have paid for, so this works only in a function of a button or another block that they pressed, and in
     * none that hears of what they write, tick or move. A tool can't ask one either. The agent ends when they stop that
     * function or that fails, and with the page. When they close one beside the files meanwhile, it goes on out of sight
     * until the agent has ended, and is there again as soon as they open it ({@link Showing.isInSight}).
     *
     *     const asked = agents.ask("claude", wish, { goesOn: last });
     *     for await (const { says, does } of asked) show([says ?? `It uses ${does}`]);
     *     const { id, text } = await asked;
     *
     * With `goesOn`, the `id` that an earlier one ended with, the agent goes on with the same conversation. When it isn't
     * signed in, has reached its limit or can't go on, this throws an error that says so in words for the person.
     */
    ask(agent: string, wish: string, options?: { goesOn?: string }): Asked;
};

/** What a page has for agents. */
export interface Offer {
    /**
     * What an agent has to know before it begins, in English: what the page is for, and how to go about it. What counts
     * most stands at the beginning, as some agents read only the first 2,000 characters.
     */
    about: string;
    /** What it can do: up to 32 tools, with 100 KB of texts and schemas in all. */
    tools: readonly AgentTool[];
    /** Is called when an agent comes or goes, with the names of those that are here: `["Claude Code"]`. */
    changes?(here: readonly string[]): unknown;
}

/** Something that an agent can do on a page. */
export interface AgentTool {
    /** What it is called: small letters, digits and `_`, up to 48. */
    name: string;
    /**
     * For the agent, in English: what it does, when to use it, and what comes back. What counts most comes first here
     * too.
     */
    about: string;
    /**
     * A JSON schema of the object that it takes, if it takes something. What an agent gives is held against it before
     * `does` hears of that. It can have `type`, `enum`, `const`, `properties`, `required`, `additionalProperties`,
     * `items`, `anyOf`, `oneOf`, `allOf`, `$ref` to its own `$defs`, `minimum` and `maximum`, `exclusiveMinimum` and
     * `exclusiveMaximum`, `minLength` and `maxLength`, `minItems` and `maxItems`, `pattern`, and for the agent alone
     * `title`, `description`, `default`, `examples` and `format`. The names in its `properties` have up to 64 letters of
     * a to z, digits, `_`, `.` and `-`.
     */
    takes?: Record<string, unknown>;
    /** Whether it changes nothing. Some agents ask the person before they use any other. */
    reads?: boolean;
    /**
     * Does it, and says for the agent what has come of that. One tool runs after another, beside what the person has
     * pressed, and the page is shown anew after each. An agent waits ten minutes for it, with the tools before it in that.
     */
    does(input: any, call: { agent: string; signal: AbortSignal }): ToolAnswer | Promise<ToolAnswer>;
}

/**
 * What a tool tells the agent: a text, or a text with pictures to look at, as PNG, JPEG or WebP and 5 MB in all. The text
 * has up to 60,000 bytes. A longer one is an error, as an agent would get only a part of it: a tool that has more to say
 * gives it out in parts. What the tool throws is told to the agent too: it can do it better then.
 */
export type ToolAnswer = string | { text: string; pictures?: readonly Uint8Array[] };

/** What the person enters in an agent that Glint doesn't start, as an MCP server that is a program. */
export interface Door {
    command: string;
    args: readonly string[];
    /** The names of the agents that are here already. */
    here: readonly string[];
}

/** An agent on this PC. */
export interface Agent {
    /** What {@link agents.ask} calls it: "claude". */
    id: string;
    /** What the person calls it: "Claude Code". */
    name: string;
}

/**
 * An agent at work. Awaited, it is what the agent ended with: the last that it said, and the `id` of the conversation.
 * Read with `for await`, it is all that the agent says and does, from the beginning on.
 */
export interface Asked extends AsyncIterable<Said>, PromiseLike<{ id: string; text: string }> {
    /** Stops the agent. What waits for it throws an `AbortError` then, as {@link Showing.signal} has it. */
    stop(): void;
}

/** Something that an agent says, in Markdown, or the name of a tool that it uses, and with what. */
export type Said = { says: string; does?: undefined } | { does: string; input: unknown; says?: undefined };

// ------------------------------------------------------------------------------------------------------------- Pages

/** What is shown, or a function that says how that looks now ({@link Showing.show}). */
export type View = Page | Content | (() => Page | Content);

/**
 * What stands on a page: a block, a text in Markdown, or a list of them, from the top down. `false`, `null`,
 * `undefined` and an empty text are left out: `isWide && ui.note("Too wide")`. A page can have 200 blocks, and 256 KB
 * of text.
 */
export type Content = Block | string | false | null | undefined | readonly Content[];

/** A page with a title, made by {@link ui.page}. */
export interface Page {
    readonly title: string;
    readonly [made]: "page";
}

/** Something on a page, made by {@link ui}. */
export interface Block {
    readonly [made]: "block";
}

declare const made: unique symbol;

/**
 * Makes what stands on a page. Glint draws it, so it looks as the rest of Glint, and works with keys and a screen
 * reader.
 */
export const ui: {
    /** A page with a title. One without it is called as its command is. */
    page(title: string, ...content: Content[]): Page;
    /**
     * A text in Markdown. As a template, it shows what is put in as it is, though there is a `*` in a file's name:
     *
     *     ui.text`**${item.name}** has no tables.`
     */
    text(text: string): Block;
    text(text: TemplateStringsArray, ...values: unknown[]): Block;
    /** A text as it is, whatever signs are in it, with its lines. */
    plain(text: string): Block;
    /**
     * A text as it is, in letters of one width: what a program said, a piece of code or, in the `language` "diff", what
     * has changed. It shows the first 64,000 characters.
     */
    code(text: string, language?: string): Block;
    /** A line that stands out. Its `tone` says of what kind it is, and is "info" unless it is given. */
    note(text: string, tone?: Tone): Block;
    /**
     * Names with their values, one under another: `ui.facts({ Pages: 12, Changed: item.modified })`. One that is `null`
     * isn't shown.
     */
    facts(facts: Record<string, Value> | readonly (readonly [name: string, value: Value])[]): Block;
    /**
     * A table. Give it the values as they are: Glint writes them for the person, and sorts by them.
     *
     *     ui.table(["Name", { title: "Size", kind: "size" }], [["a.txt", 1536], ["b.txt", 20]])
     *     ui.table([{ title: "Name", value: "name" }, { title: "Size", value: "size", kind: "size" }], items)
     *
     * It can have 100 columns. It shows the first 5,000 rows, and says how many there are.
     */
    table<Row>(columns: readonly (string | Column<Row>)[], rows: Iterable<Row>, options?: TableOptions<Row>): Block;
    /**
     * Tiles in rows, each with a picture and a name: the pages of a document, or the photos of a folder. It shows the
     * first 2,000.
     *
     *     ui.tiles(pages, { picture: (page) => file.picture({ page }).fit(300), title: (page) => `Page ${page}` })
     */
    tiles<Thing>(things: Iterable<Thing>, options: TileOptions<Thing>): Block;
    /**
     * Bars under one another, for what is to be compared: `ui.bars([["Pictures", { size: 9e9 }], ["Music", { size: 4e9
     * }]])`. The longest is that of the greatest value, or of `most`. There can be 1,000 of them.
     */
    bars(bars: readonly (readonly [name: string, value: Value])[], options?: { most?: number }): Block;
    /**
     * A picture. `alt` says what there is to see, for those who can't see it. With `drag` and `zoom` it is one that the
     * person moves about in, as a map, or a model that turns:
     *
     *     ui.picture(drawn(), "The model", { drag: (x, y) => turn(x * 180, y * 180), zoom: (times) => (far /= times) })
     *
     * When it takes long to draw, give a function that draws it. It is told whether the person is moving the picture just
     * now, for one that is made faster until they rest. `resize` has a small one seen as large as the others:
     *
     *     ui.picture(({ isMoving }) => (isMoving ? drawn(300).resize(1200) : drawn(1200)), "The model", { drag })
     */
    picture(picture: Seen | ((now: { isMoving: boolean }) => Seen), alt?: string, options?: PictureOptions): Block;
    /**
     * Two pictures in one place, with a line between them that the person drags: how it was, and how it will be. Where one
     * is the other made smaller, it is drawn as large as that, so the same spot of both is in one place. A part that was cut
     * out keeps its size to the whole.
     */
    compare(before: Seen, after: Seen, alt?: string): Block;
    /** How far something is: `ui.progress(3, 10, "a.png")`. Without `of`, `done` is a part of 1. */
    progress(done: number, of?: number, text?: string): Block;
    /** What is under way, when nobody knows how long it takes. */
    progress(text: string): Block;
    /**
     * Up to three side by side, or one under another where there is no room for that. One without anything in it isn't
     * there, and none can be in another.
     */
    columns(...columns: Content[]): Block;
    /**
     * Tabs, for a page that has several sides. As the first on a page they stay in sight above it. With an `icon` for each
     * there is room for ten, as only the open one has its name beside it.
     *
     *     ui.tabs(tab, [{ value: "colors", label: "Colors", icon: "palette" }, …], (value) => void (tab = value))
     */
    tabs<const Of extends string>(
        open: NoInfer<Of>,
        of: readonly { value: Of; label: string; icon?: Sign }[],
        change: (value: Of, filled: Filled) => unknown,
    ): Block;
    /**
     * Takes files that are dropped on the page. There is nothing to see of it until some are held over the page: then
     * the `label` says beside the pointer what becomes of them. With `types` it takes only those whose names end in one
     * of these, and there can be one block for each kind. The plugin reads them as what was chosen for it, with `"read":
     * "chosen"`, and for as long.
     *
     *     ui.dropped("Make a theme of its colors", ([picture]) => begins(picture), { types: ["jpg", "png"] })
     */
    dropped(
        label: string,
        press: (items: Item[], filled: Filled) => unknown,
        options?: { types?: readonly string[] },
    ): Block;
    /**
     * A button. One without a function just closes the page. The buttons at the end of a page stay in sight below it.
     *
     * While its function runs, nothing else on the page can be pressed.
     */
    button(label: string, press?: (filled: Filled) => unknown, options?: ButtonOptions): Block;
    /** A line of text to fill in, or several. */
    input(label: string, value?: string, options?: InputOptions): Block;
    /** A password or a key to type. Nobody can read it on the screen. */
    secret(label: string, value?: string, options?: Pick<InputOptions, "placeholder"> & FieldOptions<string>): Block;
    /** A number to type. It is `null` while nothing is in it. */
    number(label: string, value?: number | null, options?: NumberOptions): Block;
    /**
     * A number to drag, from 0 to 100 in steps of 1 unless `options` say something else. Up to 100 fields can follow
     * one another.
     */
    slider(label: string, value: number, options?: SliderOptions): Block;
    /** One of several: texts, numbers, or values with a text for each. There can be 1,000 of them. */
    choice<const Of extends string | number>(
        label: string,
        value: Of | undefined,
        of: readonly (Of | { value: Of; label: string })[],
        options?: FieldOptions<Of>,
    ): Block;
    /** On or off. */
    switch(label: string, value?: boolean, options?: FieldOptions<boolean>): Block;
    /** A color, as "#1d4ed8". The person mixes it, or types it. */
    color(label: string, value: string, options?: FieldOptions<string>): Block;
};

/** What the person did on a page, for the function that is called then. */
export interface Filled {
    /** What is in the fields now, by their labels. A field that has an `id` is there by that instead. */
    fields: Record<string, any>;
    /** The rows and tiles that are ticked, as the plugin has them. */
    picked: any[];
    /** Is aborted once the person stops this function or closes the page. */
    signal: AbortSignal;
}

/**
 * A value in a table, among facts or in a column. Glint writes numbers and dates as Windows' region has them, and an
 * {@link Item} by its name and its icon. An object says what its value is: `{ size: 1536 }` is "1.5 KB", `{ duration:
 * 90 }` is "1:30", a `chip` a word that stands out, and `file` or `folder` the name of one that has yet to be there. With
 * its `path` it is one that is there, by another name than an `Item` has: `{ file: "src\\main.ts", path: item.path }`.
 * `code` is a line of code, or what else is read letter by letter, such as a command or a checksum: its letters are all
 * as wide, its blanks stay, and it is read from the left in all languages.
 *
 * A number that is a name of something, as a year or an id, is a text: 2026 would be "2,026".
 */
export type Value =
    | string
    | number
    | bigint
    | boolean
    | Date
    | Item
    | { size: number }
    | { date: Date | number | string }
    | { duration: number }
    | { number: number }
    | { code: string }
    | { text: string }
    | { chip: string; tone?: Tone }
    | { file: string; path?: string }
    | { folder: string; path?: string }
    | null
    | undefined;

/** A column of a table. */
export interface Column<Row> {
    title: string;
    /**
     * What its values are: bytes, moments (milliseconds since 1970, or a `Date`), seconds, lines of code. Each one says
     * it itself without this.
     */
    kind?: "text" | "number" | "size" | "date" | "duration" | "yesno" | "code";
    /** What a row has here: the name of a key, or a function. It isn't needed where the rows are lists. */
    value?: (keyof Row & string) | ((row: Row) => Value);
}

/** What the rows of a table and tiles have in common. */
export interface ListOptions<Of> {
    id?: string;
    /**
     * Whether they can be picked: "one", which a press on it does, or "many", each with a box to tick. The functions of
     * the page have them as {@link Filled.picked}.
     */
    pick?: "one" | "many" | boolean;
    /**
     * Those that are picked at first, and what is new later. What the person picks stays for as long as this is the
     * same, wherever it stands when the page is shown again. With "one", it is picked again once the person has taken
     * that away and the page is shown with it.
     */
    picked?: Iterable<Of>;
    /** What is called when the person has picked others, with all that are picked now. */
    change?(picked: Of[], filled: Filled): unknown;
    /** What a double click does, or Enter. */
    open?(one: Of, filled: Filled): unknown;
    /**
     * What else can be done with one of them: what stands in the menu that a right click on it opens, or the menu key.
     * Below that Glint has entries of its own there, for a file or a folder and to copy what is in a table.
     */
    menu?: readonly (MenuEntry<Of> | false | null | undefined)[];
    /**
     * The file or the folder that one of them stands for: an {@link Item}, or its whole path. In its menu Glint has
     * entries that open it, show where it is and copy its path. It has them without this where there is an `Item`: in a
     * table, or as the row, the tile or its picture.
     */
    item?(one: Of): string | { path: string; isFolder?: boolean } | false | null | undefined;
}

/** What can be done with a row or a tile. */
export interface MenuEntry<Of> {
    label: string;
    /** What is called with the one that the person clicked. The others that are picked are in `filled.picked`. */
    press(one: Of, filled: Filled): unknown;
    /** The sign before its label, by the name it has at https://lucide.dev/icons. */
    icon?: Sign;
    /** Whether something can be lost by it. */
    danger?: boolean;
    /** Whether it is there for this one. Without this, it is there for each of them. */
    when?(one: Of): unknown;
}

export interface TableOptions<Row> extends ListOptions<Row> {
    /**
     * What stands above the rows that belong together, for rows that come in that order. With an `id`, two groups can
     * have the same title. Once the person sorts the table, there are no groups.
     */
    group?(row: Row): string | { id: string | number; title: string };
    /** How many rows there are in all, when `rows` are only the first of them. */
    total?: number;
}

export interface TileOptions<Thing> extends ListOptions<Thing> {
    picture?(thing: Thing): Seen | null | undefined;
    title?(thing: Thing): string;
    /** What stands below the title, in gray. */
    detail?(thing: Thing): string;
    /** Lets the person move the tiles, and gets them in their new order. */
    order?(things: Thing[], filled: Filled): unknown;
    /** How large they are. Without it they are as large as the photos of a folder. */
    size?: "small" | "medium" | "large";
    /**
     * How wide their pictures are for their height, where they are all alike: `16 / 9`. Then there is no empty room
     * around them.
     */
    ratio?: number;
}

export interface PictureOptions {
    id?: string;
    /**
     * What is called when the person drags the picture: to the right by so much of its width and down by so much of its
     * height, less than 0 the other way. An arrow key is a drag by a twentieth.
     *
     * One call follows another while the person goes on, each for what they did since the one before.
     */
    drag?(across: number, down: number, filled: Filled): unknown;
    /**
     * What is called when the person moves the picture aside, where a `drag` does something else, such as turn a model:
     * with the right or the middle button of the mouse, with Shift, or with Ctrl and an arrow key.
     */
    pan?(across: number, down: number, filled: Filled): unknown;
    /**
     * What is called when the person wants to see it so many `times` as large, less than 1 for smaller: with Ctrl and
     * the wheel, two fingers, or + and −. It also gets the place that they point at, so that this can stay where it is.
     */
    zoom?(times: number, filled: Filled & Pointed): unknown;
    /**
     * Handles on the picture that the person moves about, as the corners of what is cut out, or the colors on a wheel.
     * Each is `across` from the left and `down` from the top: 0 at the one side and 1 at the other. With the keyboard,
     * Tab goes from one to the next, and the arrow keys move it.
     */
    handles?: readonly Handle[];
    /** What is called when a handle was moved, with its number and where it is now. The others stay where they are. */
    move?(handle: number, across: number, down: number, filled: Filled): unknown;
    /**
     * What is called when the person draws on the picture: with the places that the pointer was at since the call before,
     * each from 0 to 1. A press is a line with one place. It is no picture to drag then.
     */
    draw?(line: readonly (readonly [across: number, down: number])[], filled: Filled & Drawing): unknown;
}

/** A handle on a picture. */
export interface Handle {
    across: number;
    down: number;
    /** What it is for, which is shown and read out. */
    label: string;
    /** What it is filled with. */
    color?: string;
    /** How far an arrow key moves it, from 0 to 1: 0.01, unless you say otherwise. */
    step?: number;
}

/** The place in a picture that the person points at, from 0 to 1. With a key, that is its middle. */
export interface Pointed {
    /** How far it is from the left. */
    across: number;
    /** How far it is from the top. */
    down: number;
}

/** Where in a line one is that the person draws. */
export interface Drawing {
    /** Whether the line begins with these places. */
    begins: boolean;
    /** Whether it ends with them. */
    ends: boolean;
}

export interface ButtonOptions {
    /** Whether it is what the page is for. Enter presses it. */
    main?: boolean;
    /** Whether it does something that can't be taken back. Enter doesn't press it then. */
    danger?: boolean;
    /** Whether the page closes once its function has ended without an error. */
    closes?: boolean;
    /** Whether it can't be pressed now. */
    off?: boolean;
    /** The sign before its label, by the name it has at https://lucide.dev/icons. */
    icon?: Sign;
    /** Whether only its sign is seen. The label is shown when somebody points at it, and is read out. */
    small?: boolean;
    /** The keys that press it while the person is on the page: "Ctrl+Z", or "Escape" for one that leads back. */
    keys?: string;
}

/** What every field can have. */
export interface FieldOptions<Held> {
    /** Its name among {@link Filled.fields}. Without one, that is its label. */
    id?: string;
    /** A line below it, for what the label doesn't say. */
    hint?: string;
    /** What is wrong with what stands in it, in place of the hint: "There is no such day". */
    wrong?: string | false | null;
    /** Whether it can't be changed now. */
    off?: boolean;
    /** What is called when the person has changed it, for a page that shows at once what comes of that. */
    change?(value: Held, filled: Filled): unknown;
}

export interface InputOptions extends FieldOptions<string> {
    /** What stands in it while it is empty. */
    placeholder?: string;
    /** How many lines of it are in sight. With more than one, Enter begins the next. */
    lines?: number;
    /** It is code: a pattern, a query, a command. Each of its letters is as wide as any other. */
    code?: boolean;
}

export interface NumberOptions extends FieldOptions<number | null> {
    min?: number;
    max?: number;
    /** What it is a number of: "px". */
    unit?: string;
}

export interface SliderOptions extends FieldOptions<number> {
    min?: number;
    max?: number;
    step?: number;
    /** What it is a number of: "%". */
    unit?: string;
}

// ------------------------------------------------------------------------------------------------------------- Words

/** Writes values into sentences, as Glint does it in the person's region. Tables and facts do that by themselves. */
export const format: {
    /** `1,234.5`, with three decimals at most, or `digits` of them. */
    number(number: number, digits?: number): string;
    /** `1.5 KB`. */
    size(bytes: number): string;
    /**
     * `Oct 3, 2026 9:31 PM`. With `seconds` that is `9:31:07 PM`, and without `time` only the day. With a `timeZone`, such
     * as "UTC" or "Europe/Oslo", it is what a clock shows there.
     */
    date(date: Date | number, options?: { time?: boolean; seconds?: boolean; timeZone?: string }): string;
    /** `1:30` for 90 seconds, and `1:30.25` with two `digits` for the parts of one. */
    duration(seconds: number, digits?: number): string;
    /** `a, b, and c`, in the language of Glint's windows. What is empty or `false` is left out. */
    list(things: Iterable<Listed>): string;
    /** `1920 × 1080, 30 fps, HDR`: what is known of one thing, without an "and". What is empty or `false` is left out. */
    facts(facts: Iterable<Listed>): string;
};

type Listed = string | number | Item | false | null | undefined;

/**
 * Makes the function that says the plugin's sentences in the language of the person. Each language has its own words
 * for the sentences as the code writes them. What it has no words for is said as it is written.
 *
 *     const say = words({
 *         en: { "{n} files": { one: "{n} file", other: "{n} files" } },
 *         de: { "{n} files": { one: "{n} Datei", other: "{n} Dateien" }, "Write": "Schreiben" },
 *     });
 *     say("{n} files", { n: items.length });
 *
 * A sentence about `n` things can have a form for each of its language's numbers: "zero", "one", "two", "few", "many"
 * and "other". What is written in plugin.json has its words there, under `"words"`.
 *
 * In a language that is read from the right, names, numbers with their units ("16 KB") and Latin words stay in order: the
 * sentence gets marks for that, which nobody sees. Glint takes them out of the name of a new file.
 */
export function words(
    languages: Record<
        string,
        Record<string, string | ({ other: string } & Partial<Record<Intl.LDMLPluralRule, string>>)>
    >,
): (sentence: string, values?: Record<string, string | number | Item>) => string;

/** The Glint that runs the plugin. */
export const app: {
    /** Its version: "1.0.0". */
    readonly version: string;
    /** The language of its windows: "en", "pt-BR". */
    readonly language: string;
    /** Whether that is read from the right. */
    readonly isRightToLeft: boolean;
    /** The region that Windows writes numbers and dates for: "de-DE". */
    readonly region: string;
    /**
     * The same for `Intl`, which writes dates with it as Glint does: with the calendar and the clock that the person has
     * set in Windows. It is something like "de-DE-u-ca-gregory-hc-h23-nu-latn".
     */
    readonly locale: string;
    /** What stands before the decimals of a number there, and between its groups of digits. */
    readonly decimal: string;
    readonly group: string;
};
