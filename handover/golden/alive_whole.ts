// Each effect that lives on a window, whole: what the script makes of a theme with all of it, the theme being one
// with a sticker and a drawing of its own. And for four effects some of it over all of itself on a theme with odd
// stickers and old drawings, and some of it on a theme with little room.
// `deno run … alive_whole.ts` prints each theme that comes of it as JSON, a line for each.
import { EFFECTS } from "studio/making/effects.ts";
import type { Theme } from "studio/making/theme.ts";
import { seen, THEMES } from "./alive_themes.ts";

const LIVING = EFFECTS.filter(({ group }) => group === "life");
const named = (name: string): Theme => THEMES.find((theme) => theme.name === name)!;
/** The effects of which more than one theme is printed: those whose things say the most. */
const SOME = ["fireflies", "aquarium", "butterflies", "little-train"];

for (const effect of LIVING) {
    const made = (theme: Theme, strength: number) => effect.make(theme, strength, seen(theme));
    console.log(JSON.stringify(made(named("Cat"), 100)));
    if (SOME.includes(effect.id)) {
        console.log(JSON.stringify(made(made(named("Odd"), 100), 45)));
        console.log(JSON.stringify(made(named("Both"), 70)));
    }
}
