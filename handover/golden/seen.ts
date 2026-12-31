import { plain, type Theme } from "studio/making/theme.ts";
import { seenOf } from "studio/test/seen.ts";

const harbor: Theme = {
    glint: "theme", version: 1, name: "Harbor",
    style: {
        light: { window: "#dbe7f1 to #f7e6d6 at 120", sidebar: "#12283a to #1d1a33", text: "#14202c",
            accent: "#0b6aa8 to #8a3f9c at 90", selection: "#cfe3f3" },
        dark: { window: "#0d1822 to #2a1c2e at 120", sheet: "#121e2a", text: "#9aa3ad", toolbar: "#1f6f9f" },
    },
};
for (const theme of [plain("Plain"), harbor]) {
    for (const isDark of [false, true]) console.log(JSON.stringify(seenOf(theme, isDark)));
}
