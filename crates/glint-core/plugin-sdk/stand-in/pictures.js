// Pictures in a test. Nothing is drawn there. A picture has a size and is grey, and the file that is written of one is
// a text that says what it is made of, unless the test makes another.

import { PICTURES } from "../agents.js";
import { bytesOf } from "../bytes.js";

// Agents look at such a text as at the picture that it stands for.
PICTURES["a PNG or a JPEG in a test"] = /^\{"as":"(png"|jpeg)/;

/** The most pixels that Glint gives at once. */
const MOST_PIXELS = 16 << 20;

/** The formats that Glint writes. */
const FORMATS = ["png", "jpeg", "tiff", "bmp", "gif", "heic"];

const GREY = 128;

/** How many bytes of a file come at once. In Glint those are 4 MB, but then no test would see the others come. */
const PIECE = 64;

const nearest = (number) => Math.max(1, Math.round(number));

/** What becomes of the size of a picture with a step. It stays as it is with any other. */
const SIZES = {
    fit([most, highest], [width, height]) {
        const part = Math.min(1, most / width, highest / height);
        return [nearest(width * part), nearest(height * part)];
    },
    resize: ([width, height]) => [nearest(width), nearest(height)],
    crop: ([x, y, wide, high], [width, height]) => [Math.min(wide, width - x), Math.min(high, height - y)],
    turn: (degrees, [width, height]) => (degrees % 180 ? [height, width] : [width, height]),
    on: ([width, height]) => [width, height],
};

export class Pictures {
    #files;
    /** What makes the file that is written of a picture. */
    #encodes;
    /** What there is still to come of the files that were written, by their numbers. */
    #rests = new Map();
    #last = 0;

    constructor(files, encodes = JSON.stringify) {
        this.#files = files;
        this.#encodes = encodes;
    }

    size({ picture }, bytes) {
        const [width, height] = this.#sizeOf(picture, bytes);
        const { pages = 1 } = picture.file ? this.#files.there(picture.file) : {};
        return { answer: { width, height, pages } };
    }

    pixels({ picture }, bytes) {
        const [width, height] = this.#sizeOf(picture, bytes);
        const count = width * height;
        if (count > MOST_PIXELS) throw new Error("The picture is too large to be given as pixels");
        return { answer: { width, height }, bytes: this.#drawn(picture, bytes, { width, height }) };
    }

    encode({ picture, as, quality }, bytes) {
        const [width, height] = this.#sizeOf(picture, bytes);
        if (!FORMATS.includes(as)) throw new TypeError(`Glint writes no pictures of the type "${as}"`);
        const file = bytesOf(this.#encodes({ as, quality, ...picture, width, height }));
        const rest = file.length > PIECE ? (this.#last += 1) : null;
        if (rest) this.#rests.set(rest, file.subarray(PIECE));
        return { answer: { size: file.length, rest }, bytes: file.subarray(0, PIECE) };
    }

    rest({ rest }) {
        const bytes = this.#rests.get(rest);
        if (!bytes) throw new TypeError("no picture with this number is on its way");
        // Who has the last of it doesn't ask again.
        if (bytes.length > PIECE) this.#rests.set(rest, bytes.subarray(PIECE));
        else this.#rests.delete(rest);
        return { bytes: bytes.subarray(0, PIECE) };
    }

    /** The pixels of the `picture`, which has this size after all its steps. */
    #drawn({ file, width, bytes: [at, length] = [], steps }, bytes, size) {
        // As it was given, if it is just that.
        if (width && !steps) return bytes.slice(at, at + length);
        const { pixels = () => new Uint8Array(size.width * size.height * 4).fill(GREY) } = file
            ? this.#files.there(file)
            : {};
        return bytesOf(typeof pixels === "function" ? pixels({ ...size, steps: steps ?? [] }) : pixels);
    }

    /** How wide and high the `picture` is after all its steps. It can be in `bytes`. */
    #sizeOf({ file, width, height, bytes: [at, length] = [], steps = [] }, bytes) {
        const size = file ? this.#inFile(file) : width ? [width, height] : sizeIn(bytes.subarray(at, at + length));
        if (!size) throw new Error("In a test nobody knows how large this picture is: it is no PNG and no JPEG");
        return steps.reduce((size, step) => {
            const [[what, how]] = Object.entries(step);
            return SIZES[what]?.(how, size) ?? size;
        }, size);
    }

    #inFile(path) {
        const bytes = this.#files.contents(path);
        const { width, height } = this.#files.there(path);
        const size = width ? [width, height] : sizeIn(bytes);
        if (size) return size;
        try {
            // One that the plugin has written.
            const written = JSON.parse(new TextDecoder().decode(bytes));
            return [written.width, written.height];
        } catch {
            throw new Error(`${path}: it is no picture. In a test, one is \`{ width: 4000, height: 3000 }\``);
        }
    }
}

/** How wide and high the PNG or the JPEG is that these `bytes` are. Nothing is said of any other. */
function sizeIn(bytes) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
    if (bytes.length > 24 && view.getUint32(0) === 0x89504e47) return [view.getUint32(16), view.getUint32(20)];
    if (bytes.length < 4 || view.getUint16(0) !== 0xffd8) return undefined;
    // One part after another, each with its length, up to the one that says it: C0 to CF but for C4, C8 and CC.
    for (let at = 2; at + 9 < bytes.length; at += 2 + view.getUint16(at + 2)) {
        const isFrame = (bytes[at + 1] & 0xf0) === 0xc0 && ![0xc4, 0xc8, 0xcc].includes(bytes[at + 1]);
        if (isFrame) return [view.getUint16(at + 7), view.getUint16(at + 5)];
    }
}
