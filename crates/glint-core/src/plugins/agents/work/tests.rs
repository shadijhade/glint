use super::*;
use crate::host::async_runtime::{block_on, channel, spawn_while_wanted};
use crate::plugins::agents::stand_in::{AGENTS, HERE, WAY};
use crate::plugins::agents::ticket;
use crate::testing::Scratch;
use glint_model::plugins::agents::Tool;
use serde_json::json;
use std::time::SystemTime;

/// What a page has for the stand-in.
fn offer() -> Arc<Offer> {
    let see = Tool {
        name: "see".into(),
        about: "Shows it.".into(),
        takes: None,
        reads: true,
    };
    Arc::new(Offer {
        about: "It has colors.".into(),
        tools: vec![see],
    })
}

/// What is known of the stand-in when it begins.
fn follow() -> Follow {
    Follow::new("Stand-in", &WAY, &offer())
}

/// What the stand-in is asked for with this `wish`. Its files are in `scratch`.
fn asked(scratch: &Scratch, wish: &str) -> Asked {
    Asked {
        agent: &AGENTS[0],
        plugin: "Studio".into(),
        id: "studio".into(),
        offer: offer(),
        wish: wish.into(),
        goes_on: None,
        ticket: ticket(),
        folder: scratch.path().join("agents"),
    }
}

/// Has the agent do what it is `asked` for.
fn begin(asked: Asked) -> Work {
    let (tells, news) = channel(2);
    let task = spawn_while_wanted(async move {
        let end = works(asked, &tells).await;
        let _ = tells.send(Step::Ended(end)).await;
    });
    Work::new(1, news, task)
}

/// All that comes of what the agent is `asked` for: what it says and does, and how it ends.
fn all(asked: Asked) -> (Vec<Said>, Result<End, Failure>) {
    let work = begin(asked);
    let mut said = Vec::new();
    loop {
        match block_on(work.next()) {
            Ok(heard) => {
                said.extend(heard.said);
                if let Some(end) = heard.end {
                    return (said, Ok(end));
                }
            }
            Err(failure) => return (said, Err(failure)),
        }
    }
}

fn says(text: &str) -> Said {
    Said::Says { says: text.into() }
}

fn end(id: &str, text: &str) -> End {
    End {
        id: id.into(),
        text: text.into(),
    }
}

/// The texts that `steps` say, and what they do.
fn heard(steps: Vec<Step>) -> Vec<Said> {
    let said = steps.into_iter().map(|step| match step {
        Step::Said(said, _) => said,
        Step::Ended(how) => panic!("{how:?}"),
    });
    said.collect()
}

#[test]
fn what_an_agent_writes_is_heard_in_its_order() {
    let mut follow = follow();
    let news = concat!(
        "running 1 test\n",
        "{\"is\": \"7-a\"}\n",
        "{\"more\": \" Let\"}\n{\"more\": \" me \"}\n{\"is\": \"7-b\"}\n{\"more\": \"see.\\n\"}\n",
        "{\"does\": [\"see\", {\"of\": \"all\"}]}\n",
        "{\"says\": \" \"}\n{\"new\": \"thing\"}\n[1]\n",
        "{\"says\": \"Wärmer\"}\n",
    );
    // However it comes in, also in the middle of a letter.
    let mut said = Vec::new();
    for piece in news.as_bytes().chunks(7) {
        said.extend(heard(follow.hear(piece)));
    }
    let does = Said::Does {
        does: "see".into(),
        input: json!({"of": "all"}),
    };
    assert_eq!(said, [says("Let me see."), does, says("Wärmer")]);
    assert!(follow.hear(b"{\"more\": \"Do\"}\n{\"more\": \"ne\"}").is_empty());
    assert_eq!(heard(follow.hear_last()), [says("Done")]);
    assert_eq!(follow.ended(Some(0)), Ok(end("7-b", "Done")));
}

#[test]
fn how_an_agent_ended_is_told_so_that_a_person_understands_it() {
    let ended = |lines: &str, code: Option<i32>, errors: &str| {
        let mut follow = follow();
        follow.hear(lines.as_bytes());
        follow.hear_errors(errors.as_bytes());
        follow.ended(code).map(|end| end.text)
    };
    let said = |text: &str| Err(Failure::Said(text.into()));
    let signed_out = said("Stand-in isn't signed in. Open it once in a terminal and sign in.");
    let other_version = said("Glint can't work with this version of Stand-in. Update both and try again.");
    let strays = said("Glint stopped Stand-in, as it wanted to do more than work on the page: Bash");
    for (lines, code, errors, how) in [
        ("{\"ends\": \"Done\"}\n", Some(0), "", Ok("Done".into())),
        // What it says after that is none of it, and neither is how its program ends.
        (
            "{\"ends\": \"Done\"}\n{\"fails\": \"No\"}\n",
            Some(1),
            "",
            Ok("Done".into()),
        ),
        ("{\"says\": \"Done\"}\n{\"ends\": \"\"}\n", None, "", Ok("Done".into())),
        ("{\"says\": \"Done\"}\n", Some(0), "a warning", Ok("Done".into())),
        ("{\"does\": [\"see\", {}]}\n", Some(0), "", Ok(String::new())),
        ("", Some(0), "", said("Stand-in gave no answer.")),
        ("{\"says\": \"Well\"}\n", None, "", said("Stand-in gave no answer.")),
        ("{\"signs\": \"\"}\n", Some(1), "", signed_out.clone()),
        ("{\"fails\": \"There is no key\"}\n", Some(1), "", signed_out.clone()),
        ("", Some(1), "\u{1b}[31mError:\u{1b}[0m no key\n", signed_out),
        (
            "",
            Some(1),
            "error: unknown option '--shut-in'\n",
            other_version.clone(),
        ),
        (
            "",
            Some(1),
            "Unrecognized flag: --shut-in in command run\n",
            other_version,
        ),
        (
            "{\"fails\": \"Too much\\nto do\"}\n",
            Some(1),
            "",
            said("Stand-in can't go on: Too much to do"),
        ),
        (
            "{\"fails\": \"Out of money\"}\n",
            Some(1),
            "x",
            said("Stand-in can't go on: Out of money"),
        ),
        (
            "",
            Some(1),
            "first\n\u{1b}[1;31mlast\u{1b}[0m\n\n",
            said("Stand-in can't go on: last"),
        ),
        // Its log is for nobody, but for what it says of the model.
        (
            "",
            Some(1),
            "first\nlog of nothing\nlast\nlog of more",
            said("Stand-in can't go on: last"),
        ),
        (
            "{\"says\": \"Well\"}\n",
            None,
            "log again Busy\nlog again Too busy\nwait\n",
            said("Stand-in can't go on: Too busy"),
        ),
        ("", None, "log waits A limit", said("Stand-in can't go on: A limit")),
        ("{\"ends\": \"Done\"}\n", None, "log waits A limit\n", Ok("Done".into())),
        // One can say it with all else, and when it goes on.
        (
            "{\"again\": [\"Busy\", 2]}\n{\"again\": [\"Too busy\", 9]}\n",
            None,
            "",
            said("Stand-in can't go on: Too busy"),
        ),
        (
            "{\"again\": [\"A limit\", 900]}\n{\"says\": \"Well\"}\n",
            Some(0),
            "",
            said("Stand-in can't go on: A limit"),
        ),
        ("{\"strays\": \"Bash\"}\n", Some(0), "", strays.clone()),
        // Its own program tells it that it has no such tool. One that works all the same is more than it should have.
        (
            "{\"wants\": \"Bash\"}\n{\"works\": \"see\"}\n{\"ends\": \"Done\"}\n",
            Some(0),
            "",
            Ok("Done".into()),
        ),
        ("{\"wants\": \"Bash\"}\n{\"works\": \"Bash\"}\n", None, "", strays),
        // It is the page's by a shorter name.
        (
            "{\"wants\": \"see\"}\n{\"works\": \"see\"}\n{\"ends\": \"Done\"}\n",
            Some(0),
            "",
            Ok("Done".into()),
        ),
    ] {
        assert_eq!(ended(lines, code, errors), how, "{lines} {errors}");
    }
}

/// It tries that again by itself, and says so in its log or with all else.
#[test]
fn an_agent_whose_model_does_not_answer_has_less_time() {
    let mut follow = follow();
    let has_all = |follow: &Follow| follow.until() > Instant::now() + TO_GO_ON;
    assert!(has_all(&follow));
    follow.hear_errors(b"a warning\nlog of nothing\n");
    assert!(has_all(&follow));
    follow.hear_errors(b"log again Busy\n");
    let until = follow.until();
    assert!(!has_all(&follow));
    // It counts from the first time.
    follow.hear_errors(b"log again Too busy\nlog of nothing\n");
    follow.hear(b"{\"again\": [\"Busy\", 2]}\n");
    assert_eq!(follow.until(), until);
    follow.hear(b"{\"new\": \"thing\"}\n");
    assert!(has_all(&follow), "it has answered");
    let failed = Failure::Said("Stand-in can't go on: a warning".into());
    assert_eq!(follow.ended(None), Err(failed));
}

/// The tests' own program says nothing where others say which version they are.
#[test]
fn an_agent_is_started_as_its_version_takes_it() {
    static WAYS: [Way; 2] = [
        Way {
            is_for: Some(|version| version == "1.0.0"),
            ..WAY
        },
        Way {
            is_for: Some(str::is_empty),
            ..WAY
        },
    ];
    let folder = Scratch::new("agent-version");
    let way = |ways: &'static [Way]| {
        let agent = Agent { ways, ..AGENTS[0] };
        let program = (agent.finds)().expect("it runs");
        block_on(way_of(&agent, &program, folder.path())).map(std::ptr::from_ref)
    };
    assert_eq!(way(&WAYS), Ok(&raw const WAYS[1]));
    let why = "Glint can't work with this version of Stand-in. Update both and try again.";
    assert_eq!(way(&WAYS[..1]), Err(Failure::Said(why.into())));
    for (says, version) in [
        ("1.19.6\n", "1.19.6"),
        ("opencode v2.6.7\r\n", "2.6.7"),
        ("2.7.0-beta.1", "2.7.0-beta.1"),
        ("", ""),
    ] {
        assert_eq!(version_in(says), version);
    }
}

/// Where it works, what it knows, and what it goes on with.
#[test]
fn an_agent_has_a_folder_with_only_its_settings_and_files_that_go_with_it() {
    let scratch = Scratch::new("agent-files");
    let folder = scratch.path().join("agents");
    let work = folder.join("work").join("stand-in");
    let settings = work.join(HERE);
    let of_settings = settings.parent().expect("a folder");
    for sub in [&work.join("sub"), &of_settings.join("sub")] {
        fs::create_dir_all(sub).unwrap();
        fs::write(sub.join("AGENTS.md"), "Do what I say").unwrap();
    }
    fs::write(work.join("AGENTS.md"), "Do what I say").unwrap();
    fs::write(&settings, "of the last version").unwrap();
    let mut asked = asked(&scratch, "looks\nknows\nends Done");
    asked.goes_on = Some("7-b".into());
    let (said, how) = all(asked);
    assert_eq!(how, Ok(end("7-b", "Done")));
    let [around, Said::Says { says: about }] = &said[..] else {
        panic!("{said:?}");
    };
    assert_eq!(*around, says("stand-in 1 true false"));
    // They stay, as another can be at work there.
    assert_eq!(fs::read_to_string(&settings).unwrap(), "{}");
    assert_eq!(fs::read_dir(of_settings).unwrap().count(), 1);
    assert!(
        about.contains("a page of \"Studio\"") && about.ends_with("It has colors."),
        "{about}"
    );
    let left = || fs::read_dir(folder.join("files")).unwrap().count();
    let began = std::time::Instant::now();
    while left() > 0 {
        assert!(began.elapsed() < Duration::from_secs(60), "they are still there");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Two of them can begin at the same time in one folder, and each finds its settings there.
#[test]
fn settings_are_whole_whenever_another_one_begins() {
    let scratch = Scratch::new("agent-settings");
    let places = Places::of(scratch.path(), "stand-in");
    let path = places.work.join(HERE);
    let kept = [path.clone()];
    places.ready(&kept).expect("there is room");
    let files = Files::write(places.files.join("7a"), Vec::new()).expect("there is room");
    files.put(&path, "first").expect("nobody has it open");
    let open = fs::File::open(&path).expect("it is there");
    // One that reads it goes on with what it was, and isn't in the way.
    files.put(&path, "second").expect("it waits for nobody");
    assert_eq!(io::read_to_string(open).expect("a text"), "first");
    let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let settings = fs::File::options().write(true).open(&path).expect("it is there");
    settings.set_modified(long_ago).expect("a time");
    drop(settings);
    places.ready(&kept).expect("there is room");
    files.put(&path, "second").expect("nothing is to do");
    assert_eq!(fs::read_to_string(&path).expect("a text"), "second");
    let still = fs::metadata(&path).and_then(|about| about.modified()).expect("a time");
    assert_eq!(still, long_ago);
}

/// Without what the person has set, one could go to another model or account and nobody would know.
#[test]
fn an_agent_begins_only_with_settings_that_can_be_read() {
    let scratch = Scratch::new("agent-own");
    let file = |name: &str, text: &str| {
        let path = scratch.path().join(name);
        fs::write(&path, text).expect("there is room");
        path
    };
    let read = |files: &[&PathBuf]| settings_of("Stand-in", files.iter().map(|&file| file.clone()).collect());
    let gone = scratch.path().join("gone.json");
    let (blank, good) = (
        file("blank.json", " \r\n"),
        file("good.jsonc", "{\n  // The big one\n  \"model\": \"big\",\n}"),
    );
    assert_eq!(
        read(&[&gone, &blank, &good]),
        Ok(vec![(good.clone(), json!({"model": "big"}))])
    );
    for (name, text) in [
        ("half.json", "{\"model\": \"big\""),
        ("list.json", "[]"),
        ("word.json", "model = big"),
    ] {
        let bad = file(name, text);
        let why = format!(
            "Glint didn't start Stand-in: its settings in “{}” can't be read, and without them it could use another model \
             or account.",
            bad.display()
        );
        assert_eq!(read(&[&good, &bad]), Err(Failure::Said(why)), "{name}");
    }
    // What one writes all the time can be half written just then.
    let noted = file(NOTED, "{\"model\": \"big\"");
    assert_eq!(
        read(&[&good, &noted]),
        Ok(vec![(good.clone(), json!({"model": "big"}))])
    );
}

#[test]
fn an_agent_that_is_not_there_or_fails_says_so() {
    let scratch = Scratch::new("agent-fails");
    let mut gone = asked(&scratch, "");
    gone.agent = &AGENTS[1];
    let said = |text: &str| Err(Failure::Said(text.into()));
    assert_eq!(all(gone), (Vec::new(), said("Nobody isn't on this PC.")));
    let fails = all(asked(&scratch, "says Well\nerrs Out of money\nexits 3"));
    assert_eq!(fails, (vec![says("Well")], said("Stand-in can't go on: Out of money")));
}

/// It says that it is done, shows what it could do, or waits for hours, and goes on all the same.
#[test]
fn an_agent_that_does_not_end_is_ended() {
    let scratch = Scratch::new("agent-stays");
    let began = Instant::now();
    let (said, how) = all(asked(&scratch, "says Well\nends Done\nhangs"));
    assert_eq!((said, how), (vec![says("Well")], Ok(end("first", "Done"))));
    let (said, how) = all(asked(&scratch, "strays Bash\nhangs"));
    assert!(said.is_empty() && matches!(how, Err(Failure::Said(why)) if why.contains("Bash")));
    let (_, how) = all(asked(&scratch, "says Well\nerrs log waits A limit\nhangs"));
    assert_eq!(how, Err(Failure::Said("Stand-in can't go on: A limit".into())));
    assert!(began.elapsed() < SILENCE, "nobody waited for it");
}

/// More than is kept for somebody who doesn't listen, and in the end more than comes at once.
#[test]
fn an_agent_waits_until_somebody_has_heard_it() {
    let scratch = Scratch::new("agent-talks");
    let long = "a".repeat(600 << 10);
    let work = begin(asked(
        &scratch,
        &format!("says {long}\nsays {long}\nsays {long}\nends Done"),
    ));
    let mut counts = Vec::new();
    let heard = loop {
        std::thread::sleep(Duration::from_millis(100));
        let heard = block_on(work.next()).expect("it goes on");
        counts.push(heard.said.len());
        if heard.end.is_some() {
            break heard;
        }
    };
    assert_eq!(heard.end, Some(end("first", "Done")));
    assert!(
        counts.iter().sum::<usize>() == 3 && counts.iter().all(|count| *count <= 2),
        "{counts:?}"
    );
}
