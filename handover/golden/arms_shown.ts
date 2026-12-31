// Two coats of arms with all that is drawn and made from them, whole: the shield, the charge alone in two colors, the
// banner, the tile, and the theme without a name and with one.

const AT = "studio/making";
const { armsOf, bannerOf, chargeOf, shieldOf, strewnOf, themeOf } = await import(`${AT}/arms.ts`);
const { write } = await import("./arms_names.ts");

const CASES: readonly (readonly [string, number])[] = [
    ["Ada Lovelace", 0],
    ["山田太郎", 4],
];

const lines: string[] = [];
for (const [name, nth] of CASES) {
    const arms = armsOf(name, nth);
    lines.push(
        `arms: ${JSON.stringify(arms)}`,
        `shield: ${shieldOf(arms)}`,
        `charge: ${chargeOf(arms)}`,
        `sign: ${chargeOf(arms, "#c6352d")}`,
        `banner: ${bannerOf(arms)}`,
        `tile: ${strewnOf(arms)}`,
        `theme: ${JSON.stringify(themeOf(arms))}`,
        `named theme: ${JSON.stringify(themeOf(arms, name))}`,
    );
}
write(lines);
console.error(`${lines.length} lines`);
