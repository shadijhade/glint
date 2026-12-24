// Sentences that are read from the right, with what is read from the left in them.

import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { app } from "../now.js";
import { apart, fromItsSide, inOrder, unmarked } from "../sides.js";
import { format, words } from "../words.js";

const LEFT = "\u202a";
const RIGHT = "\u202b";
const END = "\u202c";
const LEFT_MARK = "\u200e";
const RIGHT_MARK = "\u200f";

beforeEach(() => Object.assign(app, { language: "ar", isRightToLeft: true }));
afterEach(() => Object.assign(app, { language: "en", isRightToLeft: false }));

test("a part has the direction of its first letter", () => {
    assert.equal(apart("a.txt"), `${LEFT}a.txt${END}`);
    assert.equal(apart("تقرير (2).pdf"), `${RIGHT}تقرير (2).pdf${END}`);
    assert.equal(apart("2026-10-14"), `${LEFT}2026-10-14${END}`);
    assert.equal(apart(""), "");
    // What a sentence in a sentence begins with says nothing about it.
    const inner = `${apart("a.txt")} موجود`;
    assert.equal(apart(inner), `${RIGHT}${inner}${END}`);
    const marked = fromItsSide("MP4 في كل مكان");
    assert.equal(apart(marked), `${RIGHT}${RIGHT_MARK}MP4 في كل مكان${END}`);
});

test("no name turns around what comes after it", () => {
    assert.equal(apart("invoice\u202efdp.exe"), `${LEFT}invoicefdp.exe${END}`);
    assert.equal(apart("a\u202c.txt"), `${LEFT}a.txt${END}`);
    assert.equal(apart("a\u2068b\u2069.txt"), `${LEFT}a\u2068b\u2069.txt${END}`);
});

test("a line is read from its side though it begins with a Latin word", () => {
    assert.equal(fromItsSide("MP4، يعمل في كل مكان"), `${RIGHT_MARK}MP4، يعمل في كل مكان`);
    assert.equal(fromItsSide("## PDF إلى صور"), `## ${RIGHT_MARK}PDF إلى صور`);
    assert.equal(fromItsSide("1. Git\n"), "1. Git\n");
    assert.equal(fromItsSide(`«${apart("a")}.ico» هنا`), `${RIGHT_MARK}«${apart("a")}.ico» هنا`);
    // With no word of its own it has the side of its parts.
    const labeled = `${apart("الحجم")}: ${apart("2 MB")}`;
    assert.equal(fromItsSide(labeled), `${RIGHT_MARK}${labeled}`);
    for (const line of ["يعمل MP4", `${apart("a.txt")} موجود`, "MP4", `${apart("تقرير")}, b`, ""]) {
        assert.equal(fromItsSide(line), line);
    }
});

test("a part that only signs set apart from the next stands before it", () => {
    const [a, b, c] = ["a", "b", "ج"].map(apart);
    // These are read from the right, and one begins with something of the other side, one ends with it.
    const [rate, size] = [`${apart("30")} إطار/ث`, `الحجم ${apart("2 MB")}`].map(apart);
    const inTurn = {
        [`${a}، ${rate}`]: `${RIGHT_MARK}${a}${RIGHT_MARK}، ${rate}`,
        [`${size}، ${a}`]: `${RIGHT_MARK}${size}${RIGHT_MARK}، ${a}`,
        [`في ${size}، ${rate}`]: `في ${size}${RIGHT_MARK}، ${rate}`,
        [`${a}، ${b}`]: `${RIGHT_MARK}${a}${RIGHT_MARK}، ${b}`,
        [`خطأ ${a}، ${b}`]: `خطأ ${a}${RIGHT_MARK}، ${b}`,
        [`حجم ${a} (${b})`]: `حجم ${a}${RIGHT_MARK} (${b})`,
        [`في «${a}»: 3`]: `في «${a}${RIGHT_MARK}»: 3`,
        [`في ${a}: PNG`]: `في ${a}${RIGHT_MARK}: PNG`,
    };
    // A word is between them, or the signs belong to a name of which this is a part.
    const asItIs = [
        `${a} و${b}`,
        `في ${a} ${b}`,
        `الملف «${a}.ico» هنا`,
        `في ${c}، ${b}`,
        `في ${rate}، ${size}`,
        `في ${a}، ${size}`,
        `من ${a}/${b}`,
        `في ${apart(`${a}, ${b}`)}`,
        `في ${a}. `,
    ];
    for (const [line, ordered] of Object.entries(inTurn)) {
        assert.equal(fromItsSide(line), ordered);
        assert.equal(fromItsSide(ordered), ordered, "once is enough");
    }
    for (const line of asItIs) assert.equal(fromItsSide(line), line);
});

test("numbers and signs stay beside what they belong to", () => {
    const measures = {
        "أقل من 16 KB": `أقل من ${LEFT}16 KB${END}`,
        "من 5-10 MB، ثم": `من ${LEFT}5-10 MB${END}، ثم`,
        "‫גדול מ-5 GB": `‫גדול מ-${LEFT}5 GB${END}`,
        "حتى -14 LUFS": `حتى ${LEFT}-14 LUFS${END}`,
        "{width} × {height} نقطة": `${LEFT}{width} × {height}${END} نقطة`,
        "{n} mm (مثل {m} mm)": `${LEFT}{n} mm${END} (مثل ${LEFT}{m} mm${END})`,
        "من 95 % أو {n}%": `من ${LEFT}95 %${END} أو ${LEFT}{n}%${END}`,
        "3 ملفات و4 Mbit": "3 ملفات و4 Mbit",
    };
    const signs = {
        "ملف .gitignore هنا": `ملف ${LEFT_MARK}.gitignore هنا`,
        "כל ה-.git": `כל ה-${LEFT_MARK}.git`,
        "מ-{n} קבצים ל-PDF": "מ-{n} קבצים ל-PDF",
        "كل *.tmp و#264653": `كل ${LEFT_MARK}*.tmp و${LEFT_MARK}#264653`,
        "اضغط (Ctrl+=).": `اضغط (Ctrl+=${LEFT_MARK}).`,
        "بلغة C++، أو": `بلغة C++${LEFT_MARK}، أو`,
        "- عنصر": "- عنصر",
        "** مهم **": "** مهم **",
    };
    for (const [sentence, ordered] of Object.entries({ ...measures, ...signs })) {
        assert.equal(inOrder(sentence), ordered);
    }
    assert.equal(inOrder("16 KB of .txt"), "16 KB of .txt", "it isn't read from the right");
});

test("code in a sentence can be copied as it is", () => {
    const say = words({ ar: { "Run `{program} .\\a` for {name}": "نفّذ `{program} .\\a` من أجل {name}" } });
    assert.equal(
        say("Run `{program} .\\a` for {name}", { program: "تجربة.exe", name: "b" }),
        `نفّذ ${LEFT}\`تجربة.exe .\\a\`${END} من أجل ${LEFT}b${END}`,
    );
});

test("a sentence is said with all that in order", () => {
    const say = words({
        ar: {
            "{name} is there": "{name} موجود",
            "MP4, plays everywhere": "MP4، يعمل في كل مكان",
            "{width} × {height}, {size}": "{width} × {height}، {size}",
            "Later by {n}": "التأخير {n}",
        },
    });
    assert.equal(say("{name} is there", { name: "a.txt" }), `${LEFT}a.txt${END} موجود`);
    assert.equal(say("MP4, plays everywhere"), `${RIGHT_MARK}MP4، يعمل في كل مكان`);
    assert.equal(
        say("{width} × {height}, {size}", { width: 1920, height: 1080, size: "2 MB" }),
        `${RIGHT_MARK}${LEFT}1,920 × 1,080${END}${RIGHT_MARK}، ${LEFT}2 MB${END}`,
    );
    assert.deepEqual(
        [2, -2].map((n) => say("Later by {n}", { n })),
        ["التأخير 2", `التأخير ${LEFT}-2${END}`],
    );
    // It has no words for this one, so it is said in English.
    assert.equal(say("Open {name}", { name: "تقرير" }), `Open ${RIGHT}تقرير${END}`);
    assert.equal(format.list(["a.txt", "b"]), `${LEFT}a.txt${END} و${LEFT}b${END}`);
});

test("a name has none of the marks, and where none are set it stays as it is", () => {
    assert.equal(unmarked(`${RIGHT_MARK}${apart("a.txt")}${LEFT_MARK}`), "a.txt");
    Object.assign(app, { language: "en", isRightToLeft: false });
    assert.equal(unmarked("\u200ea.txt"), "\u200ea.txt");
    assert.equal(apart("a\u202e"), "a\u202e");
});
