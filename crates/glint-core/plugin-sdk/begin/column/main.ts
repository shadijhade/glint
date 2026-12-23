import { plugin } from "glint";

export default plugin({
    columns: {
        // plugin.json calls this function for the column "Lines". It gets a file, and gives what stands in its row.
        async lines(item) {
            // It runs for every row, so it has to be quick.
            if (item.size > 20_000_000) return null;
            let lines = 0;
            for await (const _ of item.lines()) lines += 1;
            return lines;
        },
    },
});
