import { plugin, type Found } from "glint";

export default plugin({
    search: {
        // plugin.json calls this function for "color ff8800" in Ctrl+K. It gets what is typed behind the keyword.
        color(text) {
            const [, hex] = /^#?([0-9a-f]{6})$/i.exec(text.trim()) ?? [];
            if (!hex) return [];
            const [red, green, blue] = [0, 2, 4].map((at) => parseInt(hex.slice(at, at + 2), 16));

            // Whoever chooses one has it on the clipboard. It could show a page too, or open something.
            const copied = (title: string): Found => ({ title, detail: "Copy", run: ({ copy }) => copy(title) });
            return [
                copied(`#${hex.toLowerCase()}`),
                copied(`rgb(${red}, ${green}, ${blue})`),
                copied(`${red / 255}, ${green / 255}, ${blue / 255}`),
            ];
        },
    },
});
