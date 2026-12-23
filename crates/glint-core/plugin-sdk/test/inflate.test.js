// What unpacks Deflate, held against zlib, which packs what is unpacked here.

import assert from "node:assert/strict";
import { test } from "node:test";
import { deflateRawSync, deflateSync, gzipSync } from "node:zlib";
import { inflate } from "../glint.js";

const PACKS = { raw: deflateRawSync, zlib: deflateSync, gzip: gzipSync };

/** Numbers that are the same each time. */
function numbers() {
    let last = 7;
    return (below) => (last = (last * 1_103_515_245 + 12_345) & 0x7fffffff) % below;
}

/** So many bytes, with runs in them that came before, and as many of the same as `next` says. */
function made(size, next) {
    const bytes = new Uint8Array(size);
    const letters = 1 + next(256);
    for (let at = 0; at < size; at++) bytes[at] = next(5) ? next(letters) : bytes[Math.max(0, at - 1 - next(300))];
    return bytes;
}

const plain = (bytes) => new Uint8Array(bytes);

test("what was packed in any way comes out as it was, and what follows it is left", () => {
    const next = numbers();
    for (let turn = 0; turn < 300; turn++) {
        const bytes = made(next(3) ? next(400) : next(90_000), next);
        const how = { level: next(10), strategy: next(5), windowBits: 9 + next(7), memLevel: 1 + next(9) };
        for (const [format, pack] of Object.entries(PACKS)) {
            const packed = pack(bytes, how);
            const got = inflate(plain([...packed, 1, 2, 3]), { format });
            assert.deepEqual({ ...got, bytes: plain(got.bytes) }, { bytes, length: packed.length, isWhole: true });
        }
    }
});

test("of what is cut off there is all that comes before", () => {
    const next = numbers();
    for (const [format, pack] of Object.entries(PACKS)) {
        const bytes = made(20_000, next);
        const packed = plain(pack(bytes));
        for (let length = 0; length < packed.length; length += 997) {
            const got = inflate(packed.subarray(0, length), { format });
            assert.ok(!got.isWhole);
            assert.deepEqual(plain(got.bytes), bytes.subarray(0, got.bytes.length));
        }
        assert.ok(inflate(packed.subarray(0, -9), { format }).bytes.length > 19_000);
    }
});

test("whatever is wrong in it, unpacking comes to an end", () => {
    const next = numbers();
    const bytes = made(3000, next);
    const packed = plain(deflateSync(bytes));
    for (let turn = 0; turn < 3000; turn++) {
        const wrong = packed.slice();
        wrong[next(wrong.length)] ^= 1 << next(8);
        const got = inflate(wrong);
        // Some bits are for nothing.
        if (got.isWhole) assert.deepEqual(plain(got.bytes), bytes);
    }
    for (const format of Object.keys(PACKS)) {
        for (const bytes of [[], [0], [0x1f, 0x8b], [120, 156], Array(40).fill(255), Array(40).fill(0)]) {
            assert.ok(!inflate(plain(bytes), { format }).isWhole);
        }
    }
});

test("a wrong sum is said, and the bytes are there nonetheless", () => {
    const packed = plain(gzipSync("Hello"));
    packed[packed.length - 8] ^= 1;
    const { bytes, length, isWhole } = inflate(packed, { format: "gzip" });
    assert.equal(new TextDecoder().decode(bytes), "Hello");
    assert.deepEqual([length, isWhole], [packed.length, false]);
});

test("it unpacks no more than it is to", () => {
    const packed = plain(deflateSync(new Uint8Array(1 << 20)));
    assert.ok(inflate(packed, { most: 1 << 20 }).isWhole);
    const { bytes, isWhole } = inflate(packed, { most: 1000 });
    assert.ok(!isWhole && bytes.length <= 1000 && bytes.length > 500);
    assert.throws(() => inflate(packed, { format: "zip" }), /"zip" is none of raw, zlib, gzip/);
});

test("a GZIP can have a name and more before its data", () => {
    const [head, rest] = [[31, 139, 8, 0, 0, 0, 0, 0, 0, 3], plain(gzipSync("Hello")).subarray(10)];
    const more = { 4: [3, 0, 7, 8, 9], 8: [97, 98, 0], 16: [99, 0], 2: [1, 2] };
    for (const flags of [0, 2, 4, 8, 16, 30]) {
        const parts = [4, 8, 16, 2].filter((flag) => flags & flag).flatMap((flag) => more[flag]);
        const packed = plain([...head.with(3, flags), ...parts, ...rest]);
        assert.ok(inflate(packed, { format: "gzip" }).isWhole, `${flags}`);
    }
});
