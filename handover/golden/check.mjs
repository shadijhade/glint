// Compares what the scripts beside this one print, which ask the studio's TypeScript what it makes, with
// crates/glint-studio/src/making/gold/<name>.txt.
//
//     node handover/golden/check.mjs                  all of them
//     node handover/golden/check.mjs arms pixels      those whose names begin so
//     node handover/golden/check.mjs agent_guide --write     keeps what it prints, for a new script too
//
// GLINT_PLUGINS says where the plugins' repository is, GLINT_THEMES where the `themes` folder of glint-themes is.
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { printed } from "./deno.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const gold = join(here, "../../crates/glint-studio/src/making/gold");
/** The files that a script of another name makes, with what it is given. */
const also = { effects_whole: ["effects_made", "some"] };

if (!process.env.GLINT_THEMES) console.log("GLINT_THEMES isn't set: poster_themes can't be made");
const args = process.argv.slice(2);
const writes = args.includes("--write");
const wanted = args.filter((arg) => !arg.startsWith("--"));
const isThere = (name) => name in also || existsSync(join(here, `${name}.ts`));
const kept = readdirSync(gold).map((file) => file.replace(/\.txt$/, ""));
const names = [...new Set([...kept, ...wanted])]
    .filter(isThere)
    .filter((name) => !wanted.length || wanted.some((start) => name.startsWith(start)));

const lines = (text) => text.replaceAll("\r\n", "\n").trimEnd();
let bad = 0;
const next = async () => {
    for (let name = names.shift(); name; name = names.shift()) {
        const [script, ...given] = also[name] ?? [name];
        const file = join(gold, `${name}.txt`);
        const { code, said, text } = await printed(join(here, `${script}.ts`), given);
        const same = code === 0 && existsSync(file) && lines(text) === lines(readFileSync(file, "utf8"));
        if (code === 0 && writes && !same) writeFileSync(file, text);
        if (!same) bad += 1;
        console.log(`${same ? "same" : code ? "FAILED" : writes ? "written" : "OTHER"}  ${name}${code ? `\n${said}` : ""}`);
    }
};
await Promise.all(Array.from({ length: 4 }, next));
process.exit(bad && !writes ? 1 : 0);
