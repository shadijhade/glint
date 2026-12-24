// Pictures. Glint reads, changes and writes them: here is only what is to be done with one, so that a plugin can go on
// with a photo of 50 megapixels as with a small one.

import { bytesOf, together } from "./bytes.js";
import { ask, begin } from "./now.js";

/** A picture: where it comes from, and what is done with it one after another. */
export class Picture {
    #from;
    #steps;

    /**
     * @param {{ file: string } | { data: Uint8Array }} from A file, the bytes of one, or pixels with a width and
     * height.
     */
    constructor(from, steps = []) {
        this.#from = from;
        this.#steps = steps;
    }

    fit(width, height = width) {
        return this.#and({ fit: [width, height] });
    }

    resize(width, height) {
        return this.#and({ resize: [width, height] });
    }

    crop(x, y, width, height) {
        return this.#and({ crop: [x, y, width, height] });
    }

    turn(degrees) {
        const quarters = degrees / 90;
        if (!Number.isInteger(quarters))
            throw new RangeError(`A picture is turned by a multiple of 90, not ${degrees}`);
        return this.#and({ turn: (((quarters % 4) + 4) % 4) * 90 });
    }

    flip(way) {
        return this.#and({ flip: way });
    }

    adjust({ brightness = 0, contrast = 0, saturation = 0 }) {
        return this.#and({ adjust: [brightness, contrast, saturation] });
    }

    sharpen(amount = 50) {
        return this.#and({ sharpen: amount });
    }

    on(width, height, color = "#ffffff") {
        return this.#and({ on: [width, height, color] });
    }

    put(picture, x, y, solid = 100) {
        return this.#and({ put: [pictureOf(picture), x, y, solid] });
    }

    async size() {
        const { answer } = await this.#begin("picture.size");
        return answer;
    }

    async pixels() {
        const { answer, bytes } = await this.#begin("picture.pixels");
        return { ...answer, data: new Uint8ClampedArray(bytes.buffer, bytes.byteOffset, bytes.length) };
    }

    async encode(as, { quality = 85 } = {}) {
        const { answer, bytes } = await this.#begin("picture.encode", { as, quality });
        const parts = [bytes];
        // A large file comes in several messages.
        for (let have = bytes.length; have < answer.size; have += parts.at(-1).length) {
            parts.push((await ask("picture.rest", { rest: answer.rest })).bytes);
        }
        return together(parts);
    }

    /**
     * As Glint gets it. `adds` is given what bytes there are in it, and says where they went.
     *
     * @param {(bytes: Uint8Array) => [at: number, length: number]} adds
     */
    written(adds) {
        const { data, ...from } = this.#from;
        const steps = this.#steps.map(({ put, ...step }) =>
            put ? { put: [put[0].written(adds), ...put.slice(1)] } : step,
        );
        return { ...from, bytes: data && adds(data), steps: steps.length ? steps : undefined };
    }

    /** As Glint gets it alone, with the bytes that go beside it. */
    packed() {
        const bytes = [];
        let length = 0;
        const picture = this.written((data) => {
            bytes.push(data);
            length += data.length;
            return [length - data.length, data.length];
        });
        return { picture, bytes };
    }

    #and(step) {
        return new Picture(this.#from, [...this.#steps, step]);
    }

    #begin(method, more) {
        const { picture, bytes } = this.packed();
        return begin(method, { picture, ...more }, ...bytes);
    }
}

/** The picture that a plugin gives: one already, that of a file, the bytes of one, or pixels. */
export function pictureOf(picture) {
    if (picture instanceof Picture) return picture;
    // An item. Its module needs this one.
    if (typeof picture.picture === "function") return picture.picture();
    const { data = picture, width, height } = picture;
    const bytes = bytesOf(data);
    if ((width ?? height) !== undefined && bytes.length !== width * height * 4) {
        throw new TypeError(`${bytes.length} bytes for ${width} × ${height} pixels, which have 4 each`);
    }
    return new Picture({ data: bytes, width, height });
}
