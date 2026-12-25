// Writes which signs plugins can name for their commands, places, buttons, tabs and menus: signs.json and signs.d.ts in
// crates/glint-core/plugin-sdk. They are Lucide's icons, as the crate gpui-kit-assets has them, by the names they have at
// https://lucide.dev/icons, with the words that people find them by there.
//
// Run it when that crate has changed: the test `each_sign_that_a_plugin_can_name_is_there` (glint-views) fails until
// then. Lucide calls some of its icons something else from time to time, and a plugin that has the older name keeps its
// sign for good. The words and the older names are read from Lucide's repository, with `gh`, and an older name that
// signs.json has already stays in it.
//
// Usage: node scripts/signs.mjs

import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { windowsPackages } from "./lib/metadata.mjs";
import { root } from "./lib/project.mjs";

/** How many files of Lucide's repository are asked for at once. */
const AT_ONCE = 120;

const sdk = join(root, "crates", "glint-core", "plugin-sdk");
const file = join(sdk, "signs.json");
const listed = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : { names: {}, before: {} };

const { dir } = windowsPackages().find(({ name }) => name === "gpui-kit-assets");
const { version } = JSON.parse(readFileSync(join(dir, "lucide.json"), "utf8"));
const drawn = readdirSync(join(dir, "assets", "icons")).map((name) => name.slice(0, -".svg".length));

/** What Lucide's repository has of the icons called `names`, one after another: nothing of those that aren't its own. */
function aboutEach(names) {
    const files = names.map((name, n) => `a${n}: object(expression: "${version}:icons/${name}.json") { ...text }`);
    const lucide = `repository(owner: "lucide-icons", name: "lucide") { ${files.join(" ")} }`;
    const query = `query { ${lucide} } fragment text on Blob { text }`;
    const said = execFileSync("gh", ["api", "graphql", "-f", `query=${query}`], { encoding: "utf8" });
    const { repository } = JSON.parse(said).data;
    return names.map((name, n) => ({ name, about: repository[`a${n}`] && JSON.parse(repository[`a${n}`].text) }));
}

const parts = Array.from({ length: Math.ceil(drawn.length / AT_ONCE) }, (_, n) => n * AT_ONCE);
const icons = parts.flatMap((at) => aboutEach(drawn.slice(at, at + AT_ONCE))).filter(({ about }) => about);
icons.sort((one, other) => (one.name < other.name ? -1 : 1));
const names = new Map(icons.map(({ name, about }) => [name, about.tags.map((words) => words.replace(/\s+/g, " "))]));
const before = new Map(Object.entries(listed.before));
for (const { name, about } of icons) for (const alias of about.aliases ?? []) before.set(alias.name, name);

/** What the sign that was called `name` once is called now. `undefined` when it is gone. */
function today(name) {
    const passed = new Set();
    while (name !== undefined && !names.has(name) && !passed.has(name)) {
        passed.add(name);
        name = before.get(name);
    }
    return names.has(name) ? name : undefined;
}

const older = [...new Set([...Object.keys(listed.names), ...before.keys()])].filter((name) => !names.has(name)).sort();
const gone = older.filter((name) => !today(name));
if (gone.length) {
    console.error(`✗ Lucide ${version} no longer has ${gone.join(", ")}`);
    console.error("  Add each to `before` in signs.json, with the icon that comes nearest to it, and run this again.");
    process.exit(1);
}

const written = (value) => JSON.stringify(value).replaceAll('","', '", "');
const object = (entries) => entries.map(([name, value]) => `    "${name}": ${written(value)}`).join(",\n");
const renamed = older.map((name) => [name, today(name)]);
writeFileSync(file, `{\n  "names": {\n${object([...names])}\n  },\n  "before": {\n${object(renamed)}\n  }\n}\n`);
const each = (entries) => entries.map(([name, words]) => `    | "${name}" // ${words}`).join("\n");
const types = `// The names of all signs, with words to find each by. They are Lucide's: ISC License, https://lucide.dev/license.
// \`scripts/signs.mjs\` in Glint's repository writes this file.

/**
 * The name of a sign, as https://lucide.dev/icons has it. Behind each are the words that people find it by there. What
 * some of them were called before stands at the end, and goes on to work.
 *
 * Name the one that is right in English. Where the interface is read from the right, arrows and chevrons to the left point
 * to the right, and the other way round: "arrow-left" leads back in every language.
 */
export type Sign =
${each([...names].map(([name, words]) => [name, words.join(", ")]))}
    // What some of them were called before, and the names they have today.
${each(renamed).replace(/(?= \/\/ .*$)/, ";")}
`;
writeFileSync(join(sdk, "signs.d.ts"), types);
console.log(`${names.size} signs of Lucide ${version}, and ${older.length} older names`);
