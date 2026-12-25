// Numbers, dates and sentences as the person reads them.

import { app } from "./now.js";
import { apart, filled, fromItsSide, inOrder } from "./sides.js";

const UNITS = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
const RUSSIAN_UNITS = ["Б", "КБ", "МБ", "ГБ", "ТБ", "ПБ", "ЭБ"];

/** What stands between two facts in a language that has a comma of its own. `Intl` knows none for some of them. */
const COMMAS = { ar: "، ", zh: "，" };

/** The writers of numbers and dates that were made so far: Windows' region doesn't change while a plugin runs. */
const writers = new Map();

function writer(Kind, options) {
    const key = JSON.stringify([app.locale, options]);
    if (!writers.has(key)) writers.set(key, new Kind(app.locale, options));
    return writers.get(key);
}

/** Writes values for a sentence. In a table or among facts Glint does that by itself. */
export const format = {
    number(number, digits = 3) {
        const parts = writer(Intl.NumberFormat, { maximumFractionDigits: digits }).formatToParts(number);
        // As in the rest of Glint, though somebody has set other marks for their region.
        const marks = { decimal: app.decimal, group: app.group };
        return parts.map(({ type, value }) => marks[type] ?? value).join("");
    },
    size(bytes) {
        let unit = 0;
        while (bytes >= 1024 && unit < UNITS.length - 1) {
            bytes /= 1024;
            unit += 1;
        }
        const isExact = unit === 0 || bytes >= 10;
        const number = isExact ? format.number(Math.round(bytes)) : tenths(bytes);
        return `${number} ${(app.language === "ru" ? RUSSIAN_UNITS : UNITS)[unit]}`;
    },
    date(date, { time = true, seconds = false, timeZone } = {}) {
        const part = (style) => writer(Intl.DateTimeFormat, { ...style, timeZone }).format(date);
        const day = part({ year: "numeric", month: "short", day: "numeric" });
        // With a mere space between them, as Glint has it in all languages.
        return time ? `${day} ${part({ timeStyle: seconds ? "medium" : "short" })}` : day;
    },
    duration(seconds, digits = 0) {
        const parts = 10 ** digits;
        const rounded = Math.round(seconds * parts);
        const whole = Math.floor(rounded / parts);
        const [hours, minutes] = [Math.floor(whole / 3600), Math.floor(whole / 60) % 60];
        const two = (number) => String(number).padStart(2, "0");
        const rest = digits ? `${app.decimal}${String(rounded % parts).padStart(digits, "0")}` : "";
        return `${hours ? `${hours}:${two(minutes)}` : minutes}:${two(whole % 60)}${rest}`;
    },
    list: (things) => fromItsSide(new Intl.ListFormat(app.language).format(given(things))),
    facts: (facts) => fromItsSide(given(facts).join(COMMAS[app.language.split("-")[0]] ?? ", ")),
};

/** Those of `values` that say something, as they stand in a sentence. */
function given(values) {
    const said = Array.from(values).filter((value) => value || value === 0);
    return said.map((value) => written(value));
}

/** A `value` as it stands in a sentence, or in the code in one. */
function written(value, isCode = false) {
    if (typeof value !== "number") return isCode ? String(value) : apart(value);
    const number = format.number(value);
    // Digits stand as they are read, whatever is around them. A minus before them doesn't.
    return isCode || value >= 0 ? number : apart(number);
}

/** `number` with one decimal: 1.5, and 2.0. */
function tenths(number) {
    return (Math.round(number * 10) / 10).toFixed(1).replace(".", app.decimal);
}

/**
 * What says the plugin's own sentences in the interface's language, from these `languages`: by the language's code,
 * each sentence as the plugin has it and as it is there.
 */
export function words(languages) {
    return (sentence, values = {}) => {
        const codes = [app.language, app.language.split("-")[0], "en"];
        const code = codes.find((code) => languages[code]?.[sentence] !== undefined);
        let said = languages[code]?.[sentence] ?? sentence;
        if (typeof said === "object") said = said[new Intl.PluralRules(code).select(values.n)] ?? said.other;
        const line = filled(inOrder(said), (name, isCode) => {
            const value = values[name];
            return value === undefined ? undefined : written(value, isCode);
        });
        return fromItsSide(line);
    };
}
