// Leaves a plugin what `there.js` names. All else goes: what only this engine has, as the plugin would stop working in
// the next one, and the ways into the network, which lead through Glint. A library that looks for Node finds none, and
// does what it does in a browser.

import { fetch } from "./net.js";
import { THERE } from "./there.js";

/** Ends the process. */
export const { exit } = Deno;

for (const name of Object.getOwnPropertyNames(globalThis)) if (!THERE.has(name)) delete globalThis[name];
globalThis.fetch = fetch;
