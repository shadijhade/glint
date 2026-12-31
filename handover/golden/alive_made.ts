// Each effect that lives on a window, on each theme, so much of it: what the script makes.
// `deno run … alive_made.ts` prints a line for each with the hash and the length of the theme as JSON, and one more
// for some of the effect put on again over all of itself. `alive_whole.ts` has some of these themes whole.
import { hashOf } from "studio/making/chance.ts";
import { EFFECTS } from "studio/making/effects.ts";
import type { Theme } from "studio/making/theme.ts";
import { seen, THEMES } from "./alive_themes.ts";

const LIVING = EFFECTS.filter(({ group }) => group === "life");

for (const effect of LIVING) {
    const made = (theme: Theme, strength: number) => effect.make(theme, strength, seen(theme));
    for (const theme of THEMES) {
        const line = (what: string, theme: Theme) => {
            const text = JSON.stringify(theme);
            console.log(`${effect.id} ${what} ${theme.name} ${hashOf(text)} ${text.length}`);
        };
        for (const strength of [0, 0.4, 1, 5, 20, 40, 55, 60, 80, 94, 100, 250, -5, NaN]) {
            line(String(strength), made(theme, strength));
        }
        line("again", made(made(theme, 100), 60));
    }
}
