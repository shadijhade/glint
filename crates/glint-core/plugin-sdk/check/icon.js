// A plugin's icon and its pictures. An icon is `icon.svg` or `icon.png`, and is shown at 32 to 128 pixels, on light and
// on dark. An SVG can only draw: everything that loads, runs or looks like a text of Glint's is refused.

const LARGEST_SVG = 32 * 1024;
const LARGEST_PNG = 100 * 1024;
export const LARGEST_PICTURE = 1024 * 1024;

const ELEMENTS = new Set(
    (
        "svg g path rect circle ellipse line polyline polygon defs linearGradient radialGradient stop clipPath " +
        "mask title"
    ).split(" "),
);
const ATTRIBUTES = new Set(
    (
        "xmlns viewBox width height x y x1 y1 x2 y2 cx cy r rx ry fx fy d points id transform offset pathLength version " +
        "fill fill-opacity fill-rule stroke stroke-width stroke-linecap stroke-linejoin stroke-miterlimit stroke-opacity " +
        "stroke-dasharray stroke-dashoffset opacity stop-color stop-opacity clip-path clip-rule mask maskUnits " +
        "gradientUnits gradientTransform spreadMethod clipPathUnits maskContentUnits color"
    ).split(" "),
);

/** What is wrong with the icon in the file called `name`, each as a sentence. */
export function iconFaults(name, bytes) {
    return name.endsWith(".svg") ? svgFaults(new TextDecoder().decode(bytes), bytes.length) : pngFaults(bytes);
}

function svgFaults(text, size) {
    const faults = [];
    if (size > LARGEST_SVG) faults.push(`It has ${size} bytes, and there is room for ${LARGEST_SVG}`);
    const drawn = text.replace(/^\s*<\?xml[^?]*\?>/, "").replace(/<!--(?:(?!--)[^])*-->/g, "");
    if (/<[!?]/.test(drawn) || /&(?!(amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);)/.test(drawn)) {
        return [...faults, "It has a document type, an entity, a style sheet or the like. An icon needs none"];
    }
    const tags = [...drawn.matchAll(/<(\/?)([^\s/>]+)((?:"[^"]*"|'[^']*'|[^"'>])*?)(\/?)>/g)];
    const left = drawn.replace(/<(?:"[^"]*"|'[^']*'|[^"'>])*>/g, "");
    if (/[<>]/.test(left) || tags.length === 0) return [...faults, "It can't be read as SVG"];

    const open = [];
    const ids = new Set();
    const used = new Set();
    for (const { 1: closes, 2: element, 3: written, 4: isEmpty } of tags) {
        if (closes) {
            if (open.pop() !== element) {
                return [...faults, `It can't be read as SVG: </${element}> closes what isn't open`];
            }
            continue;
        }
        if (!ELEMENTS.has(element)) faults.push(`It has a <${element}>, and an icon only draws shapes`);
        for (const [, attribute, double, single] of written.matchAll(/([^\s=]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g)) {
            const value = double ?? single;
            if (!ATTRIBUTES.has(attribute)) faults.push(`<${element}> has ${attribute}="…", which no icon needs`);
            if (attribute === "id") ids.add(value);
            for (const [, , id, other] of value.matchAll(/url\(\s*(['"]?)(?:#([^)'"]+)|([^)]*))\1\s*\)/g)) {
                if (id === undefined) faults.push(`<${element}> loads ${JSON.stringify(other)}`);
                else used.add(id);
            }
        }
        if (!isEmpty) open.push(element);
    }
    if (open.length > 0) faults.push(`It can't be read as SVG: <${open.at(-1)}> isn't closed`);
    for (const id of used) if (!ids.has(id)) faults.push(`It is filled with "#${id}", which isn't there`);

    const [, box] = /<svg\b[^>]*\bviewBox\s*=\s*["']([^"']*)["']/.exec(drawn) ?? [];
    const [x, y, width, height] = (box ?? "")
        .trim()
        .split(/[\s,]+/)
        .map(Number);
    if (x !== 0 || y !== 0 || !(width > 0) || width !== height) {
        faults.push('It isn\'t square: begin with <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">');
    }
    return faults;
}

function pngFaults(bytes) {
    if (kindOf(bytes) !== "png") return ["It is no PNG"];
    const faults = [];
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const [width, height] = [view.getUint32(16), view.getUint32(20)];
    if (width !== 256 || height !== 256) faults.push(`It has ${width} × ${height} pixels, and has to have 256 × 256`);
    if (bytes.length > LARGEST_PNG) faults.push(`It has ${bytes.length} bytes, and there is room for ${LARGEST_PNG}`);
    return faults;
}

/** What kind of picture `bytes` are: "png", "jpg", "webp" or "gif", by how they begin. */
export function kindOf(bytes) {
    const begins = String.fromCharCode(...bytes.subarray(0, 12));
    if (begins.startsWith("\x89PNG\r\n\x1A\n") && bytes.length > 33) return "png";
    if (begins.startsWith("\xFF\xD8\xFF")) return "jpg";
    if (begins.startsWith("RIFF") && begins.endsWith("WEBP")) return "webp";
    if (/^GIF8[79]a/.test(begins)) return "gif";
    return undefined;
}
