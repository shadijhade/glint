import { plugin, ui, type Value } from "glint";

export default plugin({
    previews: {
        // plugin.json calls this function for "Problems". It gets the file that is shown.
        async problems({ item }) {
            const rows: Value[][] = [];
            let number = 0;
            for await (const line of item.lines()) {
                number += 1;
                if (/error|failed/i.test(line)) rows.push([number, { chip: "error", tone: "bad" }, line.trim()]);
                else if (/warn/i.test(line)) rows.push([number, { chip: "warning", tone: "warn" }, line.trim()]);
            }

            // What it returns is shown in place of the file.
            if (rows.length === 0) return ui.note("There are no problems in it", "good");
            return ui.table(["Line", "Kind", "What it says"], rows);
        },
    },
});
