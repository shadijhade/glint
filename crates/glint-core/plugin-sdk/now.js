// What the parts of the module `glint` have in common: Glint itself, and the call that is being answered.

import { AsyncLocalStorage } from "node:async_hooks";

/** For how many milliseconds a plugin can tidy up when nobody waits for it any more. */
export const TIDIES = 10_000;

/** What Glint says of itself as it starts the plugin. */
export const app = {
    /** Glint's version. */
    version: "",
    /** The interface's language: "en", "pt-BR". */
    language: "en",
    /** Whether that is read from the right. */
    isRightToLeft: false,
    /** Windows' region, whose dates and numbers Glint writes: "de-DE". */
    region: "en-US",
    /** The same for `Intl`, with the calendar and the clock that the person has set: {@link localeOf}. */
    locale: "en-US-u-nu-latn",
    /** What that writes before the decimals of a number, and between its groups of digits. */
    decimal: ".",
    group: ",",
};

/**
 * What `Intl` has to be given to write as the rest of Glint does: the person's `region`, the `calendar` and the
 * `hourCycle` that they have set in Windows, and the digits that Glint has everywhere.
 */
export function localeOf({ region, calendar, hourCycle }) {
    const own = { calendar, hourCycle, numberingSystem: "latn" };
    try {
        return new Intl.Locale(region, own).toString();
    } catch {
        // Windows can have regions that somebody has made, by any name.
        return new Intl.Locale("en-US", own).toString();
    }
}

/**
 * The call of Glint's that the code which runs is for. It follows through each `await`.
 *
 * @type {AsyncLocalStorage<{
 *     talk: Talk, signal: AbortSignal, owner: number, page?: number, isPress: boolean, tidies: Set<Promise<any>>,
 *     offers: Map<number, any>,
 * }>} `owner` is the number of the call whose end is that of all it began, and `page` that of the page that somebody
 *     looks at, if they do. `isPress` says whether it is for something that they did there. `tidies` is what the call
 *     can't end before, and `offers` what each page offers to agents.
 */
export const calls = new AsyncLocalStorage();

/** Whom to ask outside of a call: Glint, once it is there. */
let glint;

/** From now on `talk` is the conversation with Glint. */
export function connect(talk) {
    glint = talk;
}

/**
 * Asks Glint for something. When nobody waits any more for the call that this is for, it ends with an `AbortError`, and
 * the plugin's function with it.
 */
export function ask(method, params = {}, ...bytes) {
    const call = calls.getStore();
    const talk = call?.talk ?? glint;
    if (!talk) throw new Error("Glint isn't there: a plugin's code runs in Glint, and in a test with `glint/test`");
    return talk.ask(method, params, { bytes, signal: call?.signal });
}

/** Has Glint begin something that takes a while, and that ends with the call it is for. */
export function begin(method, params, ...bytes) {
    return ask(method, { for: calls.getStore()?.owner, ...params }, ...bytes);
}

/** Does `work`, which has to be done though nobody waits any more for the call that it's part of. */
export function evenSo(work) {
    return calls.run({ ...calls.getStore(), signal: undefined }, work);
}

/** The same for what a plugin has to put right after itself. It has a while for that, and the call waits for it. */
export async function tidy(work) {
    const call = calls.getStore();
    const tidied = calls.run({ ...call, signal: AbortSignal.timeout(TIDIES) }, async () => work());
    call?.tidies.add(tidied);
    try {
        return await tidied;
    } finally {
        call?.tidies.delete(tidied);
    }
}
