// What a sample of code points is, and texts taken apart.
const dice = (await import("studio/making/chance.ts")).dice;
const KINDS = [/\p{L}/u, /\p{M}/u, /\p{Lu}/u, /\p{Cf}/u, /\p{Extended_Pictographic}/u, /\s/u, /\p{N}/u, /\p{Cc}/u];
const throws = dice(1);
const points: number[] = [];
for (let point = 0; point < 0x3000; point += 1) points.push(point);
while (points.length < 0x3000 + 6000) {
    const point = Math.floor(throws.next() * 0x110000);
    if (point < 0xd800 || point > 0xdfff) points.push(point);
}
let hash = 0x811c9dc5;
const lines: string[] = [];
points.forEach((point, at) => {
    const letter = String.fromCodePoint(point);
    const bits = KINDS.reduce((all, kind, nth) => all | (kind.test(letter) ? 1 << nth : 0), 0);
    hash = Math.imul(hash ^ bits, 0x01000193) >>> 0;
    if (at % 512 === 511) lines.push(`kinds ${at + 1}: ${hash}`);
});
console.log(lines.join("\n"));
const TEXTS = ["Zoë Müller", "  ÅNGSTRÖM\tÉcole  ", "ﬁancée ① Ⅻ ｆｕｌｌ", "한글 테스트", "İstanbul ΌΣΟΣ", "नमस्ते", "שָׁלוֹם", "Ḿǘ ẞtraße", "e\u0301\u0327", "\u00a0\ufeffx\u2003y\u0085z"];
for (const text of TEXTS) {
    const units = (made: string) => Array.from(made, (letter) => letter.codePointAt(0)!.toString(16)).join(" ");
    console.log(`apart: ${units(text.normalize("NFD"))}`);
    console.log(`apart by meaning: ${units(text.normalize("NFKD"))}`);
    console.log(`small: ${units(text.toLowerCase())}`);
    console.log(`large: ${units(text.toUpperCase())}`);
}
