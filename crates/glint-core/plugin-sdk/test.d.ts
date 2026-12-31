// The module `glint/test`: tries out a plugin without Glint's windows, in whatever runs its tests.
//
//     import { startGlint } from "glint/test";
//     import manifest from "./plugin.json" with { type: "json" };
//     import plugin from "./main.ts";
//
//     const glint = await startGlint({ plugin, manifest, files: { "C:\\a.csv": "x,y\n1,2" } });
//     const page = await glint.run("Show as a table", "C:\\a.csv");
//     assert.deepEqual(page.rows, [["1", "2"]]);

import type { AgentTool, Bytes, Item, LookOption, Plugin, Said, Theme, Tone } from "./glint.js";

/**
 * Starts a plugin as Glint would, with files that are made up. The plugin may do there what its plugin.json says, as on
 * the person's PC. So may a function of the plugin that a test calls itself: it gets its items from `glint.item`.
 *
 * There is one Glint at a time: the next that a test starts takes the place of the one before.
 */
export function startGlint(options: {
    /** What its `main` exports. */
    plugin: Plugin;
    /** What stands in its plugin.json. */
    manifest: Manifest;
    /**
     * The files, by their paths, with a text or bytes. The folders they are in come by themselves. A path with `null`,
     * or with a `\` at its end, is a folder with nothing in it.
     *
     * One with a `width` and a `height` is a picture, and so are the bytes of a PNG or a JPEG. Nothing is drawn in a
     * test: its pixels are gray, and what the plugin writes of a picture is a text in JSON that says what it is made
     * of: `{ as, quality, width, height, file, steps }`.
     */
    files?: Record<string, FileData | FileAbout>;
    /** Makes something else of a picture that is written, for a plugin that reads those bytes again. */
    encodes?(picture: PictureMade): string | Bytes;
    /** How many bytes of a file come at once. That is 4 MB, and a few show whether a plugin puts the parts together. */
    partSize?: number;
    /** What the plugin has kept before this, and its secrets. */
    stored?: Record<string, unknown>;
    secrets?: Record<string, string>;
    /**
     * The folders and files that the person has picked before this, and what they pick when it asks: `null` is nothing.
     */
    picked?: readonly string[];
    picks?: readonly (string | null)[];
    /** The servers that the person has let the plugin reach. */
    servers?: readonly string[];
    /**
     * Whether the person agrees to a plan, to a server or to open a web address. They do unless a test says so. Of a
     * plan they can leave steps out: then it is the numbers of those that are to be done.
     */
    agrees?(to: Wish): boolean | readonly number[];
    /**
     * The programs there are, by their names: `{ git: (args, { input, folder }) => "main\n" }`. What one gives is what
     * the program writes, or that with its errors and its code. One that opens something for the person gets its path
     * last.
     *
     * A generator is a program that says something bit by bit: `async *ffmpeg() { yield "half"; yield "all"; }`. What
     * it returns is the last of that, or its code.
     */
    programs?: Record<string, (args: string[], about: Started) => Written | Promise<Written> | Says>;
    /** What answers for all other computers: `(request) => Response.json({ name: "a" })`. */
    network?(request: Request): Response | Promise<Response>;
    /** The addresses of the devices in the person's network, such as "192.168.1.7". They answer at every port. */
    nearby?: readonly string[];
    /**
     * The person's agents on this PC, by their ids, for a plugin that asks them. No agent runs in a test: a function
     * does what it would.
     *
     *     agents: {
     *         claude: {
     *             name: "Claude Code",
     *             async *does(wish, { call }) {
     *                 yield { says: "I begin." };
     *                 await call("set_accent", { color: "#ff8800" });
     *                 return "It is warmer now.";
     *             },
     *         },
     *     }
     */
    agents?: Record<string, StandIn>;
    /** What Glint looks like, for a plugin that has to do with that. */
    look?: {
        /** What it looks like as the plugin starts. */
        theme?: Theme;
        isDark?: boolean;
        /** The themes that the person has saved, and those that others have shared. */
        saved?: readonly Theme[];
        shared?: readonly Theme[];
        /** The colors of the picture behind the desktop. */
        wallpaper?: readonly string[];
        /** All that can be chosen about the look. */
        options?: readonly LookOption[];
        /** The parts of the window that the person presses when the plugin asks for one. `null` is Escape. */
        points?: readonly ({ label: string; options: string[] } | null)[];
    };
    /** The language of Glint's windows. It is "en" unless a test says so. */
    language?: string;
    isRightToLeft?: boolean;
    /** Windows' region, which is "en-US", and its marks in numbers. */
    region?: string;
    decimal?: string;
    group?: string;
    /** The clock and the calendar that are set in Windows, as `Intl` calls them. By itself they are those of the region. */
    hourCycle?: "h12" | "h23";
    calendar?: string;
}): Promise<Glint>;

/** What the person is asked: whether they agree to a plan, to a server, or to open a web address. */
export type Wish =
    | { title: string; steps: any[]; server?: undefined; address?: undefined }
    | { server: string; title?: undefined; steps?: undefined; address?: undefined }
    | { address: string; title?: undefined; steps?: undefined; server?: undefined };

/** What a test needs of a plugin.json. All else in it is passed over. */
export interface Manifest {
    commands?: ForSome[];
    previews?: ForSome[];
    thumbnails?: { call: string; types: string[] }[];
    places?: Named[];
    columns?: ForSome[];
    marks?: { call: string }[];
    search?: { call: string; keyword?: string }[];
    may?: object[];
}

export interface Named {
    label: string;
    call?: string;
}

/** What is for some items and not for others. */
export interface ForSome extends Named {
    types?: string[];
    kinds?: string;
    scope?: string;
    atLeast?: number;
    atMost?: number;
}

export type FileData = string | Bytes | null;

/** A file, a folder or a picture, with what else there is to say about it. */
export interface FileAbout {
    data?: FileData;
    modified?: Date | number;
    width?: number;
    height?: number;
    /** How many pages it has, when it isn't one. */
    pages?: number;
    /** The pixels of the picture, or what makes them: `({ width, height, steps }) => …`. They are gray without this. */
    pixels?: Bytes | ((about: { width: number; height: number; steps: any[] }) => Bytes);
    isHidden?: boolean;
    isOnline?: boolean;
    /** Whether it is a link. The plugin sees it, and can't look into it. */
    isLink?: boolean;
    /** The path of a file before it, which this is a second name of. */
    sameAs?: string;
    /** Why it can't be read: "Access is denied". */
    fails?: string;
}

/** How the plugin started a program. */
export interface Started {
    folder?: string;
    env?: Record<string, string>;
    /** What the program reads, if anything. A generator has only `reads`, which gives it as it comes. */
    input?: string;
    reads: AsyncIterable<Uint8Array> & { text(): Promise<string> };
    /** What it does with files: `(args, { write }) => write(args.at(-1), "sound")`. */
    read(path: string): Uint8Array;
    write(path: string, data: string | Bytes): void;
}

/** What a program writes. */
export type Written =
    string | Uint8Array | number | { text?: string | Uint8Array; errors?: string | Uint8Array; code?: number } | void;

/** One that writes it bit by bit. */
export type Says = Generator<Written, Written, undefined> | AsyncGenerator<Written, Written, undefined>;

/** What stands in for an agent. */
export interface StandIn {
    name: string;
    /**
     * Does what the plugin has asked it for. What it yields it says, and what it returns is the last of that. What it
     * throws is why the agent fails: "Claude Code isn't signed in".
     */
    does(wish: string, about: { call: UsesTool; goesOn?: string }): Speaks | string | void | Promise<string | void>;
}

/** One that says something bit by bit. */
export type Speaks = Generator<Said, string | void, undefined> | AsyncGenerator<Said, string | void, undefined>;

/** Uses a tool of the page as an agent does. It gives what the tool says, and throws what the tool throws. */
export type UsesTool = (tool: string, input?: object) => Promise<{ text: string; pictures: Uint8Array[] }>;

/** What the plugin finds in Ctrl+K. What `runs` shows a page of the plugin's when it is chosen. */
export interface FoundThing {
    title: string;
    detail?: string;
    /** The path of what is opened. */
    open?: string;
    runs?: true;
}

/** What a picture is made of that the plugin has written. */
export interface PictureMade {
    as: string;
    quality?: number;
    width: number;
    height: number;
    /** The file that it comes from, or its place among the bytes that came with it. */
    file?: string;
    bytes?: [at: number, length: number];
    page?: number;
    at?: number;
    /** What was done with it, as `{ fit: [200, 200] }`. */
    steps?: any[];
}

/** What a thumbnail is made of that the plugin has for a file. */
export interface ThumbnailMade {
    /** The file that it comes from, with the page or the second in it. */
    file?: string;
    page?: number;
    at?: number;
    /** Or the bytes of a picture's file, or its pixels: those have a width and a height. */
    data?: Uint8Array;
    width?: number;
    height?: number;
    /** What was done with it, as `{ fit: [200, 200] }`. */
    steps?: any[];
}

/** Glint with one plugin. */
export interface Glint {
    /**
     * Chooses a command for the items at `paths`, and waits until its function has ended. It is named by its label, or
     * as its `"call"` is. It has to be one that Glint offers for these items.
     *
     * What the function throws is thrown here too. Its `cause` is the error as the plugin had it.
     */
    run(command: string, ...paths: string[]): Promise<Page>;
    /**
     * Chooses a command, a preview or a place, and doesn't wait for it: for one that is to be stopped, or that shows a
     * page while it runs.
     */
    begin(name: string, ...paths: string[]): Page;
    /** What a preview shows of the file at `path`, and what a place of the plugin's does. */
    preview(preview: string, path: string): Promise<Page>;
    place(place: string): Promise<Page>;
    /**
     * The picture that the plugin has for the file at `path`, and nothing where it has none. It is asked for one with
     * `size` pixels each way, or else with 256. What its function throws is thrown here too.
     */
    thumbnail(path: string, options?: { size?: number }): Promise<ThumbnailMade | undefined>;
    /** What the plugin's columns have for the item at `path`, by their labels. */
    columns(path: string): Promise<Record<string, any>>;
    /** The marks of what is in the folder at `path`, as short as Glint shows them. */
    marks(path: string): Promise<Record<string, { text: string; tone?: Tone; tip?: string }>>;
    /** What the plugin finds for a text in Ctrl+K. */
    search(text: string): Promise<FoundThing[]>;
    /** Chooses something of that: it is opened, or its function has run and shows this page. */
    choose(found: FoundThing): Promise<Page | undefined>;

    /** The paths of all files there are now, and whether there is a file or a folder at a path. */
    readonly paths: string[];
    has(path: string): boolean;
    /** The paths of the files that the plugin has written as `downloaded`. */
    readonly downloads: string[];
    /** The text of the file at `path`. */
    text(path: string): string;
    bytes(path: string): Uint8Array;
    /** The picture that the plugin has written there. */
    picture(path: string): PictureMade;
    /** The item at `path` as the plugin gets it when somebody chooses it: for a test of one of its functions alone. */
    item(path: string): Item;
    /** How many bytes the plugin has read of each file, by its path. */
    readonly reads: Record<string, number>;
    /** Puts something there, or takes it away, as another program would while the plugin runs. */
    add(path: string, file: FileData | FileAbout): void;
    remove(path: string): void;

    /**
     * What Glint looks like now, the themes that are saved, those that the plugin has had written to a file, and those
     * that it has offered to everyone.
     */
    readonly look: {
        readonly theme: Theme;
        readonly isDark: boolean;
        readonly saved: Theme[];
        readonly exported: Theme[];
        readonly offered: Theme[];
    };
    /** Has Glint look like this, as the person does in its settings or in the gallery. */
    wear(theme: Theme, isDark?: boolean): Promise<void>;

    /** What the plugin has to do with agents. */
    readonly agents: {
        /** What the open page offers them, by the names of the tools. */
        readonly tools: Record<string, Pick<AgentTool, "about" | "takes" | "reads">>;
        /** What the plugin has asked them for. */
        readonly asked: { agent: string; wish: string; goesOn: string | undefined }[];
        /** Uses a tool of the open page, as an agent does that the person has connected. */
        call(tool: string, input?: object, as?: { agent?: string }): ReturnType<UsesTool>;
        /** Has an agent come that the person has connected, or go. */
        comes(agent: string): Promise<void>;
        goes(agent: string): Promise<void>;
    };

    /** The paths and the web addresses that the plugin has opened for the person. */
    readonly opened: string[];
    /** The paths of what it has shown where it is, and the texts it has copied. */
    readonly revealed: string[];
    readonly copied: string[];
    /** What it has suggested to do with files, whether the person agreed or not. */
    readonly plans: { title: string; steps: any[] }[];
    /** How often it has had all its thumbnails drawn anew. */
    readonly renewals: number;
    /** What went wrong in the plugin, as it stands in its log. */
    readonly log: unknown[];
    /** What the plugin keeps, its secrets, and the servers that it may reach. */
    readonly stored: Map<string, unknown>;
    readonly secrets: Map<string, string>;
    readonly servers: string[];
}

/** How far a function has said it is, with `progress`. */
export interface Far {
    done?: number;
    of?: number;
    text?: string;
}

/** The page of a command, a preview or a place, and what a person does there. */
export interface Page {
    readonly title: string | undefined;
    /** The texts and the notes on it, in Markdown: a `*` in a file's name has a `\\` before it. */
    readonly texts: string[];
    /** The facts on it, by their names. The values are as Glint gets them: a size is `{ size: 1536 }`. */
    readonly facts: Record<string, any>;
    /** The rows of its first table. A file in one is its name. */
    readonly rows: any[][];
    /** What stands under its first tiles. */
    readonly tiles: { title?: string; detail?: string }[];
    /** The numbers of the rows and tiles that are ticked, by the ids of their tables. */
    readonly ticked: Record<string, number[]>;
    /** Its table or its tiles with this id. Without one, the first is "table" and the next "table 2", or "tiles". */
    list(id: string): List;
    /** What is in its fields, by their labels. A field that has an `id` is there by that instead. */
    readonly fields: Record<string, any>;
    /** What its buttons say. */
    readonly buttons: string[];
    /** What its tabs are called, and the one that is open. */
    readonly tabs: string[];
    readonly openTab: string | undefined;
    /** All that is on it, as Glint gets it, and the bytes of its pictures. */
    readonly blocks: any[];
    readonly pictures: Uint8Array;
    /** How far the plugin has said it was, and what it has told the person in a corner of the window. */
    readonly progress: Far[];
    readonly notices: string[];
    /** Whether there is something to look at: not when the function has ended and shown nothing. */
    readonly isOpen: boolean;
    /**
     * Whether the person sees it. It goes on out of sight with `page.isInSight = false`, as a page beside the files does that
     * they close while an agent works for it.
     */
    isInSight: boolean;
    /** Is there once the function has ended that shows it. */
    readonly done: Promise<void>;

    /** Presses the button that says `label`, and waits until its function has ended. */
    press(label: string): Promise<void>;
    /** Opens the tab that is called so. */
    tab(label: string): Promise<void>;
    /** Fills in the field with this label or id, and waits for its `change` if it has one. */
    fill(field: string, value: string | number | boolean | null): Promise<void>;
    /** Ticks rows by their numbers, from 0 on, in the first table that has something to tick, or tiles. */
    tick(...rows: number[]): Promise<void>;
    untick(...rows: number[]): Promise<void>;
    /** Opens a row or a tile by its number, as a double click does, in the first list that has something to open. */
    open(row: number): Promise<void>;
    /**
     * What the plugin has in the menu of a row or a tile, by its labels, in the first list that has a `menu`. Glint's own
     * entries aren't there.
     */
    menu(row: number): string[];
    /** Chooses one of these for a row or a tile, and waits until its function has ended: `page.choose("Rename", 2)`. */
    choose(label: string, row: number): Promise<void>;
    /** Moves the tiles into this order: the numbers that they have now, as they are to stand. */
    order(...tiles: number[]): Promise<void>;
    /**
     * Drags the first picture that has a `drag`: to the right by so much of its width, and down by so much of its
     * height.
     */
    drag(across: number, down?: number): Promise<void>;
    /** Moves the first picture aside that has a `pan`, by as much. */
    pan(across: number, down?: number): Promise<void>;
    /**
     * Asks for so many times as large a view of what is in the first picture that has a `zoom`: with a key, or with the
     * pointer at a place.
     */
    zoom(times: number, at?: { across?: number; down?: number }): Promise<void>;
    /** Moves the handle of this number on the first picture that has a `move`. */
    move(handle: number, across: number, down: number): Promise<void>;
    /** Moves the handle of this number on the first `looks.wheel` that has a `move`. */
    turn(handle: number, across: number, down: number): Promise<void>;
    /** Makes the handle so light that was moved last on the first `looks.wheel` that has a `relight`. */
    relight(light: number): Promise<void>;
    /** Draws through these places on the first picture that has a `draw`. It is a whole line, if a test says no more. */
    draw(
        line: readonly (readonly [across: number, down: number])[],
        part?: { begins?: boolean; ends?: boolean },
    ): Promise<void>;
    /** Drops the items at `paths` on the page. The first `ui.dropped` gets them that takes any. */
    drop(...paths: string[]): Promise<void>;
    /** Waits while a function of the page runs, until this is so: `await page.until(() => page.rows.length > 3)`. */
    until(is: (page: Page) => unknown): Promise<void>;
    /**
     * Stops what was pressed last, or the function that shows the page. With `at`, it is stopped as soon as it says
     * that it is so far: `page.stop(({ done }) => done === 3)`, and then `await page.press("Convert")`.
     */
    stop(at?: (far: Far) => unknown): void;
    /**
     * Closes the page. Wait for it where a function still has something to put right after that: a `tidy`, or a
     * `finally`.
     */
    close(): Promise<void>;
}

/** A table on a page, or tiles. It is what is there now, for as long as the page has it. */
export interface List {
    readonly rows: any[][];
    /** What stands above its groups of rows. */
    readonly heads: string[];
    readonly tiles: { title?: string; detail?: string }[];
    /** The numbers of those that are ticked. */
    readonly ticked: number[];
    /** The paths of the items that they stand for, which Glint's own entries in their menus are for. */
    readonly items: (string | undefined)[];
    tick(...numbers: number[]): Promise<void>;
    untick(...numbers: number[]): Promise<void>;
    open(number: number): Promise<void>;
    menu(number: number): string[];
    choose(label: string, number: number): Promise<void>;
    order(...tiles: number[]): Promise<void>;
}
