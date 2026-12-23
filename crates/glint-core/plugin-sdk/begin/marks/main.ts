import { plugin, type Marks } from "glint";

export default plugin({
    marks: {
        // plugin.json calls this function. It gets the folder that is open, and gives a mark for each name in it.
        async today(folder) {
            const today = new Date().toDateString();
            const marks: Marks = {};
            for (const item of await folder.list()) {
                if (item.modified.toDateString() === today) marks[item.name] = { text: "today", tone: "good" };
            }
            // This one stands above the files.
            const count = Object.keys(marks).length;
            if (count > 0) marks["."] = `${count} changed today`;
            return marks;
        },
    },
});
