// A table or the tiles of a page in a test, and what the person does with them. Which of them are ticked goes on from
// one state of the page to the next as in Glint (`glint_model::plugins::page`).

/** A table on a page, or tiles. It is what is there now. */
export class List {
    #id;
    /** What there is, as Glint gets it. */
    #about;
    #ticked = new Set();
    /** What the plugin said last that is ticked, if that counted. */
    #said;
    /** The order that the person put the tiles into, until the page is shown with it. */
    #asked;
    /** Has the plugin's function called that has this name. */
    #press;

    constructor(id, press) {
        this.#id = id;
        this.#press = press;
    }

    /**
     * Takes what is there now. When it `isLate`, the plugin doesn't know yet what the person has ticked since.
     *
     * @param {{ rows?: any[][], each?: any[], pick?: string, picked?: number[] }} about
     */
    takes(about, isLate) {
        const before = this.#about;
        this.#about = about;
        const says = about.picked && new Set(about.picked);
        const isAnother = !before || before.pick !== about.pick;
        const places = isAnother ? [] : placesOf(before, about, this.#asked);
        this.#asked = undefined;
        // A tick goes with what it is on. What is new has one if the plugin says so.
        const goesOn = (ticked) =>
            new Set(
                [...places.keys()].filter((now) =>
                    places[now] === undefined ? says?.has(now) : ticked.has(places[now]),
                ),
            );
        const said = this.#said && goesOn(this.#said);
        // Where only one can be ticked and none is any more, the plugin has it ticked again if it says so.
        const hasNone = about.pick === "one" && this.#ticked.size === 0;
        const saysOthers = () => said?.symmetricDifference(says).size !== 0;
        if (isAnother || (!isLate && says && (hasNone || saysOthers()))) {
            this.#ticked = new Set(says);
            this.#said = says;
            return;
        }
        this.#ticked = goesOn(this.#ticked);
        this.#said = says && said;
        if (about.pick === "one" && this.#ticked.size > 1) {
            this.#ticked = new Set([...this.#ticked].filter((now) => places[now] !== undefined));
        }
    }

    get isTable() {
        return Boolean(this.#about.rows);
    }

    /** What the person can do here: "pick", "open", "order" or "menu". */
    can(what) {
        return Boolean(this.#about[what]);
    }

    get rows() {
        return (this.#about.rows ?? []).map((row) => row.map((value) => value?.file ?? value));
    }

    get heads() {
        return (this.#about.groups ?? []).map(([, head]) => head);
    }

    get tiles() {
        return (this.#about.each ?? []).map(({ picture, ...words }) => words);
    }

    get items() {
        const { rows, items } = this.#about;
        const first = (row) => row?.find((value) => value?.path);
        return [...this.#each.keys()].map((number) => (items?.[number] ?? first(rows?.[number]))?.path);
    }

    get ticked() {
        return [...this.#ticked].sort((one, other) => one - other);
    }

    async tick(...numbers) {
        this.#has(numbers);
        const isOne = this.#about.pick === "one";
        await this.#ticks(isOne ? new Set(numbers.slice(-1)) : this.#ticked.union(new Set(numbers)));
    }

    async untick(...numbers) {
        this.#has(numbers);
        await this.#ticks(this.#ticked.difference(new Set(numbers)));
    }

    async open(number) {
        this.#has([number]);
        if (!this.can("open")) throw new Error(`Nothing is opened in "${this.#id}"`);
        await this.#press(this.#about.open, { row: number });
    }

    menu(number) {
        return this.#entries(number).map(({ label }) => label);
    }

    async choose(label, number) {
        const entries = this.#entries(number);
        const entry = entries.find((entry) => entry.label === label);
        if (!entry) {
            const others = entries.map(({ label }) => label).join(", ") || "there is none";
            throw new Error(`No entry for number ${number} in "${this.#id}" says "${label}": ${others}`);
        }
        await this.#press(entry.press, { row: number });
    }

    async order(...places) {
        this.#has(places);
        if (!this.can("order")) throw new Error(`Nothing can be moved in "${this.#id}"`);
        const { length } = this.#each;
        if (places.length !== length || new Set(places).size !== length) {
            throw new Error(`Each of the ${length} tiles has to have a place`);
        }
        this.#asked = places;
        // Nobody pressed anything for it, as with what is moved in a picture.
        await this.#press(this.#about.order, { order: places }, "move");
    }

    get #each() {
        return this.#about.rows ?? this.#about.each;
    }

    /** The entries that the plugin has in the menu of the one of this number. */
    #entries(number) {
        this.#has([number]);
        return (this.#about.menu ?? []).filter(({ without }) => !without?.includes(number));
    }

    #has(numbers) {
        const { length } = this.#each;
        const none = numbers.find((number) => !(number in this.#each));
        if (none !== undefined) throw new Error(`There is no number ${none} in "${this.#id}": it has ${length}`);
    }

    async #ticks(numbers) {
        if (!this.can("pick")) throw new Error(`Nothing can be ticked in "${this.#id}"`);
        this.#ticked = numbers;
        if (this.#about.change) await this.#press(this.#about.change);
    }
}

/** For each row or tile there is `now`, the number that it had `before`. The person has `asked` for this order. */
function placesOf(before, now, asked) {
    const looks = (all) => all.map((one) => JSON.stringify(one));
    if (now.rows) return stood(looks(before.rows ?? []), looks(now.rows));
    const were = before.each ?? [];
    const of = (tiles) => tiles.map(whatOf);
    if (asked && String(asked.map((number) => whatOf(were[number]))) === String(of(now.each))) return asked;
    const places = stood(looks(were), looks(now.each));
    // One that looks different now, or has something else said of it, is of the same item still.
    const gone = [...were.keys()].filter((number) => !places.includes(number));
    const fresh = [...places.keys()].filter((number) => places[number] === undefined);
    const again = stood(of(gone.map((number) => were[number])), of(fresh.map((number) => now.each[number])));
    fresh.forEach((number, at) => (places[number] = gone[again[at]]));
    return places;
}

/**
 * For each of those there are `now`, the number that it had `before`, or that of the first one like it which is gone.
 */
function stood(before, now) {
    const gone = new Map();
    for (const [number, one] of before.entries()) {
        if (now[number] !== one) gone.set(one, [...(gone.get(one) ?? []), number]);
    }
    return now.map((one, number) => (before[number] === one ? number : gone.get(one)?.shift()));
}

/** What a tile is of: the file in its picture, with the page and the moment there, or else what it is called. */
function whatOf({ picture, title }) {
    const { file, page, at } = picture ?? {};
    return JSON.stringify(file ? [file, page, at] : [title]);
}
