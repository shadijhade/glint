// Runs a script beside the Theme Studio's TypeScript, so that it can ask the studio what it makes. A script says
// `studio/…` for plugins/theme-studio and `sdk/…` for the plugins' SDK.
//
// GLINT_PLUGINS is where the plugins' repository is. GLINT_PLUGIN_ENGINE is deno.exe, where it isn't the one that
// Glint has fetched for its plugins.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const deno =
    process.env.GLINT_PLUGIN_ENGINE ??
    join(process.env.LOCALAPPDATA ?? "", "com.shado.shadui-ripgrep/tools/deno/deno.exe");
const plugins = process.env.GLINT_PLUGINS;
if (!plugins || !existsSync(join(plugins, "plugins/theme-studio/main.ts"))) {
    console.error("Say where the plugins' repository is: GLINT_PLUGINS=D:/glint-plugins");
    process.exit(2);
}
if (!existsSync(deno)) {
    console.error(`${deno} isn't there: say where deno.exe is with GLINT_PLUGIN_ENGINE`);
    process.exit(2);
}
const at = (path) => pathToFileURL(join(plugins, path)).href;
const map = join(mkdtempSync(join(tmpdir(), "golden-")), "imports.json");
const imports = {
    glint: at("sdk/glint.js"),
    "glint/test": at("sdk/test.js"),
    "sdk/": `${at("sdk")}/`,
    "studio/": `${at("plugins/theme-studio")}/`,
};
writeFileSync(map, JSON.stringify({ imports }));

/** What `script` prints with `args`, the code that it ends with, and what it says of an error. */
export const printed = (script, args = []) =>
    new Promise((done) => {
        const flags = ["run", "-A", "--no-lock", "--import-map", map, script, ...args];
        const run = spawn(deno, flags, { cwd: dirname(script), env: { ...process.env, NO_COLOR: "1" } });
        const out = [];
        let said = "";
        run.stdout.on("data", (part) => out.push(part));
        run.stderr.on("data", (part) => (said += part));
        run.on("close", (code) => done({ code, said, text: Buffer.concat(out).toString("utf8") }));
    });
