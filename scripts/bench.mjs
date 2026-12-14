// `npm run bench [-- <Glint.exe bench options>]`: runs `Glint.exe bench` (glint-core's bench) from the
// newest build there is (release, profiling or debug), saves the run in bench-results/, and compares each
// measure with the last run that had it. Options go through to Glint: `--copy 5000` adds the copy measures,
// `--runs 15` runs each measure more often, `--make 10000` lists and filters 10,000 generated files and
// folders (the same on every PC), and folders (a 100,000-file test folder, say) are listed too.
//
// Two more measure Glint itself, in a build made for it (`cargo build --profile profiling -p glint`, see
// docs/architecture/ui.md) and with a profile of its own, so this PC's Glint and its settings are left alone:
//
// `--start` launches it ten times and reports the time from launch to the first folder painted, and every mark
// on the way (GLINT_BENCH_START).
// `--ui` opens its window on a folder of 100,000 files and scrolls it, points at it, walks through it, filters
// it, shows it as pictures, searches it and shows a copy in its panel, with a pointer, keys and a copy that are
// made up, for a minute or so (glint-ui's selftest/bench.rs). It reports what every frame and folder cost
// (GLINT_FRAME_STATS), and memory.
//
// `--start=<folder>` and `--ui=<folder>` open that folder instead of files made for the run and removed after it.
// Nothing in it is changed. `Glint.exe bench --fill <folder> --make 100000` makes one to keep.

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as pause } from "node:timers/promises";
import { against, lastTime, measureOf, readStart } from "./lib/bench-report.mjs";
import { root, targetDir } from "./lib/project.mjs";

/** How many times `--start` launches Glint. */
const LAUNCHES = 10;
/** How many files the window is measured on, and how many a start opens: a folder like most. */
const MANY = 100_000;
const FEW = 200;
/** What never took the window this long, in ms, is saved and not printed: there are hundreds of such steps. */
const SHORT = 1;

const args = process.argv.slice(2);
const start = take("start");
const ui = take("ui");

const built = (build) => ({ build, exe: join(targetDir(), build, "Glint.exe") });
const [engine] = ["release", "profiling", "debug"]
    .map(built)
    .filter(({ exe }) => existsSync(exe))
    .sort((a, b) => statSync(b.exe).mtimeMs - statSync(a.exe).mtimeMs);
if (!engine) fail("No Glint.exe built yet: run `cargo build --release -p glint` (or a debug build) first.");
const window = built("profiling");
if (start || ui) readyForWindow();

const results = join(root, "bench-results");
mkdirSync(results, { recursive: true });
const out = join(results, `${new Date().toISOString().replace(/[:.]/g, "-")}.json`);
console.log(`${engine.exe}\n`);
const ran = spawnSync(engine.exe, ["bench", "--out", out, ...args], { stdio: ["ignore", "inherit", "inherit"] });
if (ran.status !== 0 || !existsSync(out)) process.exit(ran.status || 1);
const now = { ...JSON.parse(readFileSync(out, "utf8")), build: engine.build };

if (start || ui) {
    const scratch = mkdtempSync(join(tmpdir(), "glint-bench-"));
    let broken;
    try {
        // Each says the folder it was taken on ("" for files made for the run): on another it would be another number.
        if (start) {
            const times = await timeStarts(start.folder || fill(join(scratch, "few"), FEW), scratch);
            now.measures.push(...times.map((m) => ({ ...m, folder: start.folder })));
        }
        if (ui) {
            const seen = await timeWindow(ui.folder || fill(join(scratch, "many"), MANY), scratch);
            now.measures.push(...seen.measures.map((m) => ({ ...m, name: `window ${m.name}`, folder: ui.folder })));
            now.memory = seen.memory.map((m) => ({ ...m, folder: ui.folder }));
        }
    } catch (error) {
        broken = error;
    }
    rmSync(scratch, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
    if (broken) fail(broken.message);
}
writeFileSync(out, JSON.stringify(now, null, 2));
compare();

/** Every measure beside the last run on this PC that took it on the same folder, and what the window's memory came to. */
function compare() {
    const runs = readdirSync(results)
        .filter((f) => f.endsWith(".json"))
        .map((f) => JSON.parse(readFileSync(join(results, f), "utf8")))
        .filter((run) => Array.isArray(run.measures));
    let last;
    const row = (name, of, say) => {
        const found = lastTime(now, runs, of);
        // Said once for the measures that follow: they mostly come from one run.
        if (found && found.run !== last) {
            last = found.run;
            console.log(`\nAgainst the run of ${new Date(last.when).toLocaleString()} (version ${last.version}):`);
        }
        console.log(`  ${name.padEnd(46)} ${say(found?.was)}`);
    };
    const short = now.measures.filter((m) => m.name.startsWith("window ") && m.maxMs < SHORT);
    console.log(`\nSaved as ${out}${short.length ? `, with ${short.length} steps that never took ${SHORT} ms` : ""}.`);
    for (const m of now.measures.filter((m) => !short.includes(m))) {
        row(
            m.name,
            (run) => run.measures.find(({ name, folder }) => name === m.name && folder === m.folder),
            (was) =>
                `${against(m.medianMs, was?.medianMs, "ms").padEnd(34)} p95 ${against(m.p95Ms, was?.p95Ms, "ms").padEnd(34)} max ${m.maxMs.toFixed(2).padStart(8)}  ${m.items}`,
        );
    }
    for (const m of now.memory ?? []) {
        row(
            `memory after ${m.after}`,
            (run) => run.memory?.find(({ after, folder }) => after === m.after && folder === m.folder),
            (was) =>
                `${against(m.privateMb, was?.privateMb, "MB").padEnd(34)} in RAM ${against(m.workingSetMb, was?.workingSetMb, "MB")}`,
        );
    }
}

/** Launches Glint `LAUNCHES` times on `folder`, each until its first folder is painted: a measure for every mark. */
async function timeStarts(folder, scratch) {
    const env = await ownProfile(folder, join(scratch, "start"));
    const file = join(scratch, "start.txt");
    const times = new Map();
    for (let launch = 1; launch <= LAUNCHES; launch++) {
        rmSync(file, { force: true });
        await run({ ...env, GLINT_BENCH_START: file }, 30_000, `launch ${launch}`);
        if (!existsSync(file)) throw new Error(`Launch ${launch} ended without saying how long it took.`);
        for (const [name, ms] of readStart(readFileSync(file, "utf8"))) times.set(name, [...(times.get(name) ?? []), ms]);
        await pause(500);
    }
    return [...times].map(([name, ms]) => measureOf(`start: ${name}`, ms));
}

/** Runs the measured run over `folder` (selftest/bench.rs): the report Glint writes of it. */
async function timeWindow(folder, scratch) {
    const env = await ownProfile(folder, join(scratch, "window"));
    const file = join(scratch, "window.json");
    await run({ ...env, GLINT_SELFTEST: `bench:${folder}`, GLINT_FRAME_STATS: file }, 600_000, "the measured run");
    if (!existsSync(file)) throw new Error("The measured run ended without its numbers.");
    return JSON.parse(readFileSync(file, "utf8"));
}

/**
 * The environment of a Glint with a profile of its own in `home`, whose window has one place on the screen and whose
 * last session showed `folder`: launched once before it is measured, so that a start finds what a start finds.
 */
async function ownProfile(folder, home) {
    const local = join(home, "Local", "com.shado.shadui-ripgrep");
    mkdirSync(join(home, "Roaming"), { recursive: true });
    mkdirSync(local, { recursive: true });
    writeFileSync(join(local, "window.json"), JSON.stringify({ left: 80, top: 60, right: 1680, bottom: 1060, maximized: false }));
    const env = {
        ...process.env,
        APPDATA: join(home, "Roaming"),
        LOCALAPPDATA: join(home, "Local"),
        GLINT_THEME: "light",
        GLINT_LANGUAGE: "en",
    };
    for (const name of ["GLINT_FRAME_LOG", "GLINT_FRAME_STATS", "GLINT_BENCH_START", "GLINT_SELFTEST"]) delete env[name];
    await run({ ...env, GLINT_SELFTEST: `fly:${folder}|wait,quit` }, 60_000, "the launch before the measured ones");
    return env;
}

/** Runs the measuring build until it ends by itself; throws when it doesn't within `most` ms, or ends with an error. */
async function run(env, most, what) {
    const child = spawn(window.exe, [], { env, stdio: ["ignore", "inherit", "inherit"] });
    const late = new AbortController();
    const ended = new Promise((done, failed) => child.on("error", failed).on("exit", done));
    const code = await Promise.race([ended, pause(most, "late", { signal: late.signal })]);
    late.abort();
    if (code === "late") {
        child.kill();
        throw new Error(`Glint didn't end ${what} within ${most / 1000} s.`);
    }
    if (code !== 0) throw new Error(`Glint ended ${what} with exit code ${code}.`);
}

/** Makes `count` generated files in `folder` (glint-core's bench): the folder. */
function fill(folder, count) {
    console.log(`Making ${count.toLocaleString("en")} files…`);
    const made = spawnSync(engine.exe, ["bench", "--fill", folder, "--make", String(count)], { stdio: "inherit" });
    if (made.status !== 0) throw new Error(`Couldn't make the files in ${folder}.`);
    return folder;
}

/** Ends the script unless the measuring build is there and no Glint is open. */
function readyForWindow() {
    if (!existsSync(window.exe)) {
        fail(`No ${window.exe}: --start and --ui measure the build made for it, \`cargo build --profile profiling -p glint\`.`);
    }
    // Two at once take the processor from each other, and a second copy of this build hands its folder to the first
    // and ends without painting anything.
    const list = spawnSync("tasklist", ["/fi", "imagename eq Glint.exe", "/fo", "csv", "/nh"], { encoding: "utf8" });
    const open = [...(list.stdout ?? "").matchAll(/^"Glint\.exe","(\d+)"/gim)].map(([, pid]) => pid);
    if (open.length) fail(`Glint is open (process ${open.join(", ")}): quit it first, from its icon in the tray too.`);
}

/** Takes `--name` or `--name=<folder>` out of the arguments: null when it isn't there. */
function take(name) {
    const at = args.findIndex((arg) => arg === `--${name}` || arg.startsWith(`--${name}=`));
    if (at < 0) return null;
    const [arg] = args.splice(at, 1);
    return { folder: arg.slice(`--${name}=`.length) };
}

function fail(why) {
    console.error(why);
    process.exit(1);
}
