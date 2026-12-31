// Writes the nine word maps of the studio's TypeScript into studio.json beside this file, which fill.py reads.
//
//     node handover/words/studio.mjs
//
// It needs GLINT_PLUGINS, as handover/golden/deno.mjs says.
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { printed } from "../golden/deno.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const { code, said, text } = await printed(join(here, "words.ts"));
if (code) {
    console.error(said);
    process.exit(1);
}
writeFileSync(join(here, "studio.json"), text);
console.log(Object.entries(JSON.parse(text)).map(([code, words]) => `${code}: ${Object.keys(words).length}`).join(", "));
