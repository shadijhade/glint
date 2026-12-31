// The windows of the houses that the script's tests have: a number that stands for each theme and for its colors as
// Glint shows them by day and by night, how many of these are hard to read, what Glint would not take, and how many
// numbers of its stickers are not whole.

const AT = import.meta.resolve("studio/words.ts").replace("/words.ts", "");
const { armsOf, themeOf } = await import(`${AT}/making/arms.ts`);
const { hashOf } = await import(`${AT}/making/chance.ts`);
const { pairs, ready } = await import(`${AT}/making/check.ts`);
const { styleOf } = await import(`${AT}/making/theme.ts`);
const { seenOf } = await import(`${AT}/test/seen.ts`);
const { HOUSES, write } = await import("./arms_names.ts");

const mark = (value: unknown) => hashOf(JSON.stringify(value)).toString(36);

write(
    HOUSES.map((name: string, nth: number) => {
        const theme = themeOf(armsOf(name, nth % 6));
        const seen = { light: seenOf(theme, false), dark: seenOf(theme, true) };
        const unread = [...pairs(seen.light), ...pairs(seen.dark)].filter(({ ratio, least }: { ratio: number; least: number }) => ratio < least);
        const lacking = ready(theme, seen).filter(({ id, isDone }: { id: string; isDone: boolean }) => !isDone && !["author", "about", "tags"].includes(id));
        const parts = JSON.stringify(styleOf(theme).stickers).match(/\d+\.\d+/g);
        return [nth % 6, JSON.stringify(name), mark(theme), mark(seen.light), mark(seen.dark), unread.length, lacking.length, parts?.length ?? 0].join("\t");
    }),
);
