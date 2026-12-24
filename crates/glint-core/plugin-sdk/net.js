// The network, which a plugin reaches through Glint: `fetch`, as everybody knows it.

import { pieces } from "./bytes.js";
import { ask, begin, calls, evenSo } from "./now.js";

/** Which answers have nothing in them. */
const EMPTY = new Set([101, 103, 204, 205, 304]);

/** The header that says how many bytes there are. */
const LENGTH = "content-length";

/** The addresses of the devices in the person's network that answer at this `port`. */
export async function nearby(port) {
    const { answer } = await ask("net.nearby", { port });
    return answer;
}

/** Asks another computer for something. It is one that plugin.json names, or that the person added, or it is nearby. */
export async function fetch(input, init) {
    // Made anew, so that all there is to a request is read as in a browser.
    const request = new Request(input, init?.body instanceof ReadableStream ? { duplex: "half", ...init } : init);
    const call = calls.getStore();
    const signals = [call?.signal, request.signal].filter(Boolean);
    return calls.run({ ...call, signal: AbortSignal.any(signals) }, () => answerTo(request, init?.body));
}

/** What the `request` has in it, and how many bytes that are, when it can be known: some servers take nothing else. */
async function bodyWithLength(request, given) {
    const { body, headers } = request;
    if (headers.has(LENGTH)) return { body, length: Number(headers.get(LENGTH)) };
    // A request that was given may have a stream, and then nobody knows it.
    const isUnknown = given === undefined || given === null || given instanceof ReadableStream;
    if (!body || isUnknown) return { body };
    if (given instanceof Blob) return { body, length: given.size };
    const bytes = await request.arrayBuffer();
    return { body: bytes, length: bytes.byteLength };
}

async function answerTo(request, given) {
    const { url, method, redirect } = request;
    const { body, length } = await bodyWithLength(request, given);
    const about = { url, method, redirect, headers: [...request.headers], length, body: body !== null };
    const { answer: number } = await begin("net.begin", about);
    const net = { net: number };
    try {
        if (body) {
            for await (const piece of pieces(body)) await ask("net.write", net, piece);
            await ask("net.end", net);
        }
        const { answer } = await ask("net.answer", net);
        const { status, statusText } = answer;
        const response = new Response(EMPTY.has(status) ? null : bodyOf(net), {
            status,
            statusText,
            headers: answer.headers,
        });
        Object.defineProperty(response, "url", { value: answer.url });
        if (EMPTY.has(status)) drop(net);
        return response;
    } catch (error) {
        drop(net);
        throw error;
    }
}

/** What an answer has in it, as it comes. */
function bodyOf(net) {
    return new ReadableStream(
        {
            async pull(stream) {
                const { bytes } = await ask("net.read", net);
                if (bytes.length) stream.enqueue(bytes);
                else stream.close();
            },
            cancel: () => drop(net),
        },
        { highWaterMark: 0 },
    );
}

function drop(net) {
    evenSo(() => ask("net.drop", net)).catch(() => {});
}
