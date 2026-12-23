import { plugin, store, ui } from "glint";

export default plugin({
    places: {
        // plugin.json calls this function for "To do" in the sidebar.
        async tasks() {
            let tasks: string[] = (await store.get("tasks")) ?? [];
            let typed = "";

            async function keep(changed: string[]) {
                tasks = changed;
                await store.set("tasks", tasks);
            }

            async function add() {
                if (typed.trim() === "") return;
                await keep([...tasks, typed.trim()]);
                typed = "";
            }

            // The page is a function here, as it changes: Glint calls it again after each press.
            return () => [
                tasks.length === 0
                    ? ui.note("There is nothing to do")
                    : ui.table([{ title: "To do", value: (task) => task }], tasks, { pick: "many" }),
                ui.input("What is next", typed, { change: (to) => void (typed = to) }),
                ui.button("Add", add, { main: true, icon: "plus" }),
                ui.button("Done", ({ picked }) => keep(tasks.filter((task) => !picked.includes(task))), {
                    icon: "check",
                    off: tasks.length === 0,
                }),
            ];
        },
    },
});
