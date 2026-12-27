use super::elevated::install_args;
use super::pool::{POOL, pool_put};
use super::watched::TEST_LIMIT;
use super::*;
use crate::pipe::PipeIo;
use crate::proto::SearchRequest;
use std::time::{Duration, Instant};

#[test]
fn names_the_store_package_only_for_the_stores_copy() {
    assert_eq!(
        install_args("S-1-5-21-1-2-3-1001", TurnedOnBy::Installed),
        OsString::from("install --allow-sid S-1-5-21-1-2-3-1001")
    );
    assert_eq!(
        install_args("S-1-5-21-1-2-3-1001", TurnedOnBy::Store("Glint.Test_4cqh9yg7jc6m4")),
        OsString::from(r#"install --allow-sid S-1-5-21-1-2-3-1001 --package "Glint.Test_4cqh9yg7jc6m4""#)
    );
}

fn served(tag: &str) -> (String, crate::pipe::Server) {
    use crate::tree::{ROOT, RecordState, make_ref};
    let mut tree = crate::tree::Tree::default();
    tree.set_record(
        ROOT,
        &RecordState {
            seq: 5,
            dir: true,
            ..Default::default()
        },
    );
    tree.set_record(
        20,
        &RecordState {
            seq: 1,
            dir: true,
            names: vec![(make_ref(ROOT, 5), "Users".into())],
            ..Default::default()
        },
    );
    let name = format!(r"\\.\pipe\glint-index-test-client-{tag}-{}", std::process::id());
    let me = win::current_user_sid().unwrap();
    let dacl = format!("{}(A;;GA;;;{me})", crate::pipe::sddl(&[]));
    let engine = crate::engine::Engine::with_tree('T', tree);
    (name.clone(), crate::pipe::serve_on(&name, engine, &dacl, None).unwrap())
}

#[test]
fn marks_over_a_real_pipe_answer_counts_that_decode() {
    let (name, server) = served("marks");
    let pipe = connect_to(&name, &|_: &str| true).unwrap();
    assert!(marks_on(&pipe, false, &["node_modules".to_string()]).is_ok());
    server.stop();
}

#[test]
fn marks_in_over_a_real_pipe_answers_or_says_why_never_unexpected() {
    let (name, server) = served("marks-in");
    for path in [r"T:\Users", r"T:\Nowhere"] {
        let said = marks_in_on(&connect_to(&name, &|_: &str| true).unwrap(), path);
        assert!(matches!(said, Ok(_) | Err(Error::Service(_))), "{said:?}");
    }
    server.stop();
}

#[test]
fn marks_against_a_pipe_nobody_serves_is_the_error_connecting_gives() {
    let name = format!(r"\\.\pipe\glint-index-test-client-nobody-{}", std::process::id());
    assert!(matches!(connect_to(&name, &|_: &str| true), Err(Error::NotRunning)));
}

/// A connection to a pipe the test serves by hand: the app's end, and the service's.
fn by_hand(tag: &str) -> (Handle, Handle) {
    let name = format!(r"\\.\pipe\glint-index-test-client-{tag}-{}", std::process::id());
    let service = win::TestPipe::create(&name).unwrap();
    let app = connect_to(&name, &|_: &str| true).unwrap();
    (app, service.accept().unwrap())
}

/// Runs `ask` on a thread of its own whose exchanges give up after `limit`: what it returned, and how long it took.
fn asking<T: Send + 'static>(
    limit: Duration,
    ask: impl FnOnce() -> T + Send + 'static,
) -> std::thread::JoinHandle<(T, Duration)> {
    std::thread::spawn(move || {
        TEST_LIMIT.set(Some(limit));
        let started = Instant::now();
        (ask(), started.elapsed())
    })
}

/// The request the app sent, read on the service's end.
fn request_on(service: &Handle) -> Request {
    proto::read_request(&mut PipeIo(service)).unwrap()
}

/// Given up on by the watchdog: its own `TimedOut`, which carries no OS error (a cancelled call's does).
fn timed_out<T>(said: &Result<T, Error>) -> bool {
    matches!(said, Err(Error::Io(e)) if e.kind() == io::ErrorKind::TimedOut && e.raw_os_error().is_none())
}

fn search_request() -> SearchRequest {
    SearchRequest {
        query: "pdf".into(),
        roots: vec![r"T:\".into()],
        hidden: false,
        exclude: vec![],
        max_results: None,
        matching: proto::SearchMatching::default(),
        answer: proto::SearchAnswer::default(),
    }
}

/// A service that takes a request and never answers: the call gives up at the limit, and its connection is
/// neither asked again on a new one nor kept for the next call.
#[test]
fn a_service_that_never_answers_is_given_up_on_and_its_connection_dropped() {
    let (app, service) = by_hand("silent");
    let pooled = app.raw();
    pool_put(app);
    let limit = Duration::from_millis(300);
    let asked = asking(limit, || call_pooled(status_ref));
    assert_eq!(request_on(&service), Request::Status);
    let (said, took) = asked.join().unwrap();
    assert!(timed_out(&said), "{said:?}");
    assert!(took >= limit && took < limit + Duration::from_secs(2), "{took:?}");
    let pool = POOL.lock().unwrap();
    assert!(
        pool.iter().all(|entry| entry.pipe.raw() != pooled),
        "kept for the next call"
    );
}

/// A service that stops reading the update's executable halfway: the hand-off gives up too.
#[test]
fn an_update_the_service_stops_reading_is_given_up_on() {
    let (app, service) = by_hand("deaf");
    let limit = Duration::from_millis(300);
    let asked = asking(limit, move || update_on(app, &vec![b'M'; 4 << 20], "c2ln"));
    assert!(matches!(request_on(&service), Request::Update { size, .. } if size == 4 << 20));
    let (said, took) = asked.join().unwrap();
    assert!(timed_out(&said), "{said:?}");
    assert!(took < limit + Duration::from_secs(2), "{took:?}");
}

/// A service that refuses the update and closes after saying why, before it reads the executable: the
/// client reads the answer instead of taking the hung-up write for a service from before.
#[test]
fn an_update_refused_before_reading_the_executable_reports_why() {
    let (app, service) = by_hand("refuse");
    let asked = asking(Duration::from_secs(30), move || {
        update_on(app, &vec![b'M'; 4 << 20], "c2ln")
    });
    assert!(matches!(request_on(&service), Request::Update { size, .. } if size == 4 << 20));
    proto::write_message(
        &mut PipeIo(&service),
        &Message::Error {
            message: "an executable of 4194304 bytes isn't the service".into(),
        },
    )
    .unwrap();
    drop(service);
    let (said, _) = asked.join().unwrap();
    assert!(
        matches!(&said, Err(Error::Service(message)) if message.contains("isn't the service")),
        "{said:?}"
    );
}

/// An answer that keeps coming, a frame at a time, for longer than the limit in all: never cut off.
#[test]
fn a_streamed_answer_that_keeps_coming_is_not_cut_off() {
    let (app, service) = by_hand("stream");
    let limit = Duration::from_secs(1);
    let asked = asking(limit, move || {
        let mut hits = 0;
        let said = search_on(app, &search_request(), |event| {
            if let Event::Hits(batch) = event {
                hits += batch.len();
            }
            true
        });
        said.map(|()| hits)
    });
    assert!(matches!(request_on(&service), Request::Search { .. }));
    let mut io = PipeIo(&service);
    let plan = Message::Plan {
        indexed: vec![r"T:\".into()],
        skipped: vec![],
    };
    proto::write_message(&mut io, &plan).unwrap();
    let hit = Hit {
        path: r"T:\report.pdf".into(),
        dir: false,
        size: 1000,
        modified: 0,
        attrs: 0x20,
        by: 0,
    };
    let mut batch = Vec::new();
    proto::encode_hit(&mut batch, &hit);
    for _ in 0..16 {
        std::thread::sleep(limit / 8);
        proto::write_frame(&mut io, FRAME_HITS, &batch).unwrap();
    }
    let done = Message::Done {
        count: 16,
        limited: false,
        elapsed: 1.0,
        fuzzy: false,
    };
    proto::write_message(&mut io, &done).unwrap();
    let (said, took) = asked.join().unwrap();
    assert_eq!(said.unwrap(), 16);
    assert!(took > limit, "{took:?}");
}

/// `Cancel` ends a search the service hasn't answered at once, and not as an error; a search nobody cancels gives
/// up at the limit, as one.
#[test]
fn cancel_ends_a_search_without_an_error_and_a_stall_with_one() {
    let (app, service) = by_hand("cancelled");
    let cancel = std::sync::Arc::new(Cancel::default());
    let asked = {
        let cancel = cancel.clone();
        asking(STALL_LIMIT, move || {
            search_on_until(app, &search_request(), &cancel, |_| true)
        })
    };
    assert!(matches!(request_on(&service), Request::Search { .. }));
    // Cancelled only once it waits for the answer (before, it would end without reading at all), and then until
    // it has ended: a cancel that comes as the read is about to begin isn't caught (`Cancel::cancel`).
    let sent = Instant::now();
    let waiting = || cancel.0.lock().is_ok_and(|state| state.reader.is_some());
    while !waiting() && sent.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(waiting(), "the search never waited for its answer");
    while !asked.is_finished() && sent.elapsed() < Duration::from_secs(5) {
        cancel.cancel();
        std::thread::sleep(Duration::from_millis(50));
    }
    let (said, took) = asked.join().unwrap();
    assert!(said.is_ok(), "{said:?}");
    assert!(took < Duration::from_secs(5), "{took:?}");

    let (app, service) = by_hand("stalled");
    let limit = Duration::from_millis(300);
    let asked = asking(limit, move || {
        search_on_until(app, &search_request(), &Cancel::default(), |_| true)
    });
    assert!(matches!(request_on(&service), Request::Search { .. }));
    let (said, took) = asked.join().unwrap();
    assert!(timed_out(&said), "{said:?}");
    assert!(took >= limit, "{took:?}");
}

/// A frame whose length promises more than comes before the service hangs up fails as it always did: at once,
/// with `UnexpectedEof`.
#[test]
fn a_frame_cut_short_fails_as_before() {
    let (app, service) = by_hand("cut");
    let asked = asking(STALL_LIMIT, move || status_on(app));
    assert_eq!(request_on(&service), Request::Status);
    let mut io = PipeIo(&service);
    // A frame of 1000 bytes (and its kind), of which the kind and 10 bytes come.
    io.write_all(&1001u32.to_le_bytes()).unwrap();
    io.write_all(&[FRAME_JSON; 11]).unwrap();
    drop(service);
    let (said, took) = asked.join().unwrap();
    assert!(
        matches!(&said, Err(Error::Io(e)) if e.kind() == io::ErrorKind::UnexpectedEof),
        "{said:?}"
    );
    assert!(took < Duration::from_secs(5), "{took:?}");
}
