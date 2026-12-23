// Starts Deno on the code of a plugin, shut in as Glint has it (`plugins/engine.rs`): it can read the plugin's folder
// and the module `glint`, and nothing else. Nor does it get to know what is in the environment.

import { spawn } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import process from "node:process";
import { fileURLToPath, pathToFileURL } from "node:url";

/** The folder of the module. */
const MODULE = new URL("../", import.meta.url);

const FLAGS = ["--quiet", "--no-prompt", "--no-remote", "--no-npm", "-P=plugin", "--v8-flags=--max-old-space-size=384"];

/** What a program needs of the environment, and what Deno is told besides. */
export const environment = () => {
    const kept = ["SystemRoot", "TEMP", "TMP", "TMPDIR", "DENO_DIR"].filter((name) => process.env[name]);
    const told = { DENO_NO_UPDATE_CHECK: "1", DENO_NO_PACKAGE_JSON: "1", DENO_DISABLE_NODE_SHIM: "1", NO_COLOR: "1" };
    return { ...Object.fromEntries(kept.map((name) => [name, process.env[name]])), ...told };
};

/** Runs what is in the plugin's folder at `path`. */
export class ShutIn {
    #deno;
    #path;
    #scratch;

    /** @param {string} deno Where Deno is. */
    constructor(path, deno = process.execPath) {
        this.#deno = deno;
        this.#path = path;
        // A list of folders on the command line has its commas, and so can the names of folders.
        this.#scratch = mkdtemp(join(tmpdir(), "glint-check-"));
    }

    /** Starts the module's file `script` with these `args`, and with what `imports` names to import. */
    async start(script, args, imports = "imports.json") {
        const config = join(await this.#scratch, imports.replace("/", "-"));
        await writeFile(
            config,
            JSON.stringify({
                importMap: new URL(imports, MODULE).href,
                lock: false,
                nodeModulesDir: "none",
                permissions: { plugin: { read: [this.#path, fileURLToPath(MODULE)] } },
            }),
        );
        const parts = ["run", ...FLAGS, `--config=${config}`, fileURLToPath(new URL(script, MODULE)), ...args];
        return spawn(this.#deno, parts, { env: environment(), windowsHide: true });
    }

    /** The address of the file with this `name` in the plugin's folder, or of the folder. */
    address(name = "") {
        return pathToFileURL(join(this.#path, name)).href + (name ? "" : "/");
    }

    async ends() {
        await rm(await this.#scratch, { recursive: true, force: true });
    }
}
