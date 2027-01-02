//! What a plugin gets of Glint, with the one that stands in for it in the tests of every plugin.

use crate::fault::{Done, Fault};
use crate::files::{Finds, Item, PIECE, Place, Writes, find, item_at};
use crate::net::{self, request, servers};
use crate::page::{Cell, ui};
use crate::picture::Picture;
use crate::plan::{Step, plan};
use crate::programs::{self, program};
use crate::run::{both, pause, sleep};
use crate::serve::{Found, Mark, Plugin, Stay, Times};
use crate::store::{self, secret};
use crate::test::{Around, File, Glint, Played, Replied, Started, Talks, Window};
use crate::threads::{Says, apart};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;

/// Runs `work` as a command of a plugin that `may` do this, on what is at `paths` in the window that `makes` makes up. What
/// it came to.
fn runs<T, F>(
    may: &Json,
    paths: &[&str],
    makes: impl FnOnce(&Around),
    work: impl Fn(Stay) -> F + 'static,
) -> (Done<T>, Window)
where
    T: 'static,
    F: Future<Output = Done<T>> + 'static,
{
    let end = Rc::new(RefCell::new(None));
    let ends = Rc::clone(&end);
    let plugin = Plugin::default().command("do", move |call| {
        let (work, ends) = (work(call), Rc::clone(&ends));
        async move {
            *ends.borrow_mut() = Some(work.await);
            Ok(None)
        }
    });
    let window = Window::open(plugin, may, json!({}));
    makes(&window.around);
    window.run("do", paths);
    let end = end.borrow_mut().take().expect("the command has ended");
    (end, window)
}

fn names(items: &[Item]) -> Vec<&str> {
    items.iter().map(|item| item.name.as_str()).collect()
}

#[test]
fn files_are_read_whole_in_parts_and_by_their_lines() {
    let makes = |around: &Around| {
        let mut files = around.files.borrow_mut();
        files.add("C:\\a\\one.txt", "first\r\nsecond ü\n\nlast");
        files.add("C:\\a\\big.bin", File::of_bytes(vec![7; 2 * PIECE + 9]));
        files.add("C:\\a\\in.json", "{\"a\": [1, 2]}");
        files.add("C:\\a\\empty.txt", "");
    };
    let paths = ["C:\\a\\one.txt", "C:\\a\\big.bin", "C:\\a\\in.json", "C:\\a\\empty.txt"];
    let (end, _) = runs(&json!([{ "read": "chosen" }]), &paths, makes, |call| async move {
        let [one, big, json, empty] = call.items.as_slice() else {
            panic!("{:?}", call.items);
        };
        let mut lines = one.lines();
        let mut all = Vec::new();
        while let Some(line) = lines.next().await? {
            all.push(line);
        }
        assert_eq!(all, ["first", "second ü", "", "last"]);
        assert_eq!(one.bytes_from(7, Some(6)).await?, b"second");
        assert!(empty.lines().next().await?.is_none() && empty.text().await?.is_empty());
        assert_eq!(json.json().await?, json!({ "a": [1, 2] }));

        let (mut pieces, mut sizes) = (big.pieces(8), Vec::new());
        while let Some(piece) = pieces.next().await? {
            sizes.push(piece.len());
        }
        assert_eq!(sizes, [PIECE, PIECE, 1]);
        assert_eq!(big.hash(0, Some(9)).await?, big.hash(99, Some(9)).await?);
        assert_ne!(big.hash(0, None).await?, one.hash(0, None).await?);
        Ok(())
    });
    assert_eq!(end, Ok(()));
}

#[test]
fn a_work_on_another_thread_reads_files_too() {
    let makes = |around: &Around| {
        let mut files = around.files.borrow_mut();
        files.add("C:\\a\\big.bin", File::of_bytes(vec![7; 2 * PIECE + 9]));
        files.add("C:\\a\\other.txt", "beside it");
    };
    let may = json!([{ "read": "chosen" }, { "read": "beside" }]);
    let (end, _) = runs(&may, &["C:\\a\\big.bin"], makes, |call| async move {
        let item = call.item()?;
        let says: Says = Rc::new(move |done, of| {
            let call = call.clone();
            Box::pin(async move { call.progress(Some((done, of)), None).await })
        });
        apart(&says, move |home| {
            let (mut pieces, mut sizes) = (home.pieces(&item, 8), Vec::new());
            while let Some(piece) = pieces.next()? {
                sizes.push(piece.len());
                home.says(f64::from(u32::try_from(sizes.len()).unwrap_or(0)), 3.0)?;
            }
            let mut parts = home.parts(&item, 1, 250, 100);
            while let Some(part) = parts.next()? {
                sizes.push(part.len());
            }
            let other = home.item_at("C:\\a\\other.txt")?.expect("a file");
            let refused = home.item_at("C:\\b.txt");
            assert!(matches!(refused, Err(Fault::Refused(_))), "{refused:?}");
            Ok((sizes, home.bytes(&other, 0, Some(6))?))
        })
        .await
    });
    assert_eq!(end, Ok((vec![PIECE, PIECE, 1, 100, 100, 50], b"beside".to_vec())));
}

#[test]
fn a_work_on_another_thread_writes_files_too() {
    let makes = |around: &Around| around.files.borrow_mut().add("C:\\a\\one.txt", "one");
    let may = json!([{ "read": "chosen" }, { "write": "beside" }]);
    let quiet = || -> Says { Rc::new(|_, _| Box::pin(async { Ok(()) })) };
    let (end, window) = runs(&may, &["C:\\a\\one.txt"], makes, move |call| {
        let quiet = quiet();
        async move {
            let item = call.item()?;
            apart(&quiet, move |home| {
                let begin = |name: &str| Ok::<_, Fault>(home.write(&item.beside(name)?, Writes::default()));
                let mut large = begin("large.bin")?;
                for part in 0..40_u8 {
                    large.add(&vec![part; 300_000])?;
                }
                let large = large.finish()?;
                let mut small = begin("small.txt")?;
                small.add(b"a few ")?;
                small.add(b"words")?;
                // One that isn't finished is never seen.
                let mut dropped = begin("dropped.bin")?;
                dropped.add(&vec![1; 3 << 20])?;
                drop(dropped);
                // And nothing can be written where the plugin may not.
                let place = Place {
                    name: "x.txt".into(),
                    path: "C:\\b\\x.txt".into(),
                };
                let mut refused = home.write(&place, Writes::default());
                let refused = (0..50).find_map(|_| refused.add(&vec![1; 2 << 20]).err());
                Ok((large.name, small.finish()?.name, refused))
            })
            .await
        }
    });
    let (large, small, refused) = end.expect("it has written");
    assert_eq!((&*large, &*small), ("large.bin", "small.txt"));
    assert!(matches!(refused, Some(Fault::Refused(_))), "{refused:?}");
    let files = window.around.files.borrow();
    assert_eq!(files.text("C:\\a\\small.txt"), "a few words");
    let large = files.bytes("C:\\a\\large.bin");
    assert!(
        large.len() == 40 * 300_000
            && large
                .chunks(300_000)
                .enumerate()
                .all(|(part, bytes)| { bytes.iter().all(|byte| usize::from(*byte) == part) })
    );
    assert_eq!(files.paths().len(), 3, "{:?}", files.paths());
}

#[test]
fn a_folder_is_looked_through_without_following_links() {
    let makes = |around: &Around| {
        let mut files = around.files.borrow_mut();
        for path in [
            "C:\\a\\x\\1.txt",
            "C:\\a\\x\\y\\2.TXT",
            "C:\\a\\skip\\3.txt",
            "C:\\a\\z.md",
            "C:\\other\\4.txt",
        ] {
            files.add(path, "text");
        }
        let mut away = File::folder();
        away.is_link = true;
        files.add("C:\\a\\away", away);
    };
    let (end, _) = runs(&json!([{ "read": "chosen" }]), &["C:\\a"], makes, |call| async move {
        let folder = call.item()?;
        let (mut walk, mut all) = (folder.walk(), Vec::new());
        while let Some(item) = walk.next().await.map_err(|(_, fault)| fault)? {
            all.push(item);
        }
        let mut walked = names(&all);
        // A folder comes right before what is in it.
        assert!(walked.iter().position(|name| *name == "y") < walked.iter().position(|name| *name == "2.TXT"));
        walked.sort_unstable();
        assert_eq!(walked, ["1.txt", "2.TXT", "3.txt", "away", "skip", "x", "y", "z.md"]);
        assert_eq!(folder.total().await?, (16.0, 4.0));

        for (finds, names) in [
            (
                Finds {
                    types: &["txt"],
                    skip: &["skip"],
                    ..Finds::default()
                },
                vec!["1.txt", "2.TXT"],
            ),
            (
                Finds {
                    names: &["?.md", "z*"],
                    ..Finds::default()
                },
                vec!["z.md"],
            ),
        ] {
            let (mut found, mut all) = (find(&folder, finds).await?, Vec::new());
            while let Some(item) = found.next().await? {
                all.push(item.name);
            }
            all.sort_unstable();
            assert_eq!(all, names);
            assert_eq!(found.missed, []);
        }
        Ok(())
    });
    assert_eq!(end, Ok(()));
}

#[test]
fn a_file_is_written_whole_or_not_at_all_and_only_where_the_plugin_may() {
    let makes = |around: &Around| around.files.borrow_mut().add("C:\\a\\one.txt", "old");
    let may = json!([{ "read": "chosen" }, { "read": "beside" }, { "write": "beside" }]);
    let (end, window) = runs(&may, &["C:\\a\\one.txt"], makes, |call| async move {
        let item = call.item()?;
        // What isn't to be written over gets a name that is free.
        let other = item.beside("one.txt")?.write(b"new", false).await?;
        assert_eq!(other.name, "one (2).txt");
        let mut writing = item.beside("parts.bin")?.begin(Writes::default()).await?;
        for _ in 0..3 {
            writing.add(&vec![1; 1 << 20]).await?;
        }
        assert_eq!(writing.finish().await?.size, f64::from(3 << 20));
        // Nobody finishes this one.
        let mut writing = item.beside("half.bin")?.begin(Writes::default()).await?;
        writing.add(&vec![1; 2 << 20]).await?;
        drop(writing);
        let folder = item.beside("more")?.make_folder().await?;
        folder.inside("in.txt").write(b"in", true).await?;
        assert_eq!(item_at("C:\\a\\none").await, Ok(None));
        let refused = item_at("C:\\windows\\win.ini").await;
        assert!(matches!(refused, Err(Fault::Refused(_))), "{refused:?}");
        Ok(())
    });
    assert_eq!(end, Ok(()));
    let files = window.around.files.borrow();
    assert_eq!(
        (files.text("C:\\a\\one.txt"), files.text("C:\\a\\one (2).txt")),
        ("old".into(), "new".into())
    );
    assert_eq!(files.text("C:\\a\\more\\in.txt"), "in");
    assert!(
        !files.paths().iter().any(|path| path.contains("half")),
        "{:?}",
        files.paths()
    );
}

#[test]
fn a_program_says_what_it_does_while_it_runs_and_why_it_failed() {
    let makes = |around: &Around| {
        around
            .programs
            .borrow_mut()
            .add("git", |started, _| match started.args[0].as_str() {
                "log" => Played {
                    out: vec![b"one\r\ntw".to_vec(), b"o\nthree".to_vec()],
                    ..Played::default()
                },
                "cat" => Played {
                    out: vec![started.input.clone()],
                    ..Played::default()
                },
                _ => Played {
                    errors: b"warning: x\nfatal: no such thing\n".to_vec(),
                    code: 128,
                    ..Played::default()
                },
            });
    };
    let (end, window) = runs(
        &json!([{ "run": "git" }, { "run": "gone" }]),
        &[],
        makes,
        |_| async move {
            let mut running = program("git", ["log"]).within("C:\\a").env("LANG", "C").start().await?;
            let mut lines = Vec::new();
            while let Some(line) = running.line().await? {
                lines.push(line);
            }
            assert_eq!(lines, ["one", "two", "three"]);
            let long = vec![b'x'; 3 << 20];
            assert_eq!(program("git", ["cat"]).reads(long.clone()).run().await?.bytes, long);
            let failed = program("git", ["push"]).run().await.expect_err("it fails");
            assert_eq!(failed.to_string(), "git: fatal: no such thing");
            assert_eq!(program("git", ["push"]).codes(&[0, 128]).run().await?.code, 128);
            assert!(programs::is_here("git").await? && !programs::is_here("gone").await?);
            let refused = program("format", ["c:"]).run().await;
            assert!(matches!(refused, Err(Fault::Refused(_))), "{refused:?}");
            Ok(())
        },
    );
    assert_eq!(end, Ok(()));
    let programs = window.around.programs.borrow();
    let (_, first) = &programs.started[0];
    assert_eq!(
        (first.folder.as_deref(), first.env["LANG"].as_str()),
        (Some("C:\\a"), "C")
    );
}

/// Says each word back, two bytes at a time, until it hears "bye".
#[derive(Default)]
struct Echo {
    is_over: bool,
}

impl Talks for Echo {
    fn hears(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        self.is_over = bytes.ends_with(b"bye");
        bytes.chunks(2).map(<[u8]>::to_vec).collect()
    }

    fn ended(&self) -> Option<(Vec<u8>, i64)> {
        self.is_over.then(|| (b"gone".to_vec(), 3))
    }
}

#[test]
fn a_program_answers_what_is_said_to_it_while_it_runs() {
    let makes = |around: &Around| {
        let begins = |_: &Started| Box::new(Echo::default()) as Box<dyn Talks>;
        around.programs.borrow_mut().add_live("echo", begins);
    };
    let (end, window) = runs(&json!([{ "run": ["echo"] }]), &[], makes, |_| async move {
        let words = programs::Words::new();
        let mut echo = program("echo", ["-v"]).hears(&words).start().await?;
        // What is said at once goes together.
        words.say(b"on");
        words.say(b"e");
        let first = (echo.part().await?, echo.part().await?);
        assert_eq!(first, (Some(b"on".to_vec()), Some(b"e".to_vec())));
        // Nobody says anything, and the plugin goes on meanwhile.
        let late = async {
            for _ in 0..50 {
                pause().await;
            }
            words.say(b"two");
        };
        assert_eq!(both(echo.part(), late).await.0, Ok(Some(b"tw".to_vec())));
        assert_eq!(echo.part().await?, Some(b"o".to_vec()));
        words.end();
        words.say(b"nobody hears that");
        assert_eq!(echo.part().await?, None);

        // One that ends by itself says why, and nothing more is said to it.
        let words = programs::Words::new();
        let mut echo = program("echo", [""; 0]).hears(&words).start().await?;
        words.say(b"bye");
        assert_eq!(echo.part().await?, Some(b"by".to_vec()));
        assert_eq!(echo.part().await?, Some(b"e".to_vec()));
        let Err(Fault::Exited(exited)) = echo.part().await else {
            panic!("it ended well");
        };
        assert_eq!((exited.code, exited.errors.as_str()), (3, "gone"));

        // One that nobody has any more is ended.
        let words = programs::Words::new();
        drop(program("echo", [""; 0]).hears(&words).start().await?);
        words.say(b"x");
        Ok(())
    });
    assert_eq!(end, Ok(()));
    let asked = window.glint.asked.borrow();
    let writes = asked.iter().filter(|(method, _)| method == "run.write").count();
    assert_eq!((writes, window.around.programs.borrow().running()), (3, 0));
}

#[test]
fn another_computer_is_asked_when_the_plugin_may_reach_it() {
    let makes = |around: &Around| {
        let mut others = around.others.borrow_mut();
        others.devices.push("192.168.1.7".into());
        others.answer(|asked| {
            let is_there = asked.url.ends_with("/there");
            Ok(Replied {
                status: if is_there { 200 } else { 404 },
                headers: ["X-Kind", "x-kind"]
                    .map(|name| (name.into(), asked.method.clone()))
                    .into(),
                body: if is_there {
                    asked.body.clone()
                } else {
                    vec![b'0'; 3 << 20]
                },
            })
        });
    };
    let may = json!([{ "reach": "example.com" }, { "reach": "added" }, { "reach": "nearby" }]);
    let (end, _) = runs(&may, &[], makes, |_| async move {
        let body = b"{\"sent\": true}".to_vec();
        let answer = request("PUT", "https://example.com/there")
            .header("A", "b")
            .sends(body)
            .send()
            .await?;
        assert!(answer.is_ok() && answer.header("X-kind").as_deref() == Some("PUT, PUT"));
        assert_eq!(answer.json().await?, json!({ "sent": true }));
        let other = request("GET", "https://example.com/gone").send().await?;
        assert_eq!((other.is_ok(), other.status), (false, 404));
        assert_eq!(other.bytes().await?.len(), 3 << 20);

        let server = "http://nas.local:9000";
        let refused = request("GET", format!("{server}/there")).send().await;
        assert!(matches!(refused, Err(Fault::Refused(_))), "{refused:?}");
        assert!(servers::add(server).await?);
        assert!(request("GET", format!("{server}/there")).send().await?.is_ok());
        assert_eq!(servers::all().await?, [server]);
        servers::forget(server).await?;
        assert_eq!(servers::all().await?, [""; 0]);
        assert_eq!(net::nearby(80).await?, ["192.168.1.7"]);
        Ok(())
    });
    assert_eq!(end, Ok(()));
}

#[test]
fn a_file_goes_to_another_computer_and_tells_how_far_it_is() {
    let makes = |around: &Around| {
        let big = File::of_bytes(vec![7; 2 * PIECE + 9]);
        around.files.borrow_mut().add("C:\\a\\big.bin", big);
        around.others.borrow_mut().answer(|asked| {
            let status = if asked.body.len() == 2 * PIECE + 9 { 201 } else { 400 };
            Ok(Replied {
                status,
                ..Replied::default()
            })
        });
    };
    let may = json!([{ "reach": "example.com" }, { "read": "chosen" }]);
    let (end, _) = runs(&may, &["C:\\a\\big.bin"], makes, |call| async move {
        let big = call.item()?;
        let gone = Rc::new(RefCell::new(Vec::new()));
        let hears = Rc::clone(&gone);
        let put = request("PUT", "https://example.com/big.bin").sends_file_by(big.pieces(0), big.size, move |count| {
            hears.borrow_mut().push(count);
            async { Ok(()) }
        });
        assert_eq!(put.send().await?.status, 201);
        assert_eq!(*gone.borrow(), [PIECE, PIECE, 9]);
        // Whoever hears of it can end it.
        let put = request("PUT", "https://example.com/big.bin")
            .sends_file_by(big.pieces(0), big.size, |_| async { Err(Fault::said("no more")) });
        assert_eq!(put.send().await.err(), Some(Fault::said("no more")));
        Ok(())
    });
    assert_eq!(end, Ok(()));
}

#[test]
fn what_is_kept_is_there_again_and_secrets_are_kept_by_themselves() {
    let (end, window) = runs(
        &json!([]),
        &[],
        |_| {},
        |_| async move {
            assert_eq!(store::get("a").await?, Json::Null);
            store::set("a", &json!({ "b": 1 })).await?;
            secret::set("key", Some("word")).await?;
            secret::set("gone", Some("word")).await?;
            secret::set("gone", None).await?;
            Ok((
                store::get("a").await?,
                secret::get("key").await?,
                secret::get("gone").await?,
            ))
        },
    );
    assert_eq!(end, Ok((json!({ "b": 1 }), Some("word".into()), None)));
    assert_eq!(window.kept("a"), json!({ "b": 1 }));
    assert!(window.kept("key").is_null());
}

#[test]
fn news_that_come_many_at_a_time_draw_a_page_only_once_in_a_while() {
    // In a test that sees each state of a page, all of them do.
    for (is_quick, gold) in [(false, [true, false, false, true, false, false]), (true, [true; 6])] {
        let drawn = Rc::new(RefCell::new(Vec::new()));
        let noted = Rc::clone(&drawn);
        let plugin = Plugin::default().place("news", move |stay| {
            let noted = Rc::clone(&noted);
            async move {
                stay.show(Rc::new(|| ui::page("News", Vec::new())))?;
                for _ in 0..6 {
                    noted.borrow_mut().push(stay.renew_once_in(500.0)?);
                    sleep(200.0).await;
                }
                Ok(None)
            }
        });
        let times = if is_quick { Times::at_once() } else { Times::default() };
        let glint = Glint::start_with(plugin, times, json!({}));
        glint.begin("place", json!({ "name": "news" }));
        glint.pass(1_200.0);
        assert_eq!(*drawn.borrow(), gold);
    }
}

#[test]
fn a_plan_is_done_as_far_as_the_person_agrees() {
    let makes = |around: &Around| {
        for path in ["C:\\a\\1.txt", "C:\\a\\2.txt", "C:\\a\\3.txt"] {
            around.files.borrow_mut().add(path, path);
        }
        *around.agrees.borrow_mut() = Some(vec![0, 2]);
    };
    let may = json!([{ "read": "chosen" }, { "plan": true }]);
    let (end, window) = runs(&may, &["C:\\a"], makes, |_| async move {
        let path = |name: &str| format!("C:\\a\\{name}.txt");
        let steps = [
            Step::Rename {
                from: path("1"),
                to: "one.txt".into(),
            },
            Step::Recycle(path("2")),
            Step::Move {
                from: path("3"),
                to: "C:\\a\\new".into(),
            },
        ];
        plan("Tidy up", &steps).await
    });
    assert_eq!(end, Ok(vec![0, 2]));
    let files = window.around.files.borrow();
    assert!(
        ["C:\\a\\one.txt", "C:\\a\\2.txt", "C:\\a\\new\\3.txt"]
            .iter()
            .all(|path| files.has(path))
    );
    assert!(!files.has("C:\\a\\1.txt"));
}

#[test]
fn a_list_gets_values_marks_and_pictures_and_a_fault_in_one_leaves_the_others() {
    let fails = || Fault::broken("a fault in the plugin");
    let plugin = Plugin::default()
        .column("name", |item| async move { Ok(Cell::from(item.stem())) })
        .column("size", move |item| async move {
            if item.size > 2.0 {
                Err(fails())
            } else {
                Ok(Cell::size(item.size))
            }
        })
        .marks("marks", |folder| async move {
            let items = folder.list().await?;
            let marks = items
                .into_iter()
                .map(|item| (item.name, Mark::new("new").tone("good").tip("It is new")));
            Ok(marks.collect())
        })
        .thumbnail("picture", |item, size| async move {
            Ok((item.size > 2.0).then(|| Picture::of_bytes(vec![1; usize::try_from(size).unwrap_or(0)])))
        })
        .search("find", |text| async move {
            let shows = |_| async { Ok(ui::view(|| ui::page("Found", Vec::new()))) };
            Ok(vec![
                Found::at("C:\\a\\1.txt", &text).detail("here"),
                Found::that("Look", shows),
            ])
        });
    let window = Window::open(plugin, &json!([{ "read": "shown" }]), json!({}));
    for (path, text) in [
        ("C:\\a\\1.txt", "1"),
        ("C:\\a\\long.txt", "1234"),
        ("C:\\a\\2.txt", "12"),
    ] {
        window.around.files.borrow_mut().add(path, text);
    }
    let paths = ["C:\\a\\1.txt", "C:\\a\\long.txt", "C:\\a\\2.txt"];
    let columns = json!(window.columns(&["size", "name"], &paths));
    assert_eq!(
        columns,
        json!([[{ "size": 1 }, "1"], [null, "long"], [{ "size": 2 }, "2"]])
    );
    assert_eq!(window.glint.logged.borrow().len(), 1);

    let marks = window.marks("marks", "C:\\a").expect("marks");
    assert_eq!(
        marks["1.txt"],
        json!({ "text": "new", "tone": "good", "tip": "It is new" })
    );
    assert_eq!(marks.len(), 3);
    assert_eq!(window.thumbnail("picture", "C:\\a\\1.txt"), Ok(None));
    let picture = window.thumbnail("picture", "C:\\a\\long.txt").expect("no fault");
    assert_eq!(picture.map(|(_, bytes)| bytes.len()), Some(256));

    let (search, found) = window.search("find", "word").expect("no fault");
    assert_eq!(
        found[0],
        json!({ "title": "word", "detail": "here", "open": "C:\\a\\1.txt" })
    );
    assert_eq!(found[1]["runs"], true);
    assert_eq!(window.choose(search, 1).title(), "Found");
}
