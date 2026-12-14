// Proves what scripts/bench.mjs makes of Glint's numbers (scripts/lib/bench-report.mjs).
//
// Usage: node scripts/lib/bench-report.test.mjs      (npm run test:bench)

import assert from "node:assert/strict";
import { against, lastTime, measureOf, readStart } from "./bench-report.mjs";

let checks = 0;
const check = (name, fn) => {
    fn();
    checks++;
    console.log(`  ok  ${name}`);
};

check("the start's file is read mark by mark", () => {
    // As glint-core's `bench_first_folder` writes it. Read as one number, the whole file is NaN.
    const file = "231.4\n     12.3  single instance\n    198.0  window opened\n    231.4  first folder painted\n";
    const marks = [
        ["single instance", 12.3],
        ["window opened", 198],
        ["first folder painted", 231.4],
    ];
    assert.deepEqual(readStart(file), marks);
    assert.deepEqual(readStart(file.replaceAll("\n", "\r\n")), marks);
});

check("a launch that timed nothing is an error, not 0 ms", () => {
    assert.throws(() => readStart(""), /no start was timed/);
    assert.throws(() => readStart("0.0\n"), /no start was timed/);
    assert.throws(() => readStart("231.4\n"), /no start was timed/);
    assert.throws(() => readStart("231.4\nnot a mark\n"), /not a mark/);
});

check("times come to the same measure glint-core makes of them", () => {
    // The values of glint-core's test `times_come_to_their_percentiles`.
    const hundred = Array.from({ length: 100 }, (_, i) => 100 - i);
    assert.deepEqual(measureOf("draw", hundred), {
        name: "draw",
        medianMs: 51,
        p95Ms: 95,
        p99Ms: 99,
        maxMs: 100,
        bestMs: 1,
        items: 100,
    });
    const few = measureOf("list", [3, 1, 2]);
    assert.deepEqual([few.medianMs, few.p95Ms, few.p99Ms], [2, 3, 3]);
});

check("a run is compared with the newest before it that measured the same", () => {
    const run = (when, more) => ({ when, cpu: "A", measures: ["list"], ...more });
    const now = run(50);
    const runs = [run(30), run(40, { measures: ["copy"] }), run(60), now, run(45, { cpu: "B" }), run(46, { build: "debug" })];
    const list = (r) => r.measures.find((m) => m === "list");
    // By the moment it was run, whatever its file is called.
    assert.equal(lastTime(now, runs, list).run.when, 30);
    assert.equal(lastTime(now, runs, (r) => r.measures.find((m) => m === "copy")).run.when, 40);
    assert.equal(lastTime(now, runs, () => undefined), undefined);
    // A release and a measuring build run the same engine. A debug one doesn't.
    assert.equal(lastTime(run(50, { build: "profiling" }), runs, list).run.when, 30);
    assert.equal(lastTime(run(50, { build: "debug" }), runs, list).run.when, 46);
});

check("a change is said with its sign", () => {
    assert.equal(against(4.5, undefined, "ms"), "4.50 ms");
    assert.equal(against(4.5, 5, "ms"), "4.50 ms (was 5.00, -10.0%)");
    assert.equal(against(6, 5, "MB"), "6.00 MB (was 5.00, +20.0%)");
    assert.equal(against(6, 0, "ms"), "6.00 ms (was 0.00)");
});

console.log(`${checks} checks passed.`);
