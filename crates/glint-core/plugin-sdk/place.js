// Where in a plugin's own files something went wrong, and what, in words that whoever writes the plugin can use.

/** The address of the plugin's folder, once it is known. It ends in "/". */
let home;

/** From now on `address`, which ends in "/", is that of the plugin's folder. */
export function livesIn(address) {
    home = readable(address);
}

/** `address` without its escapes. In a stack the engine writes it like that already. */
function readable(address) {
    try {
        return decodeURIComponent(address);
    } catch {
        return address;
    }
}

/** The path in the plugin's folder that `address` leads to. */
function pathOf(address) {
    const path = readable(address);
    return home && path.startsWith(home) ? path.slice(home.length) : undefined;
}

/**
 * The line of the plugin that `error` comes from. A line of its own files comes before one of a package that it brings
 * along.
 *
 * @returns {{ file: string, line: number, column: number } | undefined}
 */
export function placeOf(error) {
    const places = [];
    for (const [, address, line, column] of `${error?.stack}`.matchAll(/(file:\/\/.+?):(\d+):(\d+)\)?$/gm)) {
        const file = pathOf(address);
        if (file) places.push({ file, line: Number(line), column: Number(column) });
    }
    return places.find(({ file }) => !file.startsWith("lib/")) ?? places[0];
}

const CAN_USE = "The code can use the module `glint`, and the files in the plugin's folder";
const PACKAGES = "A package of npm comes along in the plugin's folder `lib`, and is imported from there";
const WHOLE_NAME = 'An import has the whole name of the file: "./tables.ts"';

/** What the engine says of an import that can't be, and what is to be said of it. */
const IMPORTS = [
    [/^TypeError: Blocked by null entry for "+([^"]+)"/, (name) => `"${name}" isn't there. ${CAN_USE}`],
    [/^TypeError: Import "([^"]+)" not a dependency/, (name) => `"${name}" isn't there. ${CAN_USE}`],
    [
        /^TypeError: Module not found "([^"]+)"/,
        (address) => `There is no "${pathOf(address) ?? address}". ${WHOLE_NAME}`,
    ],
    [/^TypeError: npm specifiers were requested/, () => PACKAGES],
    [/^\w+: Requires import access to "([^":]+)/, (host) => `Nothing is loaded from ${host}. ${CAN_USE}`],
    [/^\w+: Requires read access to "([^"]+)"/, (path) => `"${path}" isn't in the plugin's folder. ${CAN_USE}`],
    [/^TypeError: (SyntaxError: .*)/, (what) => what],
];

/** What `error` says is wrong, in a line. {@link placeOf} says where. */
export function faultIn(error) {
    const [said] = String(error).split("\n", 1);
    for (const [pattern, words] of IMPORTS) {
        const found = pattern.exec(said);
        if (found) return words(found[1]);
    }
    return said.replace(/ at file:\/\/.+:\d+:\d+$/, "");
}
