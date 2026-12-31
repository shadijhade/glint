// Each effect but those of the group "life", on each theme, so much of it: what the script makes.
// `deno run … effects_made.ts` prints a line for each with the hash and the length of the theme as JSON,
// `… effects_made.ts whole` the themes themselves, and `… effects_made.ts some` those of one strength on two themes.
import { hashOf } from "studio/making/chance.ts";
import { EFFECTS as ALL } from "studio/making/effects.ts";
import { seen, THEMES } from "./effects_themes.ts";

const EFFECTS = ALL.filter(({ group }) => group !== "life");
const [isWhole, isSome] = [Deno.args.includes("whole"), Deno.args.includes("some")];

for (const effect of EFFECTS) {
    for (const theme of THEMES) {
        for (const strength of [0, 1, 35, 70, 100]) {
            const text = JSON.stringify(effect.make(theme, strength, seen(theme)));
            const what = `${effect.id} ${strength} ${theme.name}`;
            if (isSome) {
                if (strength === 70 && ["Harbor", "Levels"].includes(String(theme.name))) console.log(text);
            } else console.log(isWhole ? `${what} ${text}` : `${what} ${hashOf(text)} ${text.length}`);
        }
    }
}
