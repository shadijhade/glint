// Bytes, in whatever a plugin holds them.

/** How much goes to Glint at once, or comes from there. It gives no more in one answer. */
export const PIECE = 4 << 20;

/** How much is gathered of what comes in small parts, before it goes to Glint. */
const GATHERED = 1 << 20;

/** The bytes that `data` is: a text in UTF-8, or bytes in whatever they are held. */
export function bytesOf(data) {
    if (typeof data === "string") return new TextEncoder().encode(data);
    if (data instanceof Uint8Array) return data;
    if (ArrayBuffer.isView(data)) return new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    if (data instanceof ArrayBuffer) return new Uint8Array(data);
    throw new TypeError(`Neither a text nor bytes: ${data}`);
}

/** The bytes of `parts`, one after another. */
export function together(parts) {
    if (parts.length === 1) return parts[0];
    const all = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
    let at = 0;
    for (const part of parts) {
        all.set(part, at);
        at += part.length;
    }
    return all;
}

/** `data` in pieces for one message each. */
export async function* pieces(data) {
    if (data instanceof Blob) data = data.stream();
    if (typeof data !== "object" || !(Symbol.asyncIterator in data || isList(data))) {
        const bytes = bytesOf(data);
        for (let at = 0; at < bytes.length; at += PIECE) yield bytes.subarray(at, at + PIECE);
        return;
    }
    // Copied together: whoever makes the parts may fill the same memory for each.
    const gathered = new Uint8Array(GATHERED);
    let have = 0;
    for await (const part of data) {
        let bytes = bytesOf(part);
        while (bytes.length) {
            const next = bytes.subarray(0, GATHERED - have);
            gathered.set(next, have);
            have += next.length;
            bytes = bytes.subarray(next.length);
            if (have === GATHERED) {
                yield gathered;
                have = 0;
            }
        }
    }
    if (have) yield gathered.subarray(0, have);
}

/** Whether `data` is a list of parts, and not bytes. */
function isList(data) {
    return Symbol.iterator in data && !ArrayBuffer.isView(data);
}
