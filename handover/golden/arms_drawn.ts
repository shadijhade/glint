// What is drawn and made from each coat of arms: its shield, its charge alone in two colors, its banner, its tile, and
// its theme without a name and with one. For each, how long it is and a number that stands for all of it.

const AT = "studio/making";
const { armsOf, bannerOf, chargeOf, shieldOf, strewnOf, themeOf } = await import(`${AT}/arms.ts`);
const { hashOf } = await import(`${AT}/chance.ts`);
const { CASES, write } = await import("./arms_names.ts");

/** The colors that a charge alone is asked for in, one after another. */
const COLORS = ["#123456", "@accent", "#ffffff", "currentColor"];

const mark = (text: string) => `${text.length}:${hashOf(text).toString(36)}`;

write(
    CASES.map(([name, nth]: [string, number], at: number) => {
        const arms = armsOf(name, nth);
        const all = [
            shieldOf(arms),
            chargeOf(arms),
            chargeOf(arms, COLORS[at % COLORS.length]),
            bannerOf(arms),
            strewnOf(arms),
            JSON.stringify(themeOf(arms)),
            JSON.stringify(themeOf(arms, name)),
        ];
        return `${nth}\t${JSON.stringify(name)}\t${all.map(mark).join("\t")}`;
    }),
);
console.error(`${CASES.length} cases`);
