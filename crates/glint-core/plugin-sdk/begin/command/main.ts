import { plugin, ui, type Item } from "glint";

export default plugin({
    commands: {
        // plugin.json calls this function for "Count words". It gets the files that were right-clicked.
        async count({ items, progress }) {
            const rows: [Item, number, number][] = [];
            for (const item of items) {
                await progress(rows.length, items.length, item.name);
                const text = await item.text();
                rows.push([item, text.split("\n").length, text.split(/\s+/).filter(Boolean).length]);
            }

            async function save() {
                const lines = rows.map((row) => `${row.join("\t")}\n`);
                await items[0].beside("Words.tsv").write(["Name\tLines\tWords\n", ...lines]);
            }

            // What it returns is its page.
            return ui.page(
                "Words",
                ui.table(["Name", "Lines", "Words"], rows),
                ui.button("Save as a table", save, { main: true, closes: true, icon: "save" }),
            );
        },
    },
});
