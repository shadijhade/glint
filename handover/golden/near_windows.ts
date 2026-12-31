// Glint's window from close by in the look of each theme, as the tiles of the studio show it: how long each drawing is
// and its number, and the color that there is in its first corner. Every third theme is read from the right too.

import { app, looks } from "glint";
import { hashOf } from "studio/making/chance.ts";
import type { Look } from "studio/making/poster/look.ts";
import { asSvg, lookAt } from "studio/pages/background/near.ts";
import { filesCorner, filesNear, iconsNear } from "studio/pages/background/near-files.ts";
import { addressNear, titleCorner, titleNear } from "studio/pages/background/near-title.ts";
import { toolbarCorner, toolbarNear } from "studio/pages/background/near-toolbar.ts";
import { windowNear } from "studio/pages/background/near-window.ts";
import { inWords } from "studio/pages/background/words.ts";
import { seenOf } from "studio/test/seen.ts";
import { plainly, THEMES } from "./poster_themes.ts";

const say = (tag: string, asked: unknown, made: unknown) => console.log([tag, plainly(asked), plainly(made)].join("\t"));
const printOf = (text: string) => [text.length, hashOf(text)];

const DRAWS: Readonly<Record<string, (look: Look) => string>> = {
    files: filesNear,
    icons: iconsNear,
    toolbar: toolbarNear,
    title: titleNear,
    address: addressNear,
    window: windowNear,
};

looks.colors = async (theme, isDark) => seenOf(theme, Boolean(isDark));
for (const [at, theme] of THEMES.entries()) {
    for (const isDark of [false, true]) {
        for (const isFromRight of at % 3 === 0 ? [false, true] : [false]) {
            app.isRightToLeft = isFromRight;
            const seen = seenOf(theme, isDark);
            // The script can't draw a look with an option that nobody can choose.
            try {
                lookAt(theme, seen);
            } catch {
                continue;
            }
            const drawn = Object.entries(DRAWS).map(([id, draws]) => {
                const look = lookAt(theme, seen);
                return [id, printOf(asSvg(look, draws(look)))];
            });
            const look = lookAt(theme, seen);
            const words = new TextDecoder().decode((await inWords(theme, isDark)) as Uint8Array);
            say("near", [at, isDark, isFromRight], {
                ...Object.fromEntries(drawn),
                corners: [filesCorner(look), toolbarCorner(look), titleCorner(look)],
                words: printOf(words),
            });
        }
    }
}
