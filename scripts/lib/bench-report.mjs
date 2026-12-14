// What scripts/bench.mjs makes of the numbers Glint gives it: the start's marks, a measure of several times, and how a
// run compares with the ones before. Nothing here starts a program or reads a file: scripts/lib/bench-report.test.mjs
// tries all of it.

/**
 * The marks of a start as GLINT_BENCH_START's file has them, each as `[name, ms]` from the moment Windows made the
 * process, in the order they were reached. The last is the first folder painted, which the first line says by itself.
 * @param {string} text
 * @returns {[string, number][]}
 */
export function readStart(text) {
    const [whole, ...marks] = text.trim().split(/\r?\n/);
    if (!(Number(whole) > 0) || !marks.length) throw new Error(`no start was timed: ${JSON.stringify(text.slice(0, 80))}`);
    return marks.map((line) => {
        const [, at, name] = /^\s*(-?[\d.]+)\s+(.+)$/.exec(line) ?? [];
        if (!name) throw new Error(`not a mark of the start: ${JSON.stringify(line)}`);
        return [name, Number(at)];
    });
}

/**
 * What `times`, in ms, come to, as glint-core's `Measure::of` has it.
 * @param {string} name
 * @param {number[]} times
 */
export function measureOf(name, times) {
    const sorted = [...times].sort((a, b) => a - b);
    const within = (percent) => sorted[Math.ceil((sorted.length * percent) / 100) - 1];
    return {
        name,
        medianMs: sorted[Math.floor(sorted.length / 2)],
        p95Ms: within(95),
        p99Ms: within(99),
        maxMs: sorted.at(-1),
        bestMs: sorted[0],
        items: sorted.length,
    };
}

/**
 * The newest of `runs` from before `now` that has what `of` takes from a run, on the same processor. A debug build's
 * runs are only compared with each other.
 * @template T
 * @param {{ when: number, cpu: string, build?: string }} now
 * @param {{ when: number, cpu: string, build?: string }[]} runs
 * @param {(run: any) => T | undefined} of
 * @returns {{ run: any, was: T } | undefined}
 */
export function lastTime(now, runs, of) {
    const debug = (run) => run.build === "debug";
    return runs
        .filter((run) => run.when < now.when && run.cpu === now.cpu && debug(run) === debug(now))
        .sort((a, b) => b.when - a.when)
        .map((run) => ({ run, was: of(run) }))
        .find(({ was }) => was !== undefined);
}

/**
 * `now` against `was`: `4.51 ms (was 4.60, -2.0%)`, or the number alone without an earlier one.
 * @param {number} now
 * @param {number | undefined} was
 * @param {string} unit
 */
export function against(now, was, unit) {
    const said = `${now.toFixed(2)} ${unit}`;
    if (was === undefined) return said;
    const change = was === 0 ? "" : `, ${now < was ? "" : "+"}${(((now - was) / was) * 100).toFixed(1)}%`;
    return `${said} (was ${was.toFixed(2)}${change})`;
}
