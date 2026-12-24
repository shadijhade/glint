// Other computers in a test: a function that answers for all of them.

import { together } from "../bytes.js";
import { Refused } from "../talk.js";

/** The most bytes of an answer that come at once. */
const MOST_READ = 1 << 20;

/** Which kinds of requests have nothing in them. */
const EMPTY = ["GET", "HEAD"];

/** An address that only the devices in one network know. */
const NEARBY = /^(?:(?:10\.\d+|192\.168|169\.254|172\.(?:1[6-9]|2\d|3[01]))\.\d+\.\d+|\[(?:f[cd]|fe[89ab]).*\])$/;

export class Net {
    #network;
    #may;
    /** The servers that the person let the plugin reach. */
    #servers;
    /** The addresses of the devices in the person's network. */
    #devices;
    #requests = new Map();
    #last = 0;

    constructor(network, may, servers, devices = []) {
        this.#network = network;
        this.#may = may;
        this.#servers = servers;
        this.#devices = devices;
    }

    /** Whether the plugin may reach the server at this `address`. */
    lets(address) {
        const { protocol, hostname, origin } = new URL(address);
        const hosts = this.#may.flatMap(({ reach }) => reach ?? []);
        const isNamed = protocol === "https:" && hosts.includes(hostname);
        const isNearby = hosts.includes("nearby") && NEARBY.test(hostname);
        return isNamed || isNearby || (hosts.includes("added") && this.#servers.includes(origin));
    }

    nearby() {
        if (!this.#may.some(({ reach }) => reach === "nearby")) {
            throw new Refused('nothing in "may" lets the plugin reach devices nearby');
        }
        return { answer: [...this.#devices] };
    }

    begin(about) {
        if (!this.lets(about.url)) {
            throw new Refused(`${new URL(about.url).hostname}: nothing in "may" lets the plugin reach it`);
        }
        const { promise, resolve } = Promise.withResolvers();
        const request = { pieces: [], has: resolve, rest: undefined };
        if (!about.body) resolve();
        request.answer = promise.then(() => this.#answers(about, request.pieces));
        // Whoever waits for the answer hears of its failure.
        request.answer.catch(() => {});
        this.#requests.set((this.#last += 1), request);
        return { answer: this.#last };
    }

    write({ net }, bytes) {
        this.#at(net).pieces.push(bytes);
    }

    end({ net }) {
        this.#at(net).has();
    }

    async answer({ net }) {
        const { status, statusText, headers, url } = await this.#at(net).answer;
        return { answer: { status, statusText, headers: [...headers], url } };
    }

    async read({ net }) {
        const request = this.#at(net);
        request.rest ??= new Uint8Array(await (await request.answer).arrayBuffer());
        const bytes = request.rest.subarray(0, MOST_READ);
        request.rest = request.rest.subarray(bytes.length);
        if (!bytes.length) this.#requests.delete(net);
        return { bytes };
    }

    drop({ net }) {
        this.#requests.delete(net);
    }

    async #answers({ url, method, headers, length }, pieces) {
        const body = EMPTY.includes(method) ? undefined : together(pieces);
        if (length !== undefined && length !== body?.length) {
            throw new Error(`${url} is to get ${length} bytes, and ${body?.length ?? 0} came`);
        }
        const sent = new Headers(headers);
        if (length !== undefined) sent.set("content-length", length);
        const answer = await this.#network(new Request(url, { method, headers: sent, body }));
        // A `Response` that somebody made has no address of its own.
        return Object.defineProperty(answer.clone(), "url", { value: url });
    }

    #at(number) {
        const request = this.#requests.get(number);
        if (!request) throw new TypeError("no request with this number is under way");
        return request;
    }
}
