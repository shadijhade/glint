// What an agent gives to a tool, held against the JSON schema of the tool. Whatever of that is looked at here is in the
// tables below. A schema with more in it is refused: the plugin would count on what nobody looks at.

/** The types that a value can be of. */
const TYPES = {
    object: (value) => value !== null && typeof value === "object" && !Array.isArray(value),
    array: (value) => Array.isArray(value),
    string: (value) => typeof value === "string",
    number: (value) => typeof value === "number",
    integer: (value) => Number.isInteger(value),
    boolean: (value) => typeof value === "boolean",
    null: (value) => value === null,
};

/** How many characters there are in a `text`. */
const lengthOf = (text) => [...text].length;
const quoted = (value) => JSON.stringify(value);

/**
 * The keys that say how much, how long or how large: the type that each is about, whether it is so, and what is wrong
 * where it isn't.
 */
const LIMITS = {
    minimum: ["number", (value, least) => value >= least, (value, least) => `${value} is less than ${least}`],
    maximum: ["number", (value, most) => value <= most, (value, most) => `${value} is more than ${most}`],
    exclusiveMinimum: ["number", (value, than) => value > than, (value, than) => `${value} isn't more than ${than}`],
    exclusiveMaximum: ["number", (value, than) => value < than, (value, than) => `${value} isn't less than ${than}`],
    minLength: ["string", (value, least) => lengthOf(value) >= least, (_, least) => `it needs ${least} characters`],
    maxLength: ["string", (value, most) => lengthOf(value) <= most, (_, most) => `it has over ${most} characters`],
    minItems: ["array", ({ length }, least) => length >= least, (_, least) => `it needs ${least} items`],
    maxItems: ["array", ({ length }, most) => length <= most, (_, most) => `it has over ${most} items`],
    pattern: [
        "string",
        (value, pattern) => new RegExp(pattern, "u").test(value),
        (value, pattern) => `${quoted(value)} doesn't fit ${pattern}`,
    ],
};

/** What each key can be. Those from `title` on only tell the agent something. */
const KEYS = {
    type: (value) => (isList(value) ? value : [value]).every((one) => TYPES.string(one) && Object.hasOwn(TYPES, one)),
    enum: TYPES.array,
    const: () => true,
    properties: TYPES.object,
    required: TYPES.array,
    additionalProperties: (value) => TYPES.boolean(value) || TYPES.object(value),
    items: TYPES.object,
    anyOf: isList,
    oneOf: isList,
    allOf: isList,
    $ref: (value, whole) => refersTo(value, whole) !== undefined,
    $defs: TYPES.object,
    ...Object.fromEntries(Object.keys(LIMITS).map((key) => [key, TYPES.number])),
    pattern: (value) => Boolean(new RegExp(value, "u")),
    title: TYPES.string,
    description: TYPES.string,
    default: () => true,
    examples: TYPES.array,
    format: TYPES.string,
};

/** Where the schemas are that others name. */
const DEFS = "#/$defs/";

/** The most that an agent is told of at once: how many things, how many names in one of them, and how many characters. */
const MOST_WRONGS = 10;
const MOST_NAMES = 30;
const MOST_LENGTH = 1_500;

/**
 * Looks whether all in `schema` is looked at here. It is a part of the schema `whole`, and stands `at` this place in what
 * the plugin has written.
 */
export function checkSchema(schema, at, whole = schema) {
    const complain = (what) => {
        throw new TypeError(`${at}: ${what}`);
    };
    if (!TYPES.object(schema)) complain("this is no JSON schema");
    for (const [key, value] of Object.entries(schema)) {
        if (!Object.hasOwn(KEYS, key)) complain(`Glint doesn't look at "${key}"`);
        if (!KEYS[key](value, whole)) complain(`${short(value)} can't be its "${key}"`);
    }
    for (const [place, one] of schemasIn(schema)) checkSchema(one, `${at}.${place}`, whole);
}

/** The schemas that are right in this one, with their places in it. */
function* schemasIn({ items, additionalProperties: others, properties, $defs, anyOf, oneOf, allOf }) {
    if (items) yield ["items", items];
    if (TYPES.object(others)) yield ["additionalProperties", others];
    for (const [key, each] of Object.entries({ properties, $defs, anyOf, oneOf, allOf })) {
        for (const [name, one] of Object.entries(each ?? {})) yield [`${key}.${name}`, one];
    }
}

/** Whether this is a list with something in it. */
function isList(value) {
    return TYPES.array(value) && value.length > 0;
}

/** Whether a `value` is of a `type`, or of one of several. It is when there is none. */
function isOf(type, value) {
    return type === undefined || [type].flat().some((one) => TYPES[one](value));
}

/** What the `$ref` that is `written` in the schema `whole` stands for. */
function refersTo(written, whole) {
    const name = String(written).startsWith(DEFS) ? written.slice(DEFS.length) : "";
    return Object.hasOwn(whole.$defs ?? {}, name) ? whole.$defs[name] : undefined;
}

/** What is wrong with a `value` by the `schema`, for the agent: a line for each thing. Nothing is when it is empty. */
export function wrongIn(schema, value) {
    const wrongs = [...wrongsOf(schema, value, "", schema)];
    const more = wrongs.length - MOST_WRONGS;
    const said = wrongs.slice(0, MOST_WRONGS).map((wrong) => cut(wrong, MOST_LENGTH));
    return [...said, ...(more > 0 ? [`And ${more} more`] : [])].join("\n");
}

/** The same one after another, for the `value` that is `at` this place in what the agent gives. */
function* wrongsOf(schema, value, at, whole) {
    const says = (what) => (at ? `${at}: ${what}` : what);
    if (!isOf(schema.type, value)) {
        yield says(`${short(value)} is no ${[schema.type].flat().join(" and no ")}`);
        // All else is about values of another type.
        return;
    }
    if (schema.enum && !schema.enum.some((one) => isSame(one, value))) {
        yield says(`${short(value)} is none of ${some(schema.enum.map(short))}`);
    }
    if ("const" in schema && !isSame(schema.const, value)) yield says(`it has to be ${quoted(schema.const)}`);
    for (const [key, [type, isSo, what]] of Object.entries(LIMITS)) {
        if (key in schema && TYPES[type](value) && !isSo(value, schema[key])) yield says(what(value, schema[key]));
    }
    if (schema.$ref) yield* wrongsOf(refersTo(schema.$ref, whole), value, at, whole);
    for (const one of schema.allOf ?? []) yield* wrongsOf(one, value, at, whole);
    if (schema.anyOf) yield* choice(schema.anyOf, false, value, at, whole);
    if (schema.oneOf) yield* choice(schema.oneOf, true, value, at, whole);
    if (TYPES.array(value) && TYPES.object(schema.items)) {
        for (const [number, item] of value.entries()) yield* wrongsOf(schema.items, item, `${at}[${number}]`, whole);
    }
    if (TYPES.object(value)) yield* wrongsInside(schema, value, at, whole);
}

/** What is wrong where a value has to fit one `of` these schemas, or `isOne` alone. */
function* choice(of, isOne, value, at, whole) {
    const wrongs = of.map((one) => [...wrongsOf(one, value, at, whole)]);
    const fits = wrongs.filter(({ length }) => !length).length;
    if (fits === 1 || (fits && !isOne)) return;
    const what = fits ? `it can be only one of ${of.length} things, and is ${fits}` : "it is nothing that it can be";
    yield at ? `${at}: ${what}` : what;
    if (fits) return;
    // The one that it is closest to says what is missing: one for values of its type, if there is any.
    const far = (number) => wrongs[number].length + (isOf(of[number].type, value) ? 0 : 1_000);
    yield* wrongs[[...wrongs.keys()].sort((a, b) => far(a) - far(b))[0]];
}

/** What is wrong with what is in an object. */
function* wrongsInside({ properties = {}, required = [], additionalProperties: others = true }, value, at, whole) {
    const placeOf = (name) => (at ? `${at}.${name}` : name);
    for (const name of required) if (!Object.hasOwn(value, name)) yield `${placeOf(name)}: this is missing`;
    for (const [name, one] of Object.entries(value)) {
        const place = placeOf(name);
        if (Object.hasOwn(properties, name)) yield* wrongsOf(properties[name], one, place, whole);
        else if (TYPES.object(others)) yield* wrongsOf(others, one, place, whole);
        else if (!others) yield `${place}: there is no such key here, only ${some(Object.keys(properties))}`;
    }
}

/** Whether two values are the same as JSON. */
function isSame(a, b) {
    if (a === b) return true;
    if (Object(a) !== a || Object(b) !== b || Array.isArray(a) !== Array.isArray(b)) return false;
    const names = Object.keys(a);
    const isIn = (name) => Object.hasOwn(b, name) && isSame(a[name], b[name]);
    return names.length === Object.keys(b).length && names.every(isIn);
}

/** `value` as it is named in a sentence. */
function short(value) {
    return cut(quoted(value) ?? "nothing", 40);
}

/** `text` with so many characters at most. */
function cut(text, most) {
    return lengthOf(text) > most ? `${[...text].slice(0, most).join("")}…` : text;
}

/** These `names` one after another. Of many there are the first ones, and how many more: the agent has all of them. */
function some(names) {
    const more = names.length - MOST_NAMES;
    return `${names.slice(0, MOST_NAMES).join(", ")}${more > 0 ? ` and ${more} more` : ""}`;
}
