// Numbers, dates and sentences as the person reads them.

import { app, apart } from "./now.js";

const UNITS = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];

/** The writers of numbers and dates that were made so far: Windows' region doesn't change while a plugin runs. */
const writers = new Map();

function writer(Kind, options) {
    const key = JSON.stringify([app.region, options]);
    if (!writers.has(key)) writers.set(key, new Kind(app.region, { numberingSystem: "latn", ...options }));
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
        return `${number} ${UNITS[unit]}`;
    },
    date(date, { time = true, seconds = false } = {}) {
        const timeStyle = seconds ? "medium" : "short";
        const styles = { dateStyle: "medium", timeStyle: time ? timeStyle : undefined };
        return writer(Intl.DateTimeFormat, styles).format(date);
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
    list: (things) => new Intl.ListFormat(app.language).format(Array.from(things, apart)),
};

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
        return said.replace(/\{(\w+)\}/g, (whole, name) => {
            const value = values[name];
            if (value === undefined) return whole;
            return typeof value === "number" ? format.number(value) : apart(value);
        });
    };
}
