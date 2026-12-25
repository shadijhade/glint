//! With nothing made up: Deno runs a plugin in TypeScript, which imports the module `glint`.

use super::*;
use crate::plugins::engine::in_place;
use std::path::Path;

/// What each test has for its plugin's `main.ts`.
fn plugin(id: &str, code: &str) -> Played {
    let deno = std::env::var_os("GLINT_PLUGIN_ENGINE").expect("GLINT_PLUGIN_ENGINE says where Deno is");
    let mut played = Played::new(id, "");
    // The names of folders can have anything in them.
    let folder = played.scratch.path().join("of Ada, (new) ä");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("main.ts"), code).unwrap();
    played.engine = in_place(played.scratch.path(), deno.into(), id, &folder, "main.ts").unwrap();
    played
}

/// The place of a fault in `file`.
fn at(file: &str, line: u32) -> impl Fn(&Spot) -> bool {
    move |spot| spot.file == file && spot.line == line && spot.column > 0
}

#[test]
#[ignore = "needs Deno: GLINT_PLUGIN_ENGINE says where it is"]
fn a_plugin_reads_what_was_chosen_and_writes_beside_it() {
    let played = plugin(
        "deno-runs",
        r#"import { app, plugin, type Call } from "glint";

        export default plugin({
            commands: {
                async copies({ items }: Call) {
                    const [item] = items;
                    const text = await item.text();
                    const copy = await item.beside("copy.txt").write(text.toUpperCase());
                    return `${text} is in ${copy.name} (${app.language})`;
                },
            },
        });"#,
    );
    assert_eq!(played.page_of("copies"), "text is in copy.txt (en)");
    let copy = std::fs::read_to_string(played.scratch.path().join("copy.txt"));
    assert_eq!(copy.unwrap(), "TEXT");
}

#[test]
#[ignore = "needs Deno: GLINT_PLUGIN_ENGINE says where it is"]
fn a_fault_has_its_place_in_the_file_as_it_was_written() {
    let played = plugin(
        "deno-fails",
        r#"import { plugin } from "glint";
        interface Row { cells: string[] }
        export default plugin({
            commands: {
                fails: () => ({} as { row?: Row }).row!.cells,
                async refused({ items }) {
                    await items[0].write("");
                },
                says() {
                    throw new Error("There are no tables in it");
                },
            },
        });"#,
    );
    let stopped = played.run("fails").stopped();
    let is_there = at("main.ts", 5);
    assert!(
        matches!(&stopped, Stopped::BrokenAt(spot, _) if is_there(spot)),
        "{stopped:?}"
    );
    assert!(stopped.to_string().contains("main.ts, line 5: "), "{stopped}");
    let logged = log("deno-fails").join("\n");
    assert!(logged.contains("(main.ts:5:"), "{logged}");
    // What was asked for in vain is no less a fault of the code there.
    let refused = played.run("refused").stopped();
    assert!(
        matches!(&refused, Stopped::BrokenAt(spot, _) if at("main.ts", 7)(spot)),
        "{refused:?}"
    );
    assert_eq!(
        played.run("says").stopped(),
        Stopped::Said("There are no tables in it".into())
    );

    let wrong = plugin(
        "deno-wrong",
        "import { plugin } from \"glint\";\n\nexport default plugin({;",
    );
    let stopped = wrong.run("any").stopped();
    assert!(
        matches!(&stopped, Stopped::BrokenAt(spot, _) if at("main.ts", 3)(spot)),
        "{stopped:?}"
    );
}

#[test]
#[ignore = "needs Deno: GLINT_PLUGIN_ENGINE says where it is"]
fn there_is_no_way_past_glint() {
    let outside = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let outside = url::Url::from_file_path(outside).unwrap();
    let played = plugin(
        "deno-tries",
        &r#"import { plugin } from "glint";
        const how = async (does: () => unknown) => {
            try {
                await does();
                return "done";
            } catch (error) {
                return (error as Error).name;
            }
        };
        const all = globalThis as any;
        export default plugin({
            commands: {
                async tries() {
                    const said = [
                        typeof all.Deno,
                        typeof all.process,
                        await how(() => import("node:fs" + "")),
                        await how(() => import("npm:chalk@5" + "")),
                        await how(() => import("https://localhost/a.js" + "")),
                        await how(() => import("OUTSIDE", { with: { type: "text" } } as any)),
                        await how(() => fetch("https://localhost/")),
                        await how(() => new all.Worker("data:text/javascript,")),
                    ];
                    return said.join(" ");
                },
            },
        });"#
            .replace("OUTSIDE", outside.as_str()),
    );
    assert_eq!(
        played.page_of("tries"),
        "undefined undefined TypeError TypeError TypeError TypeError Refused TypeError"
    );
}

#[test]
#[ignore = "needs Deno: GLINT_PLUGIN_ENGINE says where it is"]
fn an_agent_works_with_the_tools_of_a_page() {
    let mut played = plugin(
        "deno-agents",
        r#"import { agents, plugin, ui, type Asked, type Call } from "glint";
        let color = "red";
        const said: string[] = [];
        const png = Uint8Array.of(0x89, 0x50, 0x4e, 0x47);
        const wish = 'tools\nuses set {"color":5}\nuses set {"color":"blue"}\nuses see\nends Done';
        async function follows(asked: Asked, show: () => void) {
            for await (const { says, does } of asked) said.push(says ?? `It uses ${does}`);
            const { id, text } = await asked;
            said.push(`${id}: ${text}`);
            show();
        }
        export default plugin({
            commands: {
                async studio(given: Call) {
                    const show = () => {
                        said.push(given.isInSight ? "It is seen" : "Nobody sees it");
                        given.show();
                    };
                    const takes = { type: "object", properties: { color: { type: "string" } }, required: ["color"] };
                    const door = await agents.offer({
                        about: "It has a color.",
                        tools: [
                            {
                                name: "set",
                                about: "Sets the color.",
                                takes,
                                does: ({ color: to }, { agent }) => `${agent} made ${color} ${(color = to)}`,
                            },
                            { name: "see", about: "Shows it.", does: () => ({ text: color, pictures: [png, png] }) },
                        ],
                        changes: (here) => said.push(`Here: ${here.join()}`),
                    });
                    const [first] = await agents.found();
                    said.push(`${door.args[0]} ${door.here.length} ${first.name}`);
                    // The agent goes on once the function of the button is over.
                    const paint = () => void follows(agents.ask("stand-in", wish), show);
                    given.show(() => [said.join("\n"), ui.button("Paint", paint)]);
                },
            },
        });"#,
    );
    played.may.push(Grant::Agents);
    let begun = played.run("studio");
    while begun.next() != Event::Done {}
    let page = begun.session.news().page.expect("a page");
    let [text, buttons] = &page.blocks[..] else {
        panic!("{page:?}");
    };
    assert_eq!(text.what, What::Text("agent 0 Stand-in".into()));
    let What::Buttons(buttons) = &buttons.what else {
        panic!("{buttons:?}");
    };
    let press = Press {
        press: buttons[0].press.clone().expect("a function"),
        version: page.version,
        ..Press::default()
    };
    begun.session.comes_into_sight(false);
    assert_eq!(block_on(begun.session.press(press)), Ok(()));
    let mut lines = Vec::new();
    // That it is gone comes by itself, before its last word or after that.
    until(|| {
        if let Some(page) = begun.session.news().page
            && let What::Text(text) = &page.blocks[0].what
        {
            lines = text.lines().map(str::to_owned).collect();
        }
        ["Here: ", "Nobody sees it"]
            .iter()
            .all(|last| lines.iter().any(|line| line == last))
    });
    lines.retain(|line| line != "Here: ");
    let said = [
        "agent 0 Stand-in",
        "Here: Stand-in",
        "set see",
        "It uses set",
        "color: 5 is no string, 0 pictures, true",
        "It uses set",
        "Stand-in made red blue, 0 pictures, false",
        "It uses see",
        "blue, 2 pictures, false",
        "first: Done",
        "Nobody sees it",
    ];
    assert_eq!(lines, said);
}

#[test]
#[ignore = "needs Deno: GLINT_PLUGIN_ENGINE says where it is"]
fn a_thumbnail_has_the_pixels_that_a_plugin_draws() {
    let mut played = plugin(
        "deno-thumbnails",
        r#"import { plugin } from "glint";
        export default plugin({
            thumbnails: {
                async lines(item, { size }) {
                    const { length } = await item.text();
                    const [width, height] = [size, size / length];
                    const data = new Uint32Array(width * height).fill(0xff0000ff);
                    return { data, width, height };
                },
            },
        });"#,
    );
    played.may = vec![Grant::Read(Read::Shown)];
    let drawn = played.drawn(played.there("main.ts"), "lines", 100);
    assert_eq!(thumbnails::seen(drawn), (100, 25, true, vec![0, 0, 255, 255]));
}

#[test]
#[ignore = "needs Deno: GLINT_PLUGIN_ENGINE says where it is"]
fn code_that_takes_too_much_memory_is_over() {
    let played = plugin(
        "deno-fills",
        r#"import { plugin } from "glint";
        export default plugin({
            commands: {
                fills() {
                    const all: string[][] = [];
                    while (true) all.push(new Array(100_000).fill("").map((_, at) => `${at}`));
                },
                swells() {
                    const all: Uint8Array[] = [];
                    while (true) all.push(new Uint8Array(100_000_000).fill(1));
                },
            },
        });"#,
    );
    assert_eq!(played.run("swells").stopped(), Stopped::Full);
    assert_eq!(played.run("fills").stopped(), Stopped::Full);
}
