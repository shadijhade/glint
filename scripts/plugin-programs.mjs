// The programs of Glint's own plugins (plugin.json's `native`) on their way into glint-plugins. GitHub builds and signs
// them (.github/workflows/plugins.yml), as it does Glint itself, so nobody needs the update key on a PC of their own:
//
//   gh workflow run plugins.yml --ref master -f plugins="theme-studio@2.0.1"
//   node scripts/plugin-programs.mjs take <the run's number> <the folder with glint-plugins>
//
// Usage: node scripts/plugin-programs.mjs build <plugins> <to>
//        node scripts/plugin-programs.mjs sign <plugins> <from> <to>
//        node scripts/plugin-programs.mjs take <run> <folder>
//   build   builds the programs of <plugins>, "<id>@<version>" each with a space between them, checks that Windows 10 has
//           what they import, and puts them into the folder <to>
//   sign    signs the programs of <plugins> that `build` put into <from>, each in a folder of its plugin in <to>, beside a
//           plugin.json with nothing but the version and the signature. It goes by what it is told and not by anything that
//           the build wrote. The key and its password are where update-key.mjs looks for them
//   take    puts what a run of the workflow signed into a folder with glint-plugins: each program into plugins/<id>, and its
//           signature into the plugin.json there. It takes none of them unless all were signed as what those say they are.
//           In place of the run's number it can be a folder that `sign` wrote

import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkSignature } from "./lib/minisign.mjs";
import { REPO, root, targetDir, updatePubkey } from "./lib/project.mjs";
import { signPlugin } from "./sign-plugin.mjs";
import { unlockUpdateKey } from "./update-key.mjs";

const readJson = (path) => JSON.parse(readFileSync(path, "utf8"));

/** Runs `program` in Glint's folder and returns what it printed where `isRead`. Throws when it fails. */
function run(program, args, { isRead = false } = {}) {
    const ran = spawnSync(program, args, { cwd: root, encoding: "utf8", maxBuffer: 64 << 20, stdio: ["ignore", isRead ? "pipe" : "inherit", "inherit"] });
    if (ran.error || ran.status !== 0) throw new Error(`${program} ${args.slice(0, 2).join(" ")} didn't work${ran.error ? `: ${ran.error.message}` : ""}`);
    return ran.stdout;
}

/** The plugins that `asked` names, { id, version, exe } each: a plugin's program is always called glint-<id>. */
function pluginsIn(asked) {
    const plugins = asked.split(/\s+/).filter(Boolean).map((one) => {
        const [, id, version] = /^([a-z0-9]+(?:-[a-z0-9]+)*)@(\d+\.\d+\.\d+)$/.exec(one) ?? [];
        if (!id) throw new Error(`"${one}" isn't a plugin and its version, such as theme-studio@2.0.1`);
        return { id, version, exe: `glint-${id}.exe` };
    });
    if (!plugins.length) throw new Error("no plugin is named");
    if (new Set(plugins.map(({ id }) => id)).size < plugins.length) throw new Error("a plugin is named twice");
    return plugins;
}

function build(asked, to) {
    const plugins = pluginsIn(asked);
    const { packages } = JSON.parse(run("cargo", ["metadata", "--no-deps", "--format-version", "1"], { isRead: true }));
    const makers = plugins.map(({ id, exe }) => {
        const maker = packages.find(({ targets }) => targets.some(({ kind, name }) => kind.includes("bin") && name === `glint-${id}`));
        if (!maker) throw new Error(`No crate here makes ${exe}`);
        return { exe, maker: maker.name };
    });
    mkdirSync(to, { recursive: true });
    // One after the other: in one build each would also get what the others ask of the crates that they share.
    for (const { exe, maker } of makers) {
        run("cargo", ["build", "--release", "--locked", "-p", maker]);
        const program = join(targetDir(), "release", exe);
        run(process.execPath, [join(root, "scripts", "check-imports.mjs"), program]);
        copyFileSync(program, join(to, exe));
    }
}

async function sign(asked, from, to) {
    const plugins = pluginsIn(asked);
    const key = unlockUpdateKey({ expectedPublicKey: updatePubkey() });
    for (const { id, version, exe } of plugins) {
        // The signature goes for the program's bytes, for the plugin, which is the folder's name, and for its version.
        const folder = join(to, id);
        mkdirSync(folder, { recursive: true });
        copyFileSync(join(from, exe), join(folder, exe));
        writeFileSync(join(folder, "plugin.json"), `${JSON.stringify({ version, native: { exe, sig: "" } }, undefined, 4)}\n`);
        await signPlugin(folder, key);
        console.log(`✓ ${exe} is signed as the program of ${id} ${version}.`);
    }
}

/** What to write where for the plugin `id` that was signed in `signed`. Throws when it isn't what glint-plugins at `folder` has. */
function taking(signed, id, folder) {
    const { version, native } = readJson(join(signed, id, "plugin.json"));
    const program = join(signed, id, native.exe);
    const { problems, comment } = checkSignature(readFileSync(program), native.sig, updatePubkey());
    const isOurs = comment.file === `${id}/${native.exe}@${version}` && comment.version === undefined;
    if (problems.length || !isOurs) throw new Error(`${id}: the signature doesn't hold: ${problems.join("; ") || comment.file}`);

    const path = join(folder, "plugins", id, "plugin.json");
    const text = readFileSync(path, "utf8");
    const there = JSON.parse(text);
    if (there.version !== version || there.native?.exe !== native.exe) {
        throw new Error(`${native.exe} was signed for ${id} ${version}, and ${path} has ${there.native?.exe ?? "no program"} in ${there.version}`);
    }
    // As it is written, but for the one value.
    const places = text.match(/"sig"\s*:\s*"[^"]*"/g) ?? [];
    if (places.length !== 1) throw new Error(`${path} has no one place for the signature, \`native.sig\``);
    return { program, to: join(folder, "plugins", id, native.exe), path, text: text.replace(places[0], `"sig": "${native.sig}"`), said: `${id} ${version}` };
}

function take(from, folder) {
    const isHere = existsSync(from);
    const signed = isHere ? from : mkdtempSync(join(tmpdir(), "glint-plugins-"));
    try {
        if (!isHere) run("gh", ["run", "download", from, "--repo", REPO, "--name", "signed-plugins", "--dir", signed]);
        for (const { program, to, path, text, said } of readdirSync(signed).map((id) => taking(signed, id, folder))) {
            copyFileSync(program, to);
            writeFileSync(path, text);
            console.log(`✓ ${said} has its program, and plugin.json the signature.`);
        }
    } finally {
        if (!isHere) rmSync(signed, { recursive: true, force: true });
    }
}

const [what, ...given] = process.argv.slice(2);
const does = { build, sign, take }[what];
if (!does || given.length !== does.length) {
    console.error("Usage: node scripts/plugin-programs.mjs build <plugins> <to> | sign <plugins> <from> <to> | take <run> <folder>");
    process.exit(2);
}
try {
    await does(...given);
} catch (e) {
    console.error(`\n✗ ${e.message}`);
    process.exit(1);
}
