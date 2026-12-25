// Numbers, dates and sentences, as the rest of Glint writes them.

import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import { app, format, words } from "../glint.js";
import { localeOf } from "../now.js";

const ENGLISH = { ...app };
const of = (region) => ({ region, locale: localeOf({ region }) });
const GERMAN = { language: "de", ...of("de-DE"), decimal: ",", group: "." };
const ARABIC = { language: "ar", ...of("ar-SA"), isRightToLeft: true };

afterEach(() => Object.assign(app, ENGLISH));

test("a size has the unit in which it is short", () => {
    const sizes = [0, 1, 1023, 1024, 1536, 10_239, 10_240, 1_048_575, 5_000_000, 123_456_789_012, 2 ** 80];
    const written = [
        "0 B",
        "1 B",
        "1,023 B",
        "1.0 KB",
        "1.5 KB",
        "10.0 KB",
        "10 KB",
        "1,024 KB",
        "4.8 MB",
        "115 GB",
        "1,048,576 EB",
    ];
    assert.deepEqual(sizes.map(format.size), written);
    Object.assign(app, GERMAN);
    assert.deepEqual([1023, 1536].map(format.size), ["1.023 B", "1,5 KB"]);
    Object.assign(app, ENGLISH, { language: "ru" });
    assert.deepEqual([512, 1536, 12 * 2 ** 20].map(format.size), ["512 Б", "1.5 КБ", "12 МБ"]);
});

test("a number has the marks of the region", () => {
    assert.deepEqual(
        [1234567.891, 0.5, -3].map((number) => format.number(number)),
        ["1,234,567.891", "0.5", "-3"],
    );
    assert.equal(format.number(2 / 3, 1), "0.7");
    Object.assign(app, GERMAN);
    assert.equal(format.number(1234.5), "1.234,5");
    // The digits stay those of the rest of Glint, whatever the region has.
    Object.assign(app, ENGLISH, ARABIC);
    assert.equal(format.number(1234.5), "1,234.5");
});

test("a duration is as a player shows it", () => {
    const written = [0, 5, 65, 3600, 36_061.4].map((seconds) => format.duration(seconds));
    assert.deepEqual(written, ["0:00", "0:05", "1:05", "1:00:00", "10:01:01"]);
    assert.deepEqual([format.duration(59.996, 2), format.duration(5.5, 2)], ["1:00.00", "0:05.50"]);
    Object.assign(app, GERMAN);
    assert.equal(format.duration(61.25, 1), "1:01,3");
});

test("a list is as the interface's language has it", () => {
    assert.equal(format.list(["a", 2, "c"]), "a, 2, and c");
    Object.assign(app, GERMAN);
    assert.equal(format.list(new Set(["a", "b"])), "a und b");
    Object.assign(app, ENGLISH, ARABIC);
    assert.equal(format.list(["a.txt", "b"]), "\u202aa.txt\u202c و\u202ab\u202c");
});

test("what is known of one thing stands without an and, and what isn't known is left out", () => {
    const facts = (rate) => format.facts(["1920 × 1080", undefined, rate, "", null, false, 0, 1500]);
    assert.equal(facts("30 fps"), "1920 × 1080, 30 fps, 0, 1,500");
    Object.assign(app, ENGLISH, { language: "zh-CN" });
    assert.equal(facts("每秒 30 帧"), "1920 × 1080，每秒 30 帧，0，1,500");
    Object.assign(app, ENGLISH, ARABIC);
    assert.equal(facts("30 إطار"), "\u200f\u202a1920 × 1080\u202c، \u202b30 إطار\u202c، 0، 1,500");
    assert.equal(format.facts(["HDR", "10 bit"]), "\u200f\u202aHDR\u202c\u200f، \u202a10 bit\u202c");
    assert.equal(format.facts(["a.txt", ""]), "\u202aa.txt\u202c", "one by itself");
    assert.equal(format.list([]), "");
});

/** `date` as it is written, with the usual space for each kind of it. */
const dated = (date, options) => format.date(date, options).replace(/\s/g, " ");

test("a date is as the region has it", () => {
    const date = new Date(2026, 11, 23, 4, 5);
    assert.equal(dated(date), "Dec 23, 2026 4:05 AM");
    assert.equal(dated(date, { seconds: true }), "Dec 23, 2026 4:05:00 AM");
    assert.equal(dated(date, { time: false }), "Dec 23, 2026");
    Object.assign(app, GERMAN);
    assert.equal(dated(date), "23. Dez. 2026 04:05");
});

test("a date can be that of a clock elsewhere", () => {
    const midnight = Date.UTC(2026, 11, 24);
    const there = ["UTC", "America/New_York", "Asia/Tokyo"].map((timeZone) => dated(midnight, { timeZone }));
    assert.deepEqual(there, ["Dec 24, 2026 12:00 AM", "Dec 23, 2026 7:00 PM", "Dec 24, 2026 9:00 AM"]);
    assert.equal(dated(midnight, { time: false, timeZone: "America/New_York" }), "Dec 23, 2026");
});

test("a date has the clock and the calendar that are set in Windows", () => {
    const written = (region, set) => {
        Object.assign(app, { locale: localeOf({ region, ...set }) });
        return dated(new Date(2026, 1, 25, 21, 13));
    };
    assert.equal(written("en-US", { hourCycle: "h23", calendar: "gregory" }), "Feb 25, 2026 21:13");
    assert.equal(written("de-DE", { hourCycle: "h12" }), "25. Feb. 2026 9:13 PM");
    assert.equal(written("ar-SA", { calendar: "gregory" }), "25 فبراير 2026 9:13 م");
    assert.match(written("ar-SA", { calendar: "islamic-umalqura" }), /^8 رمضان 1447 .*9:13 م$/);
    assert.equal(written("A region of my own"), "Feb 25, 2026 9:13 PM");
});

test("a sentence is said in the interface's language, or as it is", () => {
    const say = words({
        de: { "Open {name}": "{name} öffnen", "{n} files": { one: "{n} Datei", other: "{n} Dateien" } },
        en: { "{n} files": { one: "{n} file", other: "{n} files" } },
        pt: { Rows: "Linhas" },
    });
    assert.equal(say("Open {name}", { name: "a.txt" }), "Open a.txt");
    assert.deepEqual(
        [1, 2000].map((n) => say("{n} files", { n })),
        ["1 file", "2,000 files"],
    );
    Object.assign(app, GERMAN);
    assert.equal(say("Open {name}", { name: "a.txt" }), "a.txt öffnen");
    assert.deepEqual(
        [1, 2000].map((n) => say("{n} files", { n })),
        ["1 Datei", "2.000 Dateien"],
    );
    assert.equal(say("Rows"), "Rows");
    Object.assign(app, { language: "pt-BR" });
    assert.equal(say("Rows"), "Linhas");
    assert.equal(say("{n} files", { n: 1 }), "1 file");
    assert.equal(say("Not {there}"), "Not {there}");
});
