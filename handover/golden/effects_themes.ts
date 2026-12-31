// The themes that the effects are tried on. `deno run … effects_themes.ts` prints each as JSON, a line for each.
import { plain, type Theme, withStyle } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";

export const seen = (theme: Theme) => ({ light: seenOf(theme, false), dark: seenOf(theme, true) });

/** As in test/effects.test.ts. */
export const HARBOR: Theme = {
    glint: "theme",
    version: 1,
    name: "Harbor",
    author: "Ada",
    headFont: "Cambria",
    style: {
        corners: "round",
        cornerRows: "square",
        head: "huge",
        headCover: "scene",
        scene: "own",
        pattern: "waves",
        patternStrength: 40,
        emblem: "anchor",
        stickers: [{ draw: "gull", x: 80, y: 10 }],
        drawings: { scene: "<svg/>", gull: "<svg/>", "head-dark": "<svg/>" },
        light: {
            window: "#dbe7f1 to #f7e6d6 at 120",
            sidebar: "#12283a to #1d1a33",
            sheet: "#fbfcfe",
            text: "#14202c",
            accent: "#0b6aa8 to #8a3f9c at 90",
            selection: "#cfe3f3",
        },
        dark: {
            window: "#0d1822 to #2a1c2e at 120",
            sidebar: "#f3ead8",
            sheet: "#121e2a",
            text: "#e4edf5",
            accent: "#6cc1f5",
            toolbar: "#1f6f9f",
        },
    },
} as Theme;
export const ONLY_DARK: Theme = {
    ...plain("Night"),
    mode: "dark",
    style: { dark: { window: "#101014", accent: "#ffcc55" } },
} as Theme;

/** Every color named on both sides, with grounds of two colors where they can be. */
const EVERY = {
    glint: "theme",
    version: 1,
    name: "Every",
    about: "All colors",
    tags: ["all"],
    style: {
        glowFrom: "own",
        pattern: "dots",
        weather: "petals",
        scene: "none",
        icons: "glass",
        head: "large",
        light: {
            window: "#e9eef5 to #f6efe6 at 200",
            title: "#d5dde8 to #e7d9cf at 45",
            sidebar: "#f4f6f9",
            head: "#2f6fb0 to #7a4fb5 at 90",
            toolbar: "#ffffff",
            preview: "#f2f4f7 to #e8ebf0",
            accent: "#1d6fd1",
            selection: "#cfe0f7 to #e4d3f5 at 0",
            glow: "#ffb347",
            sheet: "#fdfdfe",
            panel: "#ffffff",
            card: "#f3f5f8",
            text: "#18202a",
            quiet: "#55606e",
            line: "#cbd3dd",
            folder: "#e8a923",
            red: "#c62828",
            orange: "#d86a10",
            yellow: "#a98600",
            green: "#2e8b3d",
            teal: "#11857c",
            blue: "#2457c5",
            purple: "#6d3fc9",
            pink: "#c2387f",
            patternColor: "#7d8fa6",
            weatherColor: "#e58fb1",
        },
        dark: {
            window: "#10151c to #1c1524 at 160",
            title: "#0b0f14",
            sidebar: "#141a22 to #1a1420",
            head: "#1b2430",
            toolbar: "#8a2f5f to #2f4f8a at 270",
            preview: "#171d26",
            accent: "#6aa8ff to #c08bff",
            selection: "#27405f",
            glow: "#3d7bff to #b03dff at 30",
            sheet: "#151b23",
            panel: "#1d2530",
            card: "#222b37",
            text: "#e9eef5",
            quiet: "#9aa6b5",
            line: "#2e3947",
            folder: "#f2c14e",
            red: "#ff7b72",
            orange: "#ffa657",
            yellow: "#e3c341",
            green: "#56d364",
            teal: "#39c5bb",
            blue: "#79b8ff",
            purple: "#bc8cff",
            pink: "#f778ba",
            patternColor: "#44566b",
            weatherColor: "#ffd1e3",
        },
    },
} as Theme;

/** What is behind the window and how strong it is, said in every way: for both sides, for one, and as a text. */
const LEVELS = {
    glint: "theme",
    version: 1,
    name: "Levels",
    mode: "light",
    font: "Verdana",
    textWeight: "regular",
    style: {
        desktop: 60,
        seeThrough: 80,
        glassTint: 12,
        glowStrength: 20,
        glowFrom: "accent",
        icons: "line",
        pattern: "own",
        patternStrength: 35,
        weatherStrength: "90",
        sceneStrength: 0,
        corners: "full",
        cornerTabs: "round",
        cornerSheet: "square",
        sheet: "islands",
        marks: "outline",
        drawings: { pattern: "<svg/>", head: "<svg/>" },
        light: { weather: "rain", scene: "city", window: "#eef3f8", line: "#c9d3dd", weatherColor: "#335577" },
        dark: { weather: "snow", sheet: "#0e1318", glow: "#3366ff to #9933ff", patternColor: "#8899aa" },
    },
} as Theme;

/** Dark files on the light side and light ones on the dark side, each beside grounds of the other kind. */
const MIXED = {
    glint: "theme",
    version: 1,
    name: "Mixed",
    style: {
        light: {
            sheet: "#1b1f24",
            window: "#f4f1ea",
            title: "#20242a",
            card: "#2a2f36",
            preview: "#fbfaf7",
            head: "#14181d to #2c1f3a",
            toolbar: "#f0e9dc",
            text: "#f1ede4",
            selection: "#3b4656",
        },
        dark: {
            sheet: "#f7f4ee",
            window: "#15171a",
            panel: "#fffdf8",
            sidebar: "#efe9dd to #e2d8c6 at 10",
            card: "#e9e2d3",
            text: "#22252a",
            quiet: "#6b6f76",
            accent: "#b3541e",
        },
    },
} as Theme;

export const THEMES: readonly Theme[] = [
    plain("Plain"),
    HARBOR,
    ONLY_DARK,
    { ...withStyle(HARBOR, { sheet: "open" }), name: "Open" } as Theme,
    EVERY,
    { ...plain("Dunes"), style: { scene: "dunes", sceneStrength: 80 } } as Theme,
    LEVELS,
    MIXED,
];

if (import.meta.main) for (const theme of THEMES) console.log(JSON.stringify(theme));
