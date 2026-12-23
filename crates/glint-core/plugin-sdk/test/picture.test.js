// Pictures as a plugin has them: steps, which Glint does.

import assert from "node:assert/strict";
import { test } from "node:test";
import { pictureOf, plugin, ui } from "../glint.js";
import { startGlint } from "../test.js";

const PHOTO = "D:\\Photos\\cat.jpg";

/** What `work` makes of the photo, which is 4000 pixels wide and 3000 high. */
async function makes(work) {
    let made;
    const manifest = {
        commands: [{ label: "Do", call: "do" }],
        may: [
            { read: "chosen", why: "Shows it" },
            { write: "beside", why: "Writes it" },
        ],
    };
    const glint = await startGlint({
        plugin: plugin({ commands: { do: async ({ items: [item] }) => void (made = await work(item)) } }),
        manifest,
        files: { [PHOTO]: { width: 4000, height: 3000 } },
    });
    await glint.run("Do", PHOTO);
    return { made, glint };
}

test("each step gives another picture", async () => {
    const { made } = await makes(async (item) => {
        const whole = item.picture();
        const steps = [
            whole,
            whole.fit(800),
            whole.fit(5000),
            whole.fit(800, 300),
            whole.turn(-90),
            whole.turn(450).fit(300),
            whole.turn(180),
            whole.crop(3000, 0, 2000, 500),
            whole.resize(10, 20).flip("sideways").adjust({ brightness: 10 }).sharpen(),
            whole.fit(100).on(500, 400, "#000000").put(whole, 0, 0),
        ];
        return Promise.all(steps.map((picture) => picture.size()));
    });
    assert.deepEqual(
        made.map(({ width, height }) => `${width} × ${height}`),
        [
            "4000 × 3000",
            "800 × 600",
            "4000 × 3000",
            "400 × 300",
            "3000 × 4000",
            "225 × 300",
            "4000 × 3000",
            "1000 × 500",
            "10 × 20",
            "500 × 400",
        ],
    );
});

test("a picture that is written says in a test what it is made of", async () => {
    const { glint } = await makes(async (item) => {
        const small = await item.picture().fit(400).encode("jpeg", { quality: 70 });
        const written = await item.beside("small.jpg").write(small);
        // It can be read again, as the file that Glint writes.
        return item.beside("smaller.png").write(await written.picture().fit(200).encode("png"));
    });
    const { file, changed, ...rest } = JSON.parse(glint.text("D:\\Photos\\small.jpg"));
    assert.equal(file, PHOTO);
    assert.deepEqual(rest, { as: "jpeg", quality: 70, width: 400, height: 300, steps: [{ fit: [400, 400] }] });
    const { width, height } = JSON.parse(glint.text("D:\\Photos\\smaller.png"));
    assert.deepEqual([width, height], [200, 150]);
});

test("a picture has the size and the pages that its file has", async () => {
    const png = new Uint8Array(33);
    new DataView(png.buffer).setUint32(0, 0x89504e47);
    new DataView(png.buffer).setUint32(16, 640);
    new DataView(png.buffer).setUint32(20, 480);
    // What a camera wrote stands before the part that says how large it is.
    const jpeg = Uint8Array.from([255, 0xd8, 255, 0xe1, 0, 4, 1, 2, 255, 0xc2, 0, 11, 8, 1, 44, 1, 144, 1, 1, 17, 0]);
    const manifest = { commands: [{ label: "Do", call: "do" }], may: [{ read: "chosen", why: "Looks" }] };
    let made;
    const sizes = async ({ items }) => {
        const pictures = [...items.map((item) => item.picture()), pictureOf(png).turn(90), pictureOf(jpeg)];
        made = await Promise.all(pictures.map((picture) => picture.size()));
    };
    const glint = await startGlint({
        plugin: plugin({ commands: { do: sizes } }),
        manifest,
        files: { "D:\\a.pdf": { width: 794, height: 1123, pages: 12 }, "D:\\b.png": png },
    });
    await glint.run("Do", "D:\\a.pdf", "D:\\b.png");
    assert.deepEqual(made, [
        { width: 794, height: 1123, pages: 12 },
        { width: 640, height: 480, pages: 1 },
        { width: 480, height: 640, pages: 1 },
        { width: 400, height: 300, pages: 1 },
    ]);
});

test("a test makes the files that are written of pictures", async () => {
    const encodes = ({ as, width, height, steps }) => `${as} ${width} × ${height} ${steps.length}`;
    const write = async ({ items: [item] }) =>
        void (await item.beside("b.jpg").write(await item.picture().fit(100).encode("jpeg")));
    const glint = await startGlint({
        plugin: plugin({ commands: { write } }),
        manifest: {
            commands: [{ label: "Write", call: "write" }],
            may: [
                { read: "chosen", why: "Reads it" },
                { write: "beside", why: "Writes one" },
            ],
        },
        files: { [PHOTO]: { width: 4000, height: 3000 } },
        encodes,
    });
    await glint.run("Write", PHOTO);
    assert.equal(glint.text("D:\\Photos\\b.jpg"), "jpeg 100 × 75 1");
});

test("pixels come back as they were given", async () => {
    const data = new Uint8Array([1, 2, 3, 255, 4, 5, 6, 255]);
    const { made } = await makes(async (item) => [
        await pictureOf({ data, width: 2, height: 1 }).pixels(),
        await item.picture().fit(2).pixels(),
    ]);
    assert.deepEqual([made[0].width, made[0].height, [...made[0].data]], [2, 1, [...data]]);
    assert.deepEqual([made[1].width, made[1].height, made[1].data.length], [2, 2, 16]);
});

test("mistakes are told where they are made", async () => {
    const tried = (work) => makes(work).then(undefined, ({ message }) => message);
    assert.match(await tried((item) => item.picture().turn(45)), /RangeError: A picture is turned by a multiple of 90/);
    assert.match(await tried((item) => item.picture().encode("webp")), /Glint writes no pictures of the type "webp"/);
    assert.match(await tried(() => pictureOf(5)), /TypeError: Neither a text nor bytes: 5/);
});

test("a page shows a picture without its bytes going anywhere", async () => {
    const manifest = { commands: [{ label: "Do", call: "do" }] };
    const glint = await startGlint({
        plugin: plugin({ commands: { do: ({ items: [item] }) => ui.compare(item, item.picture().fit(100), "A cat") } }),
        manifest,
        files: { [PHOTO]: { width: 4000, height: 3000 } },
    });
    const { blocks, pictures } = await glint.run("Do", PHOTO);
    const changed = Date.UTC(2026, 0, 1);
    assert.equal(pictures.length, 0);
    assert.deepEqual(blocks[0].compare, [
        { file: PHOTO, changed },
        { file: PHOTO, changed, steps: [{ fit: [100, 100] }] },
    ]);
});
