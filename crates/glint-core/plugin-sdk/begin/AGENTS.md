# A plugin for Glint

This folder is a plugin for Glint, a file explorer for Windows. `plugin.json` says what the plugin adds and what its code
may do, and `main.ts` is the code. Glint runs it from this folder and takes each change as soon as a file is saved. There
is nothing to build and nothing to install.

## Where to look

- `.glint/glint.d.ts` has all that the code can do, with examples. Read it before you write code.
- `.glint/plugin.schema.json` has each key of `plugin.json` and says what it is for.
- `.glint/signs.d.ts` has the names of all signs that an `icon` can name. Search it for a word.
- `.glint/test.d.ts` has what tests can do.

Glint writes the folder `.glint` anew, so change nothing in it.

## Rules

- The code imports from `glint` and from its own files, with their endings: `import { read } from "./read.ts"`. There is
  no Node, no npm and no DOM. The parts of the web platform that reach nothing by themselves are there: `TextDecoder`,
  `DataView`, `Intl`, `crypto.subtle`, `CompressionStream` and the like.
- Each part of `plugin.json` (`commands`, `previews`, `thumbnails`, `columns`, `marks`, `search`, `places`) names a
  function with `call`. The code has it in the part of the same name: `export default plugin({ commands: { count } })`.
- What reaches files, programs or servers needs a right in `may`, with a `why` that people read before they install the
  plugin. Ask for as little as you can.
- Types are only taken out, so there are no enums, namespaces or parameter properties.
- `throw new Error("There are no tables in it")` is for the person, who reads just that. Any other error is a fault.
- Say `await progress(…)` in whatever takes longer than a moment. The person can stop it there.
- Give values as they are: `{ size: 1536 }`, a `Date`, a number, an item. Glint writes them for the person and sorts by
  them.
- A plugin can't delete, move or rename by itself. It suggests that with `plan`, and the person agrees.

## Check it

Run `.glint\check.cmd` after each change. It looks at the plugin as the marketplace does: its files, `plugin.json`, the
`card`, the code, the types, whether it starts, and its tests. It says what is wrong with the file and the line.

The `card` is what people see of the plugin in the marketplace: its `description`, with 60 to 140 characters, and the
first picture in the folder `pictures`. That picture is a screenshot of the plugin at work in Glint. The person takes it
before they send the plugin in, so don't make one up. Until then the check says that it is missing, which is all right.

Tests are in the folder `test`, in files such as `test/main.test.ts`. They run with files that are made up:

```ts
import assert from "node:assert/strict";
import { test } from "node:test";
import { startGlint } from "glint/test";
import manifest from "../plugin.json" with { type: "json" };
import plugin from "../main.ts";

test("it does what it says", async () => {
    const files = { "C:\\a.txt": "one two" };
    const glint = await startGlint({ plugin, manifest, files });
    const page = await glint.run("Count words", "C:\\a.txt");
    assert.deepEqual(page.rows, [["a.txt", 1, 2]]);
});
```
