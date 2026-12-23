// Unpacks what was packed with Deflate (RFC 1951): the data in a PNG, a PDF, a GZIP or a ZIP.
//
// `DecompressionStream` does that too. But most formats have other bytes behind the packed ones, and it neither says
// where those begin nor gives all that comes before them. The same goes for files that are cut off, or broken in one
// place.

/** The most bytes that are unpacked, when nothing is said: a small file can hold more than there is memory for. */
const MOST = 256 << 20;

/**
 * The lengths of the runs that are taken over from before, and how far before: the least of each code, and its further
 * bits.
 */
const LENGTHS = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
];
const LENGTH_BITS = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const WAYS = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
    8193, 12289, 16385, 24577,
];
const WAY_BITS = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
/** The order in which a block tells how long the codes are that tell how long its codes are. */
const ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
const LONGEST_CODE = 15;
const END = 256;

/** What the bytes can't be. All that came before counts. */
class Broken extends Error {}

/** Reads `bytes` bit by bit, from `at` on. */
class Bits {
    #bytes;
    #at;
    #held = 0;
    #count = 0;

    constructor(bytes, at) {
        this.#bytes = bytes;
        this.#at = at;
    }

    /** How many bytes are used up, whole or in part. */
    get used() {
        return this.#at - (this.#count >> 3);
    }

    /** Has the next `count` bits at hand. Behind the end of the bytes they are zeros. */
    #fill(count) {
        while (this.#count < count) {
            this.#held |= this.#bytes[this.#at++] << this.#count;
            this.#count += 8;
        }
    }

    #use(count) {
        this.#held >>>= count;
        this.#count -= count;
        if (this.used > this.#bytes.length) throw new Broken();
    }

    /** The number in the next `count` bits. */
    take(count) {
        this.#fill(count);
        const number = this.#held & ((1 << count) - 1);
        this.#use(count);
        return number;
    }

    /** What the next code of `codes` stands for. */
    read(codes) {
        this.#fill(LONGEST_CODE);
        const found = codes[this.#held & (codes.length - 1)];
        const length = found & 15;
        if (length === 0) throw new Broken();
        this.#use(length);
        return found >> 4;
    }

    /** The next `count` bytes, from where one begins. */
    bytes(count) {
        const from = this.used;
        this.#at = from + count;
        this.#held = this.#count = 0;
        return this.#bytes.subarray(from, this.#at);
    }
}

/**
 * The codes whose `lengths` are these, one for each symbol: what the next bits are leads to the symbol and, in the last
 * four bits, to how many of the bits it takes.
 */
function codesOf(lengths) {
    const counts = new Uint16Array(LONGEST_CODE + 1);
    for (const length of lengths) counts[length] += 1;
    counts[0] = 0;
    const longest = counts.findLastIndex((count) => count > 0);
    const codes = new Uint16Array(1 << Math.max(longest, 0));
    const next = new Uint16Array(LONGEST_CODE + 1);
    for (let length = 1; length <= longest; length++) next[length] = (next[length - 1] + counts[length - 1]) << 1;
    for (let symbol = 0; symbol < lengths.length; symbol++) {
        const length = lengths[symbol];
        if (length === 0) continue;
        const code = next[length]++;
        if (code >> length) throw new Broken();
        // The bits of a code come the other way round than those of a number.
        let turned = 0;
        for (let bit = 0; bit < length; bit++) if (code & (1 << bit)) turned |= 1 << (length - 1 - bit);
        for (let at = turned; at < codes.length; at += 1 << length) codes[at] = (symbol << 4) | length;
    }
    return codes;
}

/** The codes of a block that doesn't tell its own. */
let common;
function commonCodes() {
    const lengths = Uint8Array.from({ length: 288 }, (_, symbol) =>
        symbol < 144 ? 8 : symbol < 256 ? 9 : symbol < 280 ? 7 : 8,
    );
    return (common ??= [codesOf(lengths), codesOf(new Uint8Array(30).fill(5))]);
}

/** The codes that a block tells: those of its bytes and lengths, and those of the ways back. */
function toldCodes(bits) {
    const [symbols, ways, told] = [bits.take(5) + 257, bits.take(5) + 1, bits.take(4) + 4];
    const first = new Uint8Array(19);
    for (let at = 0; at < told; at++) first[ORDER[at]] = bits.take(3);
    const codes = codesOf(first);
    const lengths = new Uint8Array(symbols + ways);
    for (let at = 0; at < lengths.length;) {
        const symbol = bits.read(codes);
        if (symbol < 16) {
            lengths[at++] = symbol;
        } else {
            if (symbol === 16 && at === 0) throw new Broken();
            const count = symbol === 16 ? 3 + bits.take(2) : symbol === 17 ? 3 + bits.take(3) : 11 + bits.take(7);
            lengths.fill(symbol === 16 ? lengths[at - 1] : 0, at, at + count);
            at += count;
        }
    }
    return [codesOf(lengths.subarray(0, symbols)), codesOf(lengths.subarray(symbols))];
}

/** What was unpacked so far. */
class Output {
    length = 0;
    #most;

    constructor(expected, most) {
        this.#most = most;
        this.bytes = new Uint8Array(Math.min(expected, most));
    }

    /** Has room for `count` more bytes. */
    grow(count) {
        const wanted = this.length + count;
        if (wanted <= this.bytes.length) return;
        if (wanted > this.#most) throw new Broken();
        const bytes = new Uint8Array(Math.min(Math.max(wanted, 2 * this.bytes.length), this.#most));
        bytes.set(this.bytes.subarray(0, this.length));
        this.bytes = bytes;
    }

    add(bytes) {
        this.grow(bytes.length);
        this.bytes.set(bytes, this.length);
        this.length += bytes.length;
    }
}

/** Unpacks the blocks that `bits` leads to. */
function unpackBlocks(bits, output) {
    for (let isLast = false; !isLast;) {
        isLast = bits.take(1) === 1;
        const kind = bits.take(2);
        if (kind === 0) {
            bits.bytes(0);
            const count = bits.take(16);
            if ((count ^ bits.take(16)) !== 0xffff) throw new Broken();
            const bytes = bits.bytes(count);
            output.add(bytes);
            if (bytes.length < count) throw new Broken();
        } else if (kind === 3) {
            throw new Broken();
        } else {
            unpackBlock(bits, output, ...(kind === 1 ? commonCodes() : toldCodes(bits)));
        }
    }
}

function unpackBlock(bits, output, symbols, ways) {
    for (let symbol = bits.read(symbols); symbol !== END; symbol = bits.read(symbols)) {
        if (symbol < END) {
            output.grow(1);
            output.bytes[output.length++] = symbol;
            continue;
        }
        const code = symbol - END - 1;
        if (code >= LENGTHS.length) throw new Broken();
        const length = LENGTHS[code] + bits.take(LENGTH_BITS[code]);
        const back = bits.read(ways);
        if (back >= WAYS.length) throw new Broken();
        const from = output.length - WAYS[back] - bits.take(WAY_BITS[back]);
        if (from < 0) throw new Broken();
        output.grow(length);
        // Byte by byte, as it can be longer than the way back is.
        const { bytes, length: to } = output;
        for (let at = 0; at < length; at++) bytes[to + at] = bytes[from + at];
        output.length = to + length;
    }
}

let table;
/** The sum behind a GZIP. */
function crc32(bytes) {
    table ??= Uint32Array.from({ length: 256 }, (_, byte) => {
        let rest = byte;
        for (let bit = 0; bit < 8; bit++) rest = rest & 1 ? (rest >>> 1) ^ 0xedb88320 : rest >>> 1;
        return rest;
    });
    let sum = 0xffffffff;
    for (const byte of bytes) sum = table[(sum ^ byte) & 0xff] ^ (sum >>> 8);
    return ~sum >>> 0;
}

/** The sum behind what zlib packs. */
function adler32(bytes) {
    let [low, high] = [1, 0];
    for (let at = 0; at < bytes.length;) {
        // So many can be added before the numbers get too large.
        for (const end = Math.min(at + 3800, bytes.length); at < end; at++) high += low += bytes[at];
        [low, high] = [low % 65521, high % 65521];
    }
    return ((high << 16) | low) >>> 0;
}

/** How each format begins, as the number of bytes before the packed ones, and whether the sum behind them is right. */
const FORMATS = {
    raw: { begins: () => 0, sums: 0 },
    zlib: {
        begins: (packed) =>
            (packed[0] & 15) === 8 && ((packed[0] << 8) | packed[1]) % 31 === 0 && !(packed[1] & 32) ? 2 : undefined,
        sums: 4,
        isRight: (sums, bytes) => sums.getUint32(0) === adler32(bytes),
    },
    gzip: {
        begins(packed) {
            if (packed[0] !== 0x1f || packed[1] !== 0x8b || packed[2] !== 8) return undefined;
            const has = packed[3];
            let at = 10;
            if (has & 4) at += 2 + (packed[at] | (packed[at + 1] << 8));
            // The name of the file and a remark, each with a zero at its end.
            for (const text of [8, 16]) if (has & text) at = packed.indexOf(0, at) + 1 || Infinity;
            return has & 2 ? at + 2 : at;
        },
        sums: 8,
        isRight: (sums, bytes) =>
            sums.getUint32(0, true) === crc32(bytes) && sums.getUint32(4, true) === bytes.length >>> 0,
    },
};

/** Unpacks the bytes that `packed` begins with. See `glint.d.ts`. */
export function inflate(packed, { format = "zlib", most = MOST } = {}) {
    if (!Object.hasOwn(FORMATS, format))
        throw new RangeError(`"${format}" is none of ${Object.keys(FORMATS).join(", ")}`);
    const { begins, sums, isRight } = FORMATS[format];
    const start = begins(packed);
    if (!(start <= packed.length)) return { bytes: new Uint8Array(), length: 0, isWhole: false };
    const bits = new Bits(packed, start);
    const output = new Output(Math.max(4 * packed.length, 1024), most);
    let isWhole = true;
    try {
        unpackBlocks(bits, output);
    } catch (error) {
        if (!(error instanceof Broken)) throw error;
        isWhole = false;
    }
    const bytes = output.bytes.subarray(0, output.length);
    const end = bits.used;
    const length = Math.min(end + (isWhole ? sums : 0), packed.length);
    if (end + sums > packed.length) isWhole = false;
    else if (isWhole && sums) isWhole = isRight(new DataView(packed.buffer, packed.byteOffset + end, sums), bytes);
    return { bytes, length, isWhole };
}
