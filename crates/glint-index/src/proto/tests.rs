#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::*;

fn search_request() -> Request {
    Request::Search {
        search: SearchRequest {
            query: "*.pdf report".into(),
            roots: vec![r"C:\Users\me".into(), r"D:\".into()],
            hidden: false,
            exclude: vec!["node_modules".into()],
            max_results: Some(50_000),
            matching: SearchMatching::default(),
            answer: SearchAnswer::default(),
        },
        wtf8: false,
    }
}

#[test]
fn requests_round_trip() {
    let request = search_request();
    let mut wire = Vec::new();
    write_request(&mut wire, &request).unwrap();
    assert_eq!(read_request(&mut wire.as_slice()).unwrap(), request);
    assert!(
        serde_json::to_string(&Request::Status)
            .unwrap()
            .contains(r#""op":"status""#)
    );
    assert_eq!(serde_json::to_string(&Request::Claim).unwrap(), r#"{"op":"claim"}"#);
    let portable = Request::Portable {
        program: "E:Glint.exe".into(),
    };
    let json = r#"{"op":"portable","program":"E:Glint.exe"}"#;
    assert_eq!(serde_json::to_string(&portable).unwrap(), json);
    assert_eq!(serde_json::from_str::<Request>(json).unwrap(), portable);
    let update = Request::Update {
        signature: "c2ln".into(),
        size: 1_368_576,
    };
    assert_eq!(
        serde_json::to_string(&update).unwrap(),
        r#"{"op":"update","signature":"c2ln","size":1368576}"#
    );
    let mut wire = Vec::new();
    write_request(&mut wire, &update).unwrap();
    assert_eq!(read_request(&mut wire.as_slice()).unwrap(), update);
    assert_eq!(
        serde_json::to_string(&Message::Updating {
            version: "0.10.0".into()
        })
        .unwrap(),
        r#"{"type":"updating","version":"0.10.0"}"#
    );
}

/// The counts the sidebar asks for say what the search leaves out. A service of 0.23 or before read `{"op":"marks"}`
/// as a unit variant and counted every item; it still answers the request with the new fields, and one without them,
/// from an app of 0.23 or before, still counts hidden items.
#[test]
fn a_marks_request_says_hidden_and_exclusions_and_older_ends_read_it() {
    // The request as 0.23's service has it.
    #[derive(serde::Deserialize, Debug, PartialEq)]
    #[serde(tag = "op", rename_all = "camelCase")]
    enum Before {
        Tags,
        Marks,
        MarksIn { path: String },
    }
    let asked = Request::Marks {
        hidden: false,
        exclude: vec!["node_modules".into(), ".git".into()],
    };
    let json = serde_json::to_string(&asked).unwrap();
    assert_eq!(
        json,
        r#"{"op":"marks","hidden":false,"exclude":["node_modules",".git"]}"#
    );
    let mut wire = Vec::new();
    write_request(&mut wire, &asked).unwrap();
    assert_eq!(read_request(&mut wire.as_slice()).unwrap(), asked);
    assert_eq!(
        serde_json::from_str::<Request>(r#"{"op":"marks"}"#).unwrap(),
        Request::Marks {
            hidden: true,
            exclude: Vec::new()
        }
    );
    assert_eq!(serde_json::from_str::<Before>(&json).unwrap(), Before::Marks);
    let every = Request::Marks {
        hidden: true,
        exclude: Vec::new(),
    };
    assert_eq!(
        serde_json::to_string(&every).unwrap(),
        r#"{"op":"marks","hidden":true}"#
    );
    assert_eq!(
        serde_json::from_str::<Before>(&serde_json::to_string(&every).unwrap()).unwrap(),
        Before::Marks
    );
}

/// The request crosses the pipe between an app and a service of any two versions: its JSON is fixed.
#[test]
fn a_search_request_is_the_same_json_as_always() {
    let all = SearchRequest {
        query: "q".into(),
        roots: vec![r"C:\Users".into(), r"D:\".into()],
        hidden: true,
        exclude: vec!["x".into()],
        max_results: Some(5),
        matching: SearchMatching {
            fuzzy: true,
            rank: true,
        },
        answer: SearchAnswer {
            marks: true,
            count_only: true,
        },
    };
    let all_json = r#"{"query":"q","roots":["C:\\Users","D:\\"],"hidden":true,"exclude":["x"],"maxResults":5,"fuzzy":true,"rank":true,"marks":true,"countOnly":true}"#;
    assert_eq!(serde_json::to_string(&all).unwrap(), all_json);
    assert_eq!(serde_json::from_str::<SearchRequest>(all_json).unwrap(), all);
    let request = Request::Search {
        search: all.clone(),
        wtf8: false,
    };
    assert_eq!(
        serde_json::to_string(&request).unwrap(),
        format!(r#"{{"op":"search",{}"#, all_json.strip_prefix('{').unwrap())
    );

    let defaults = SearchRequest {
        query: String::new(),
        roots: Vec::new(),
        hidden: false,
        exclude: Vec::new(),
        max_results: None,
        matching: SearchMatching::default(),
        answer: SearchAnswer::default(),
    };
    let defaults_json = r#"{"query":"","roots":[],"hidden":false,"exclude":[],"maxResults":null}"#;
    assert_eq!(serde_json::to_string(&defaults).unwrap(), defaults_json);
    assert_eq!(serde_json::from_str::<SearchRequest>(defaults_json).unwrap(), defaults);
    let ranked = SearchRequest {
        matching: SearchMatching {
            rank: true,
            ..defaults.matching
        },
        ..defaults
    };
    assert_eq!(
        serde_json::to_string(&ranked).unwrap(),
        r#"{"query":"","roots":[],"hidden":false,"exclude":[],"maxResults":null,"rank":true}"#
    );
}

#[test]
fn new_search_options_are_left_out_for_older_services() {
    let request = search_request();
    // Without close matches asked for, a request is as a service from before them reads it; with
    // them, an older service reads it too (it ignores what it doesn't know).
    assert!(
        serde_json::to_string(&request)
            .unwrap()
            .ends_with(r#""maxResults":50000}"#)
    );
    let Request::Search { search, .. } = &request else {
        unreachable!()
    };
    let fuzzy = Request::Search {
        search: SearchRequest {
            matching: SearchMatching {
                fuzzy: true,
                ..search.matching
            },
            ..search.clone()
        },
        wtf8: false,
    };
    let ranked = Request::Search {
        search: SearchRequest {
            matching: SearchMatching {
                rank: true,
                ..search.matching
            },
            ..search.clone()
        },
        wtf8: false,
    };
    assert!(serde_json::to_string(&ranked).unwrap().contains(r#""rank":true"#));
    assert!(
        serde_json::to_string(&fuzzy)
            .unwrap()
            .ends_with(r#""maxResults":50000,"fuzzy":true}"#)
    );
    let newer = r#"{"op":"search","query":"a","roots":[],"hidden":false,"exclude":[],"maxResults":null,"fuzzy":true,"fromLater":1}"#;
    assert!(
        matches!(
            serde_json::from_str::<Request>(newer),
            Ok(Request::Search {
                search: SearchRequest {
                    matching: SearchMatching { fuzzy: true, .. },
                    ..
                },
                wtf8: false,
            })
        ),
        "what a service doesn't know is left"
    );
}

#[test]
fn hits_and_summaries_round_trip_in_frames() {
    assert_eq!(
        serde_json::from_str::<Message>(r#"{"type":"done","count":1,"limited":false,"elapsed":0.5}"#).unwrap(),
        Message::Done {
            count: 1,
            limited: false,
            elapsed: 0.5,
            fuzzy: false
        }
    );

    let hits = vec![
        Hit {
            path: r"C:\Users\me\été.pdf".into(),
            dir: false,
            size: 1 << 40,
            modified: 1_700_000_000_000,
            attrs: 0x20,
            by: 0,
        },
        Hit {
            path: r"D:\Reports".into(),
            dir: true,
            size: 0,
            modified: 0,
            attrs: 0x10,
            by: 0,
        },
    ];
    let mut payload = Vec::new();
    for h in &hits {
        encode_hit(&mut payload, h);
    }
    let mut wire = Vec::new();
    write_frame(&mut wire, FRAME_HITS, &payload).unwrap();
    write_message(
        &mut wire,
        &Message::Done {
            count: 2,
            limited: false,
            elapsed: 1.5,
            fuzzy: true,
        },
    )
    .unwrap();
    let mut reader = wire.as_slice();
    let (kind, payload) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
    assert_eq!((kind, decode_hits(&payload).unwrap()), (FRAME_HITS, hits));
    let (kind, json) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
    assert_eq!(kind, FRAME_JSON);
    assert_eq!(
        serde_json::from_slice::<Message>(&json).unwrap(),
        Message::Done {
            count: 2,
            limited: false,
            elapsed: 1.5,
            fuzzy: true
        }
    );
    assert!(read_frame(&mut reader, MAX_FRAME).unwrap().is_none());
    assert!(decode_hits(&payload[..10]).is_err());
}

/// A frame is read as it arrives: its length alone never gets it a buffer that size, one cut short is
/// `UnexpectedEof` as before, and one too long or without a kind is `InvalidData` before its payload is read.
#[test]
fn frames_are_read_as_they_arrive_and_refused_as_before() {
    /// Reads `bytes`, remembering the most it was asked for at once.
    struct Asked<'a> {
        bytes: &'a [u8],
        most: usize,
    }
    impl Read for Asked<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.most = self.most.max(buf.len());
            self.bytes.read(buf)
        }
    }
    let frame = |len: usize, payload: &[u8]| {
        let mut wire = u32::try_from(len).unwrap().to_le_bytes().to_vec();
        wire.push(FRAME_HITS);
        wire.extend_from_slice(payload);
        wire
    };
    // 64 MB promised, ten bytes sent.
    let wire = frame(MAX_FRAME, &[7; 10]);
    let mut cut = Asked { bytes: &wire, most: 0 };
    assert_eq!(
        read_frame(&mut cut, MAX_FRAME).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert!(cut.most <= PAYLOAD_STEP, "asked for {} bytes at once", cut.most);
    let mut longer = Asked {
        bytes: &frame(101, &[0; 100]),
        most: 0,
    };
    assert_eq!(
        read_frame(&mut longer, 100).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(longer.most, 5, "only the head was read");
    assert_eq!(
        read_frame(&mut [0u8, 0, 0, 0, FRAME_HITS].as_slice(), MAX_FRAME)
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    // Ending before a frame is the end; ending inside its head is a connection cut short.
    assert!(read_frame(&mut [0u8; 0].as_slice(), MAX_FRAME).unwrap().is_none());
    assert_eq!(
        read_frame(&mut [9u8, 0].as_slice(), MAX_FRAME).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    // Longer than a step: all of it, in a buffer its own size (doubling alone would end in one of 4 MiB).
    let big: Vec<u8> = (0..PAYLOAD_STEP * 5 / 2).map(|n| n.to_le_bytes()[0]).collect();
    let wire = frame(big.len() + 1, &big);
    let (kind, payload) = read_frame(&mut wire.as_slice(), MAX_FRAME).unwrap().unwrap();
    assert_eq!((kind, payload.capacity()), (FRAME_HITS, big.len()));
    assert_eq!(payload, big);
}

#[test]
fn a_frame_with_no_room_for_its_header_is_refused_and_nothing_is_written() {
    let mut wire = Vec::new();
    assert_eq!(
        write_frame_with_head(&mut wire, FRAME_HITS, &mut [0u8; 4])
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    assert!(write_frame_with_head(&mut wire, FRAME_HITS, &mut []).is_err());
    assert_eq!(wire, [0u8; 0]);
    // Room for the header alone is a frame with an empty payload.
    write_frame_with_head(&mut wire, FRAME_HITS, &mut [0u8; 5]).unwrap();
    assert_eq!(wire, [1, 0, 0, 0, FRAME_HITS]);
}

#[test]
fn a_frame_a_reader_would_refuse_is_never_written() {
    let mut wire = Vec::new();
    // A payload of MAX_FRAME bytes gives a length of MAX_FRAME + 1, one past what read_frame accepts.
    let too_long = vec![0u8; MAX_FRAME];
    assert_eq!(
        write_frame(&mut wire, FRAME_HITS, &too_long).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert!(wire.is_empty(), "nothing of it was written");
    // The longest accepted one goes out and reads back.
    write_frame(&mut wire, FRAME_HITS, &vec![7u8; MAX_FRAME_PAYLOAD]).unwrap();
    let (kind, payload) = read_frame(&mut wire.as_slice(), MAX_FRAME).unwrap().unwrap();
    assert_eq!((kind, payload.len()), (FRAME_HITS, MAX_FRAME_PAYLOAD));
    // The in-place writer has the same bound, its head included.
    let mut over = vec![0u8; MAX_FRAME + FRAME_HEAD];
    assert_eq!(
        write_frame_with_head(&mut wire, FRAME_HITS, &mut over)
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
}

#[test]
fn a_json_answer_too_big_for_a_frame_is_said_as_an_error() {
    let mut wire = Vec::new();
    let huge = Message::Error {
        message: "x".repeat(MAX_FRAME),
    };
    write_message(&mut wire, &huge).unwrap();
    let (kind, payload) = read_frame(&mut wire.as_slice(), MAX_FRAME).unwrap().unwrap();
    assert_eq!(kind, FRAME_JSON);
    match serde_json::from_slice::<Message>(&payload).unwrap() {
        Message::Error { message } => assert!(message.contains("too big"), "{message}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_request_a_reader_would_refuse_is_never_written() {
    let mut wire = Vec::new();
    let too_long = Request::List {
        path: "x".repeat(MAX_REQUEST),
        wide: None,
        wtf8: false,
    };
    assert_eq!(
        write_request(&mut wire, &too_long).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert!(wire.is_empty(), "nothing of it was written");
    // The longest accepted one goes out and reads back.
    let fits = Request::List {
        path: "x".repeat(MAX_REQUEST - 100),
        wide: None,
        wtf8: false,
    };
    write_request(&mut wire, &fits).unwrap();
    assert_eq!(read_request(&mut wire.as_slice()).unwrap(), fits);
}

#[test]
fn a_frame_head_that_arrives_in_pieces_is_read() {
    /// A reader that gives at most `most` bytes per read, as a pipe may.
    struct Chunked<'a> {
        bytes: &'a [u8],
        most: usize,
    }
    impl Read for Chunked<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = buf.len().min(self.most).min(self.bytes.len());
            let (taken, rest) = self.bytes.split_at(n);
            buf[..n].copy_from_slice(taken);
            self.bytes = rest;
            Ok(n)
        }
    }
    let mut wire = 101u32.to_le_bytes().to_vec();
    wire.push(FRAME_HITS);
    wire.extend_from_slice(&[7; 100]);
    let mut reader = Chunked { bytes: &wire, most: 2 };
    let (kind, payload) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
    assert_eq!((kind, payload.len()), (FRAME_HITS, 100));
}

#[test]
fn usage_requests_round_trip() {
    let request = Request::Usage {
        usage: UsageRequest {
            path: r"C:\".into(),
            depth: 4,
            max_items: 20_000,
            since: None,
            on_disk: false,
        },
        wtf8: false,
    };
    let mut wire = Vec::new();
    write_request(&mut wire, &request).unwrap();
    assert_eq!(read_request(&mut wire.as_slice()).unwrap(), request);
    // As a service from before growth reads it, with `since` or without.
    assert!(
        serde_json::to_string(&request)
            .unwrap()
            .ends_with(r#""op":"usage","path":"C:\\","depth":4,"maxItems":20000}"#)
    );
    let asked = Request::Usage {
        usage: UsageRequest {
            path: r"C:\".into(),
            depth: 4,
            max_items: 9,
            since: Some(1_700_000_000_000),
            on_disk: false,
        },
        wtf8: false,
    };
    let json = serde_json::to_string(&asked).unwrap();
    assert!(json.contains(r#""since":1700000000000"#), "{json}");
    assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), asked);
}

fn usage_nodes() -> Vec<UsageNode> {
    vec![
        UsageNode {
            parent: NO_PARENT,
            name: String::new(),
            dir: true,
            size: 3 << 40,
            modified: 0,
            attrs: 0x16,
        },
        UsageNode {
            parent: 0,
            name: "Windows".into(),
            dir: true,
            size: 2 << 40,
            modified: 1_700_000_000_000,
            attrs: 0x10,
        },
        UsageNode {
            parent: 0,
            name: "pagefile.sys".into(),
            dir: false,
            size: 1 << 34,
            modified: -1,
            attrs: 0x26,
        },
        UsageNode {
            parent: 1,
            name: "Été\u{1F600}.log".into(),
            dir: false,
            size: 7,
            modified: 5,
            attrs: 0x20,
        },
    ]
}

fn encoded_usage(nodes: &[UsageNode]) -> Vec<u8> {
    let mut payload = Vec::new();
    for n in nodes {
        encode_usage_node(&mut payload, n);
    }
    payload
}

#[test]
fn usage_maps_round_trip() {
    let nodes = usage_nodes();
    let payload = encoded_usage(&nodes);
    let growth = GrowthSummary {
        since: 1_700_000_000_000,
        oldest: 1_690_000_000_000,
        drive_then: 2 << 40,
        drive_now: 3 << 40,
    };
    let summary = UsageSummary {
        path: r"C:\".into(),
        total: 3 << 40,
        items: 4,
        limited: true,
        elapsed: 2.5,
        growth: Some(growth),
        on_disk: None,
    };
    let previous = [2 << 40, NEW, 1 << 34, WRITTEN];
    let mut wire = Vec::new();
    write_frame(&mut wire, FRAME_USAGE, &payload).unwrap();
    write_frame(&mut wire, FRAME_GROWTH, &encode_growth(&previous)).unwrap();
    write_message(&mut wire, &Message::Usage(summary.clone())).unwrap();
    let mut reader = wire.as_slice();
    let (kind, payload) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
    assert_eq!((kind, decode_usage(&payload).unwrap()), (FRAME_USAGE, nodes.clone()));
    let (kind, earlier) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
    assert_eq!(
        (kind, decode_growth(&earlier).unwrap()),
        (FRAME_GROWTH, previous.to_vec())
    );
    assert!(decode_growth(&earlier[..9]).is_err());
    let (kind, json) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
    assert_eq!(
        (kind, serde_json::from_slice::<Message>(&json).unwrap()),
        (FRAME_JSON, Message::Usage(summary.clone()))
    );
    assert!(read_frame(&mut reader, MAX_FRAME).unwrap().is_none());
    // A summary without growth reads as one from before it, and the other way round.
    let plain = UsageSummary {
        growth: None,
        ..summary
    };
    let json = serde_json::to_string(&Message::Usage(plain.clone())).unwrap();
    assert!(!json.contains("growth"));
    assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), Message::Usage(plain));
}

#[test]
fn damaged_usage_maps_are_refused() {
    let nodes = usage_nodes();
    let payload = encoded_usage(&nodes);
    // Damage is refused rather than handed to the UI.
    assert!(decode_usage(&payload[..payload.len() - 1]).is_err());
    assert!(decode_usage(&payload[..20]).is_err());
    let mut orphan = Vec::new();
    encode_usage_node(&mut orphan, &nodes[0]);
    encode_usage_node(
        &mut orphan,
        &UsageNode {
            parent: 1,
            ..nodes[1].clone()
        },
    );
    assert!(decode_usage(&orphan).is_err());
    let mut inside_a_file = Vec::new();
    nodes[..3].iter().for_each(|n| encode_usage_node(&mut inside_a_file, n));
    encode_usage_node(
        &mut inside_a_file,
        &UsageNode {
            parent: 2,
            ..nodes[3].clone()
        },
    );
    assert!(decode_usage(&inside_a_file).is_err());
    let mut rootless = Vec::new();
    encode_usage_node(&mut rootless, &nodes[1]);
    assert!(decode_usage(&rootless).is_err());
    assert_eq!(decode_usage(&[]).unwrap(), []);
}

#[test]
fn history_round_trips() {
    let request = Request::History(HistoryRequest {
        query: "report".into(),
        since: 1,
        max: 100,
    });
    let mut wire = Vec::new();
    write_request(&mut wire, &request).unwrap();
    assert_eq!(read_request(&mut wire.as_slice()).unwrap(), request);
    assert!(serde_json::to_string(&request).unwrap().contains(r#""op":"history""#));
    let moved = HistoryEvent {
        time: 5,
        kind: Kind::Moved,
        dir: false,
        path: r"C:\a.txt".into(),
        to: Some(r"D:\a.txt".into()),
        was: None,
        now: Some(r"D:\a.txt".into()),
        items: 0,
        burst: false,
    };
    let answer = HistoryAnswer {
        events: vec![moved],
        limited: true,
        oldest: 1,
        elapsed: 0.5,
    };
    let json = serde_json::to_string(&Message::History(answer.clone())).unwrap();
    assert!(
        json.contains(r#""type":"history""#) && json.contains(r#""kind":"moved""#),
        "{json}"
    );
    assert_eq!(
        serde_json::from_str::<Message>(&json).unwrap(),
        Message::History(answer)
    );
}

/// Sizes with counts and without, between an app and a service of either age.
#[test]
fn sizes_are_counted_only_when_asked_and_understood_across_versions() {
    // A service from before reads the request as its own and leaves `count` out.
    #[derive(Deserialize, Debug, PartialEq)]
    #[serde(tag = "op", rename_all = "camelCase")]
    enum Before {
        Sizes { path: String },
    }
    let plain = Request::Sizes {
        path: r"C:\Users".into(),
        count: false,
        on_disk: false,
        wide: None,
    };
    assert_eq!(
        serde_json::to_string(&plain).unwrap(),
        r#"{"op":"sizes","path":"C:\\Users"}"#,
        "as an app from before asked"
    );
    let counted = Request::Sizes {
        path: r"C:\Users".into(),
        count: true,
        on_disk: false,
        wide: None,
    };
    let mut wire = Vec::new();
    write_request(&mut wire, &counted).unwrap();
    assert_eq!(read_request(&mut wire.as_slice()).unwrap(), counted);
    let json = serde_json::to_string(&counted).unwrap();
    assert_eq!(
        serde_json::from_str::<Before>(&json).unwrap(),
        Before::Sizes {
            path: r"C:\Users".into()
        }
    );
    // Its answer has no counts.
    let answer =
        serde_json::from_str::<Message>(r#"{"type":"sizes","path":"C:\\Users","total":5,"sizes":[],"elapsed":0.1}"#)
            .unwrap();
    assert!(matches!(
        answer,
        Message::Sizes(Sizes {
            files: None,
            folders: None,
            on_disk: None,
            total: 5,
            ..
        })
    ));
    let answer = Sizes {
        path: r"C:\Users".into(),
        total: 5,
        sizes: vec![],
        elapsed: 0.1,
        files: Some(3),
        folders: Some(1),
        on_disk: None,
    };
    let json = serde_json::to_string(&Message::Sizes(answer.clone())).unwrap();
    assert!(json.contains(r#""files":3,"folders":1"#), "{json}");
    assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), Message::Sizes(answer));
}

/// Sizes on disk, asked of a service that knows them, one that is still reading them, and one from before.
#[test]
fn sizes_on_disk_are_sent_only_when_asked_for_and_known() {
    #[derive(Deserialize, Debug, PartialEq)]
    #[serde(tag = "op", rename_all = "camelCase")]
    enum Before {
        Sizes {
            path: String,
        },
        #[serde(rename_all = "camelCase")]
        Usage {
            path: String,
            max_items: u32,
        },
    }
    let path = || r"C:\Users".to_string();
    let sizes = Request::Sizes {
        path: path(),
        count: false,
        on_disk: true,
        wide: None,
    };
    let map = Request::Usage {
        usage: UsageRequest {
            path: path(),
            depth: 2,
            max_items: 9,
            since: None,
            on_disk: true,
        },
        wtf8: false,
    };
    let before = Before::Usage {
        path: path(),
        max_items: 9,
    };
    for (request, before) in [(sizes, Before::Sizes { path: path() }), (map, before)] {
        let json = serde_json::to_string(&request).unwrap();
        assert!(json.contains(r#""onDisk":true"#), "{json}");
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), request);
        assert_eq!(serde_json::from_str::<Before>(&json).unwrap(), before);
    }

    let answer = |on_disk| Sizes {
        path: path(),
        total: 5000,
        sizes: vec![("me".into(), 5000)],
        elapsed: 0.1,
        files: None,
        folders: None,
        on_disk,
    };
    let known = SizesOnDisk::Known {
        total: 8192,
        sizes: vec![8192],
    };
    for (on_disk, sent) in [
        (None, r#""elapsed":0.1}"#),
        (Some(SizesOnDisk::Reading), r#""onDisk":"reading"}"#),
        (Some(known), r#""onDisk":{"known":{"total":8192,"sizes":[8192]}}}"#),
    ] {
        let message = Message::Sizes(answer(on_disk));
        let json = serde_json::to_string(&message).unwrap();
        assert!(json.ends_with(sent), "{json}");
        assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), message);
    }
    let summary = |on_disk| UsageSummary {
        path: path(),
        total: 0,
        items: 0,
        limited: false,
        elapsed: 0.1,
        growth: None,
        on_disk,
    };
    for (on_disk, sent) in [
        (None, r#""elapsed":0.1}"#),
        (Some(OnDisk::Reading), r#""onDisk":"reading"}"#),
        (Some(OnDisk::Known), r#""onDisk":"known"}"#),
    ] {
        let message = Message::Usage(summary(on_disk));
        let json = serde_json::to_string(&message).unwrap();
        assert!(json.ends_with(sent), "{json}");
        assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), message);
    }
}

#[test]
fn a_hit_says_how_it_was_found_in_its_first_byte_beside_its_dir_bit() {
    let hit = |dir, by| Hit {
        path: "C:\\a".into(),
        dir,
        size: 7,
        modified: 9,
        attrs: 0x20,
        by,
    };
    let hits = [
        hit(false, HIT_BY_COMMENT),
        hit(true, HIT_BY_TAG),
        hit(false, HIT_BY_COMMENT | HIT_BY_TAG),
        hit(true, 0),
    ];
    let mut bytes = Vec::new();
    for h in &hits {
        encode_hit(&mut bytes, h);
    }
    assert_eq!(decode_hits(&bytes).unwrap(), hits);
    assert_eq!(bytes[27], 1 | HIT_BY_TAG, "a folder found by a tag");
    // A hit by name encodes to the bytes it always did.
    let mut plain = Vec::new();
    encode_hit(&mut plain, &hit(false, 0));
    let mut by_hand = vec![0u8, 0x20, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 4, 0];
    by_hand.extend_from_slice(b"C:\\a");
    assert_eq!(plain, by_hand);
}

/// `wtf8` and `wide` cross the pipe between an app and a service of any two versions. Left out when off, a
/// request is the JSON an app from before sent, and a service from before reads one that has them.
#[test]
fn names_as_the_disk_has_them_are_asked_for_only_by_a_newer_app() {
    #[derive(Deserialize, Debug, PartialEq)]
    #[serde(tag = "op", rename_all = "camelCase")]
    enum Before {
        Search(SearchRequest),
        Sizes { path: String },
        Usage(UsageRequest),
        List { path: String },
    }
    let Request::Search { search, .. } = search_request() else {
        unreachable!()
    };
    let usage = UsageRequest {
        path: r"C:\Users".into(),
        depth: 2,
        max_items: 9,
        since: None,
        on_disk: false,
    };
    // "C:\Users\a" and an unpaired surrogate.
    let units: Vec<u16> = r"C:\Users\a".encode_utf16().chain([0xD800]).collect();
    let lossy = String::from_utf16_lossy(&units);
    let cases = [
        (
            Request::Search {
                search: search.clone(),
                wtf8: true,
            },
            Before::Search(search.clone()),
        ),
        (
            Request::Usage {
                usage: usage.clone(),
                wtf8: true,
            },
            Before::Usage(usage.clone()),
        ),
        (
            Request::Sizes {
                path: lossy.clone(),
                count: false,
                on_disk: false,
                wide: Some(units.clone()),
            },
            Before::Sizes { path: lossy.clone() },
        ),
        (
            Request::List {
                path: lossy.clone(),
                wide: Some(units.clone()),
                wtf8: true,
            },
            Before::List { path: lossy.clone() },
        ),
    ];
    for (request, before) in cases {
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), request, "{json}");
        assert_eq!(serde_json::from_str::<Before>(&json).unwrap(), before, "{json}");
    }
    let asked = Request::List {
        path: lossy.clone(),
        wide: Some(units),
        wtf8: true,
    };
    assert!(
        serde_json::to_string(&asked)
            .unwrap()
            .ends_with(r#""wide":[67,58,92,85,115,101,114,115,92,97,55296],"wtf8":true}"#)
    );
    // Off, they are left out, and what an app from before sends reads as off.
    let plain = Request::List {
        path: r"C:\Users".into(),
        wide: None,
        wtf8: false,
    };
    let json = serde_json::to_string(&plain).unwrap();
    assert_eq!(json, r#"{"op":"list","path":"C:\\Users"}"#);
    assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), plain);
    let usage_json = serde_json::to_string(&Request::Usage { usage, wtf8: false }).unwrap();
    assert!(!usage_json.contains("wtf8"), "{usage_json}");
    let search_json = serde_json::to_string(&Request::Search { search, wtf8: true }).unwrap();
    assert!(
        search_json.ends_with(r#""maxResults":50000,"wtf8":true}"#),
        "{search_json}"
    );
}

/// A name that isn't valid Unicode goes to an app from before as UTF-8 with U+FFFD, since a frame that holds a
/// name that isn't UTF-8 is dropped whole there.
#[test]
fn names_go_out_as_utf8_unless_wtf8_is_asked_for() {
    // "C:\a" and an unpaired surrogate.
    let odd = [b"C:\\a".as_slice(), &[0xED, 0xA0, 0x80]].concat();
    assert_eq!(&*wire_name(&odd, true), odd.as_slice());
    assert_eq!(&*wire_name(&odd, false), "C:\\a\u{FFFD}".as_bytes());
    assert!(matches!(wire_name(b"C:\\plain", false), Cow::Borrowed(_)));
    let frame = |path: &[u8]| {
        let mut bytes = Vec::new();
        encode_hit_raw(&mut bytes, path, false, 0x20, 1, 2, 0);
        bytes
    };
    assert_eq!(
        decode_hits(&frame(&wire_name(&odd, true))),
        Err(DecodeError::NotUtf8("search results"))
    );
    assert_eq!(
        decode_hits(&frame(&wire_name(&odd, false))).unwrap()[0].path,
        "C:\\a\u{FFFD}"
    );
}

/// A name too long for its 16-bit length is cut between two characters, not inside one, which would make the
/// whole map unreadable.
#[test]
fn a_map_item_with_a_name_too_long_is_cut_between_characters() {
    let name = format!("a{}", "\u{20AC}".repeat(21_845));
    assert_eq!(name.len(), 65_536);
    let node = UsageNode {
        parent: NO_PARENT,
        name,
        dir: true,
        size: 1,
        modified: 0,
        attrs: 0x10,
    };
    let mut payload = Vec::new();
    encode_usage_node(&mut payload, &node);
    let nodes = decode_usage(&payload).unwrap();
    assert_eq!(nodes[0].name.len(), 65_533);
    assert!(node.name.starts_with(&nodes[0].name));
}

#[test]
fn converts_filetimes() {
    assert_eq!(unix_ms(116_444_736_000_000_000), 0);
    assert_eq!(unix_ms(133_000_000_000_000_000), 1_655_526_400_000);
    // A FILETIME that holds no time is sent as 0, and one before 1970 as a time before it.
    assert_eq!((unix_ms(0), unix_ms(-1), unix_ms(i64::MIN)), (0, 0, 0));
    assert_eq!(unix_ms(1), -11_644_473_600_000);
}

/// The status a service from 0.20 sends, which this build must read, and which a 0.20 app must read from this build.
const STATUS_0_20: &str = concat!(
    r#"{"volume":"C:","state":"ready","files":9,"folders":1,"memory":4096,"source":"snapshot","buildMs":12.5,"#,
    r#""progress":0,"progressTotal":0,"updated":0,"error":null}"#
);

#[test]
fn volume_status_keeps_the_names_0_20_sends() {
    let status: VolumeStatus = serde_json::from_str(STATUS_0_20).unwrap();
    assert_eq!(
        (status.state, status.source),
        (VolumeState::Ready, VolumeSource::Snapshot)
    );
    assert_eq!(serde_json::to_string(&status).unwrap(), STATUS_0_20);

    for (state, name) in [
        (VolumeState::Scanning, "scanning"),
        (VolumeState::Ready, "ready"),
        (VolumeState::Error, "error"),
    ] {
        assert_eq!(serde_json::to_string(&state).unwrap(), format!("\"{name}\""));
        assert_eq!(
            serde_json::from_str::<VolumeState>(&format!("\"{name}\"")).unwrap(),
            state
        );
        assert_eq!(state.to_string(), name);
    }
    for (source, name) in [
        (VolumeSource::NotYet, ""),
        (VolumeSource::Scan, "scan"),
        (VolumeSource::Snapshot, "snapshot"),
    ] {
        assert_eq!(serde_json::to_string(&source).unwrap(), format!("\"{name}\""));
        assert_eq!(
            serde_json::from_str::<VolumeSource>(&format!("\"{name}\"")).unwrap(),
            source
        );
        assert_eq!(source.as_str(), name);
    }
}

#[test]
fn a_state_or_source_from_a_later_service_reads_as_unknown() {
    assert_eq!(
        serde_json::from_str::<VolumeState>(r#""paused""#).unwrap(),
        VolumeState::Unknown
    );
    assert_eq!(
        serde_json::from_str::<VolumeSource>(r#""cloud""#).unwrap(),
        VolumeSource::Unknown
    );
    let later = STATUS_0_20.replace(r#""ready""#, r#""paused""#);
    assert_eq!(
        serde_json::from_str::<VolumeStatus>(&later).unwrap().state,
        VolumeState::Unknown
    );
}
