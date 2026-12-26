// What a plugin needs for its card in the marketplace.

import assert from "node:assert/strict";
import { test } from "node:test";
import { cardFaults } from "../check/card.js";
import { readManifest } from "../check/manifest.js";
import { said } from "../check/text.js";
import { PICTURE, asRead, pluginOf } from "./made.js";

/** What the card of a whole plugin lacks once its plugin.json has the keys of `set`, and it has these `files`. */
function lacks(set, files) {
    const all = pluginOf(set, files);
    const { manifest } = readManifest(all["plugin.json"]);
    return cardFaults({ manifest, files: asRead(all) }).map(said);
}

test("a plugin has a picture", () => {
    assert.deepEqual(lacks({}), []);
    // One elsewhere isn't on the card.
    const [fault, ...others] = lacks({}, { "pictures/1.png": null, "picture.png": PICTURE });
    assert.match(fault, /^It has no picture\. Put a screenshot of the plugin at work into the folder `pictures`/);
    assert.deepEqual(others, []);
});

test("a description fills the card, and fits on it", () => {
    const found = (description) => lacks({ description });
    for (const length of [60, 140]) assert.deepEqual(found("a".repeat(length)), []);
    assert.deepEqual(found("a".repeat(59)), [
        "plugin.json, line 4: `description` has 59 characters, and needs at least 60. Say what the plugin does, and what it is good for",
    ]);
    assert.deepEqual(found("a".repeat(141)), [
        "plugin.json, line 4: `description` has 141 characters, and there is room for 140 on its card",
    ]);
    // What nobody sees doesn't count, and one sign is one, however many bytes it has.
    assert.match(found(`Counts${" ".repeat(80)}words`)[0], /has 12 characters/);
    assert.deepEqual(found("🦊".repeat(140)), []);
    // The check of plugin.json says that these are none.
    for (const none of [null, 3, " "]) assert.deepEqual(found(none), []);
});

test("both are said at once, and with a plugin.json that can't be read, what can be", () => {
    assert.equal(lacks({ description: "Counts" }, { "pictures/1.png": null }).length, 2);
    assert.match(lacks({}, { "plugin.json": "{", "pictures/1.png": null })[0], /^It has no picture/);
});
