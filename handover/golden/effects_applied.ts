// Effects one after another: what the script makes of each theme with those that are chosen for it.
import { applied } from "studio/making/effects.ts";
import { seen, THEMES } from "./effects_themes.ts";

const CHOSEN: Readonly<Record<string, readonly (readonly [string, number])[]>> = {
    Harbor: [["warmer", 40], ["no such effect", 100], ["vapor", 0], ["noir", 70]],
    Plain: [["windows-11", 100], ["sepia", 100]],
    Dunes: [["windows-11", 100], ["under-water", 100]],
    Every: [["neon", 55], ["pastel", 80], ["colors-turned", 33], ["easier-to-read", 100]],
    Levels: [["by-candlelight", 100], ["calmer", 50], ["first-snow", 64.5], ["bolder", 250]],
    Night: [["two-inks", 61], ["heat-map", 12], ["only-the-accent", 100]],
    Mixed: [["swiss-poster", 100], ["swiss-poster", 100], ["autumn", -5], ["blueprint", 49.9]],
    Open: [],
};

for (const theme of THEMES) {
    const chosen = (CHOSEN[String(theme.name)] ?? []).map(([id, strength]) => ({ id, strength }));
    console.log(JSON.stringify(await applied(theme, chosen, seen)));
}
