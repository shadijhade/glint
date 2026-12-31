use super::icon::png;
use super::*;
use crate::archive::extract::{self, Extraction};

fn key(path: &str) -> Key {
    Key {
        path: path.into(),
        size: 96,
        modified: 1,
        bytes: 2,
    }
}

fn waiter(lane: &str, seq: u32, reply: u32) -> Waiter<u32> {
    Waiter {
        lane: lane.into(),
        seq,
        ahead: false,
        glances: false,
        reply,
    }
}

fn ahead_waiter(lane: &str, seq: u32, reply: u32) -> Waiter<u32> {
    Waiter {
        ahead: true,
        ..waiter(lane, seq, reply)
    }
}

/// One who is to see the small picture in a photo first.
fn glancing_waiter(lane: &str, seq: u32, reply: u32) -> Waiter<u32> {
    Waiter {
        glances: true,
        ..waiter(lane, seq, reply)
    }
}

/// A picture of one "pixel" of these bytes.
fn px(bgra: &[u8]) -> Pixels {
    Pixels {
        width: 1,
        height: 1,
        bgra: bgra.to_vec(),
    }
}

fn bgra(thumb: &Thumb) -> &[u8] {
    thumb.pixels.as_deref().map_or(&[][..], |p| p.bgra.as_slice())
}

fn found() -> Outcome {
    Outcome::Found {
        pixels: px(&[1, 2, 3]),
        ms: 1.5,
    }
}

#[test]
fn looks_up_first_then_makes_what_windows_lacks() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, waiter("tab1", 1, 10));
    q.want(key("b"), "B".into(), false, waiter("tab1", 2, 20));
    // Only threads that make thumbnails take what has to be made; lookups go first for everyone.
    let a = q.next(false).unwrap();
    assert_eq!((a.path.as_str(), a.phase), ("A", Phase::Lookup));
    assert!(q.finish(&a.key, Outcome::NotCached).is_none(), "on to be made");
    let b = q.next(false).unwrap();
    assert_eq!((b.path.as_str(), b.phase), ("B", Phase::Lookup));
    assert!(q.next(false).is_none(), "a lookup thread doesn't make thumbnails");
    let make = q.next(true).unwrap();
    assert_eq!((make.path.as_str(), make.phase), ("A", Phase::Make));
    let (thumb, replies) = q.finish(&make.key, found()).unwrap();
    assert_eq!(
        (thumb.pixels.is_some(), thumb.source, replies),
        (true, ThumbFrom::Made, vec![10])
    );
    // Kept in memory for the next request.
    assert_eq!(bgra(&q.memory.get(&key("a")).unwrap()), [1, 2, 3]);
    let (thumb, replies) = q.finish(&b.key, found()).unwrap();
    assert_eq!((thumb.source, replies), (ThumbFrom::Cache, vec![20]));
    assert!(q.jobs.is_empty());
}

#[test]
fn a_files_own_icon_and_the_folder_it_leads_to_are_kept_as_what_they_are() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    let icon = Outcome::Icon {
        pixels: px(&[1, 2, 3]),
        ms: 1.5,
    };
    for (name, outcome, shows) in [("a", icon, Shows::Icon), ("b", Outcome::Folder, Shows::Folder)] {
        q.want(key(name), name.into(), false, waiter("tab1", 1, 10));
        let lookup = q.next(false).unwrap();
        assert!(q.finish(&lookup.key, Outcome::NotCached).is_none());
        let make = q.next(true).unwrap();
        let (thumb, replies) = q.finish(&make.key, outcome).unwrap();
        assert_eq!((thumb.shows, replies), (shows, vec![10]));
        let kept = q.memory.get(&key(name)).unwrap().answer(ThumbFrom::Memory);
        assert_eq!((kept.shows, kept.lasting), (shows, true));
        assert_eq!(kept.pixels.is_some(), shows == Shows::Icon);
    }
}

#[test]
fn prefetches_wait_behind_every_lookup_and_make() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.ahead_cap = 4;
    q.want(key("p1"), "P1".into(), false, ahead_waiter("t", 1, 1));
    q.want(key("a"), "A".into(), false, waiter("t", 2, 2));
    q.want(key("p2"), "P2".into(), false, ahead_waiter("t", 3, 3));
    // The real lookup first, though the prefetch asked earlier; a thread that only looks up takes prefetches too.
    let a = q.next(false).unwrap();
    assert_eq!((a.path.as_str(), a.phase), ("A", Phase::Lookup));
    assert!(q.finish(&a.key, Outcome::NotCached).is_none());
    // Its make beats the prefetch lookups on a thread that makes; a lookup-only thread skips it.
    let p1 = q.next(false).unwrap();
    assert_eq!(p1.path, "P1");
    let make = q.next(true).unwrap();
    assert_eq!((make.path.as_str(), make.phase), ("A", Phase::Make));
    // A real lookup arriving while prefetches wait goes before them.
    q.want(key("b"), "B".into(), false, waiter("t", 4, 4));
    assert_eq!(q.next(false).unwrap().path, "B");
    assert_eq!(q.next(false).unwrap().path, "P2");
    // A prefetch Windows hasn't cached is made, but behind real makes.
    assert!(q.finish(&p1.key, Outcome::NotCached).is_none());
    q.want(key("c"), "C".into(), false, waiter("t", 5, 5));
    let c = q.next(false).unwrap();
    q.finish(&c.key, Outcome::NotCached);
    assert_eq!(q.next(true).unwrap().path, "C");
    let ahead_make = q.next(true).unwrap();
    assert_eq!((ahead_make.path.as_str(), ahead_make.phase), ("P1", Phase::Make));
    assert!(q.next(true).is_none());
}

#[test]
fn prefetches_are_made_a_few_at_a_time() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.ahead_cap = 1;
    for (n, name) in (0u32..).zip(["p1", "p2"]) {
        q.want(key(name), name.into(), false, ahead_waiter("t", n + 1, n));
        let task = q.next(false).unwrap();
        assert!(q.finish(&task.key, Outcome::NotCached).is_none());
    }
    let first = q.next(true).unwrap();
    assert!(
        q.next(true).is_none(),
        "one prefetch make at a time leaves the other threads free"
    );
    // Real makes aren't held by it.
    q.want(key("a"), "A".into(), false, waiter("t", 3, 3));
    let a = q.next(false).unwrap();
    q.finish(&a.key, Outcome::NotCached);
    assert_eq!(q.next(true).unwrap().path, "A");
    let (_, replies) = q.finish(&first.key, found()).unwrap();
    assert_eq!(replies.len(), 1);
    assert_eq!(q.next(true).unwrap().path, "p2");
}

#[test]
fn a_few_videos_are_made_at_once_and_hold_up_no_picture() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    (q.video_turns[Place::Apart as usize].most, q.ahead_cap) = (2, 4);
    let look_up = |q: &mut Queue<u32>, name: &str, ahead: bool| {
        let waiter = if ahead { ahead_waiter } else { waiter };
        q.want(key(name), name.into(), false, waiter("t", 1, 1));
        let task = q.next(false).unwrap();
        assert!(q.finish(&task.key, Outcome::NotCached).is_none(), "on to be made");
    };
    for name in ["a.mp4", "b.mkv", "c.mp4", "d.jpg", "e.avi"] {
        look_up(&mut q, name, false);
    }
    let (first, second) = (q.next(true).unwrap(), q.next(true).unwrap());
    assert_eq!((first.path.as_str(), second.path.as_str()), ("a.mp4", "b.mkv"));
    assert_eq!(q.next(true).unwrap().path, "d.jpg", "it doesn't wait behind the videos");
    assert!(q.next(true).is_none(), "two are being made");
    // Those that wait kept their order, and one that failed gives its turn back too.
    q.finish(&first.key, found());
    let third = q.next(true).unwrap();
    assert_eq!(third.path, "c.mp4");
    assert!(q.next(true).is_none());
    q.finish(&second.key, Outcome::Nothing { lasting: false });
    assert_eq!(q.next(true).unwrap().path, "e.avi");
    // One that is made ahead of need takes a turn as well.
    look_up(&mut q, "f.mp4", true);
    look_up(&mut q, "g.png", true);
    assert_eq!(q.next(true).unwrap().path, "g.png");
    assert!(q.next(true).is_none());
    q.finish(&third.key, found());
    assert_eq!(q.next(true).unwrap().path, "f.mp4");
    assert_eq!(q.video_turns[Place::Apart as usize].taken, 2);
}

#[test]
fn videos_made_in_this_process_have_turns_of_their_own() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.video_turns[Place::Here as usize].most = 2;
    let films = [
        ("a.mp4", false),
        ("b.mp4", false),
        ("c.mkv", true),
        ("d.mkv", true),
        ("e.mkv", true),
    ];
    for (name, is_here) in films {
        q.want(key(name), name.into(), false, waiter("t", 1, 1));
        let task = q.next(false).unwrap();
        assert!(task.is_video, "{name}");
        if is_here {
            q.is_made_here(&task.key);
        }
        assert!(q.finish(&task.key, Outcome::NotCached).is_none());
    }
    let making: Vec<Task> = std::iter::from_fn(|| q.next(true)).collect();
    let names: Vec<&str> = making.iter().map(|task| task.path.as_str()).collect();
    assert_eq!(names, ["a.mp4", "c.mkv", "d.mkv"]);
    q.finish(&making[1].key, found());
    assert_eq!(q.next(true).unwrap().path, "e.mkv");
    assert!(q.next(true).is_none());
    q.finish(&making[0].key, found());
    assert_eq!(q.next(true).unwrap().path, "b.mp4");
    let at_once = |cores| (videos_at_once(Place::Apart, cores), videos_at_once(Place::Here, cores));
    assert_eq!(
        [1, 4, 8, 16, 128].map(at_once),
        [(1, 1), (1, 1), (1, 2), (2, 4), (2, 4)]
    );
}

#[test]
fn the_small_pictures_in_all_photos_are_read_before_the_first_one_is_made() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    for (n, name) in (1..).zip(["a", "b", "c"]) {
        q.want(key(name), name.into(), false, glancing_waiter("t", n, n));
    }
    // Another pane shows one of them already.
    q.want(key("c"), "c".into(), false, waiter("other", 4, 4));
    for _ in 0..3 {
        let lookup = q.next(true).unwrap();
        assert!(q.finish(&lookup.key, Outcome::NotCached).is_none());
    }
    // A thread that only looks up reads them as well.
    let glances: Vec<Task> = std::iter::from_fn(|| q.next(false)).collect();
    let read: Vec<(&str, Phase)> = glances.iter().map(|task| (task.path.as_str(), task.phase)).collect();
    assert_eq!(read, ["a", "b", "c"].map(|name| (name, Phase::Glance)));
    assert!(
        q.next(true).is_none(),
        "a photo is made after its small picture was read"
    );
    let small = Arc::new(Thumb::found(px(&[7]), ThumbFrom::Made, 1.0));
    assert_eq!(q.has_glanced(&glances[2].key, Some(&small)), [3]);
    assert_eq!(q.has_glanced(&glances[0].key, None), [1]);
    // When making it fails, the small one is what there is.
    for (name, pixels, waiting) in [("c", &[7][..], vec![3, 4]), ("a", &[], vec![1])] {
        let make = q.next(true).unwrap();
        assert_eq!((make.path.as_str(), make.phase), (name, Phase::Make));
        let (thumb, replies) = q.finish(&make.key, Outcome::Nothing { lasting: true }).unwrap();
        assert_eq!((bgra(&thumb), replies), (pixels, waiting));
    }
    // One that scrolled away while it was read isn't made.
    q.cancel("t", None, 9);
    assert_eq!(q.has_glanced(&glances[1].key, Some(&small)), [0_u32; 0]);
    assert!(q.jobs.is_empty() && q.next(true).is_none());
}

#[test]
fn a_photo_asked_for_ahead_is_shown_by_its_small_picture_once_it_is_in_sight() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("p"), "P".into(), false, ahead_waiter("t", 1, 1));
    let lookup = q.next(false).unwrap();
    assert!(q.finish(&lookup.key, Outcome::NotCached).is_none());
    q.want(key("p"), "P".into(), false, glancing_waiter("t", 2, 2));
    let glance = q.next(true).unwrap();
    assert_eq!(glance.phase, Phase::Glance);
    assert_eq!(q.has_glanced(&glance.key, None), [2]);
    let make = q.next(true).unwrap();
    assert_eq!(make.phase, Phase::Make);
    // Nothing is read of one that is being made already, and nothing of one that is online only.
    q.want(key("p"), "P".into(), false, glancing_waiter("other", 3, 3));
    assert!(q.next(true).is_none());
    assert_eq!(q.finish(&make.key, found()).unwrap().1, [1, 2, 3]);
    q.want(key("o"), "O".into(), true, glancing_waiter("t", 4, 4));
    let lookup = q.next(true).unwrap();
    let (thumb, replies) = q.finish(&lookup.key, Outcome::NotCached).unwrap();
    assert_eq!((thumb.pixels.is_some(), replies), (false, vec![4]));
}

#[test]
fn only_a_large_jpeg_that_is_shown_large_can_come_early() {
    let can = |path, bytes, size| can_come_early(path, bytes, size);
    assert!(can(r"C:\Photos\IMG_1.JPG", 9 << 20, 256) && can("a.jpeg", 1 << 20, 97) && can("a.jpg", 1 << 20, 640));
    assert!(!can("a.jpg", 9 << 20, 96) && !can("a.jpg", 9 << 20, 641) && !can("a.jpg", 1 << 19, 256));
    assert!(!can("a.png", 9 << 20, 256) && !can("jpg", 9 << 20, 256));
}

/// A shortcut's handler is one of Windows' own that asks for it.
#[test]
fn a_handler_that_runs_in_each_program_is_known_by_the_file_type() {
    let is_here = |path: &str| win::makes_videos_here(Path::new(path));
    assert!(is_here(r"C:\a.lnk") && is_here("B.LNK"));
    assert!(!is_here("a.jpg") && !is_here("a.glint-no-such-type") && !is_here("lnk"));
}

#[test]
fn a_real_request_promotes_a_prefetch_and_both_are_answered() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("p"), "P".into(), false, ahead_waiter("t", 1, 1));
    q.want(key("x"), "X".into(), false, waiter("t", 2, 2));
    q.want(key("p"), "P".into(), false, waiter("t", 3, 3));
    // The promoted job is in the real lane now, behind what was already there.
    assert_eq!(q.next(false).unwrap().path, "X");
    let p = q.next(false).unwrap();
    assert_eq!(p.path, "P");
    // The stale entry in the prefetch lane doesn't run it twice.
    assert!(q.next(true).is_none());
    let (_, replies) = q.finish(&p.key, found()).unwrap();
    assert_eq!(replies, [1, 3]);
    assert!(!q.jobs.contains_key(&key("p")));
}

#[test]
fn a_prefetch_in_its_make_phase_is_promoted_to_the_real_makes() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("p"), "P".into(), false, ahead_waiter("t", 1, 1));
    let lookup = q.next(false).unwrap();
    q.finish(&lookup.key, Outcome::NotCached);
    q.want(key("a"), "A".into(), false, waiter("t", 2, 2));
    let a = q.next(false).unwrap();
    q.finish(&a.key, Outcome::NotCached);
    q.want(key("p"), "P".into(), false, waiter("t", 3, 3));
    // Both makes are real now: in the order they became real.
    assert_eq!(q.next(true).unwrap().path, "A");
    let p = q.next(true).unwrap();
    assert_eq!((p.path.as_str(), p.phase), ("P", Phase::Make));
    assert!(q.next(true).is_none());
    assert_eq!(q.finish(&p.key, found()).unwrap().1, [1, 3]);
}

#[test]
fn a_lane_cancels_its_prefetches_and_nothing_else() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("p1"), "P1".into(), false, ahead_waiter("t", 1, 1));
    q.want(key("p2"), "P2".into(), false, ahead_waiter("other", 2, 2));
    q.want(key("r"), "R".into(), false, waiter("t", 3, 3));
    // Shared with a real request of another lane: that request stays, this lane's wait goes.
    q.want(key("p2"), "P2".into(), false, ahead_waiter("t", 4, 4));
    q.want(key("p3"), "P3".into(), false, ahead_waiter("t", 5, 5));
    q.want(key("p3"), "P3".into(), false, waiter("other", 6, 6));
    let mut dropped = q.cancel_ahead("t");
    dropped.sort_unstable();
    assert_eq!(dropped, [1, 4, 5]);
    assert!(!q.jobs.contains_key(&key("p1")));
    assert_eq!(q.jobs[&key("p2")].waiters.len(), 1);
    assert_eq!(q.jobs[&key("p3")].waiters.len(), 1);
    assert_eq!(q.next(false).unwrap().path, "R");
    assert_eq!(q.next(false).unwrap().path, "P3");
    assert_eq!(q.next(false).unwrap().path, "P2");
    assert!(q.next(true).is_none(), "the cancelled one isn't looked up");
}

#[test]
fn a_prefetch_a_worker_has_is_finished_and_kept_after_its_cancel() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.ahead_cap = 1;
    q.want(key("p"), "P".into(), false, ahead_waiter("t", 1, 1));
    let lookup = q.next(false).unwrap();
    q.finish(&lookup.key, Outcome::NotCached);
    let make = q.next(true).unwrap();
    assert_eq!(q.ahead_making, 1);
    assert_eq!(q.cancel_ahead("t"), [1]);
    assert_eq!(q.finish(&make.key, found()).map(|(_, r)| r), Some(vec![]));
    assert_eq!(q.ahead_making, 0, "the thread is counted free again");
    assert!(
        q.memory.get(&key("p")).is_some(),
        "so the real request finds it in memory"
    );
}

/// Looks `name` up and tries to make it, as a file that only stet can draw.
fn left_to_stet(q: &mut Queue<u32>, name: &str) -> Option<(Arc<Thumb>, Vec<u32>)> {
    let lookup = q.next(false).unwrap();
    assert!(q.finish(&lookup.key, Outcome::NotCached).is_none());
    let make = q.next(true).unwrap();
    assert_eq!((make.path.as_str(), make.phase), (name, Phase::Make));
    q.finish(&make.key, Outcome::Undrawn)
}

#[test]
fn what_only_stet_can_draw_holds_up_no_other_thumbnail() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, waiter("t", 1, 1));
    assert!(left_to_stet(&mut q, "A").is_none());
    assert!(q.next(true).is_none(), "it isn't for the threads that make thumbnails");
    let a = q.next_drawing().unwrap();
    assert_eq!((a.path.as_str(), a.phase), ("A", Phase::Draw));
    assert!(q.next_drawing().is_none(), "one thread has it");
    assert!(q.is_wanted(&a.key));
    let (thumb, replies) = q.finish(&a.key, found()).unwrap();
    assert_eq!((thumb.source, replies), (ThumbFrom::Made, vec![1]));
    assert_eq!(bgra(&q.memory.get(&a.key).unwrap()), [1, 2, 3]);
}

#[test]
fn nothing_is_drawn_ahead_of_need() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, ahead_waiter("t", 1, 1));
    let (thumb, replies) = left_to_stet(&mut q, "A").unwrap();
    assert_eq!((thumb.pixels.is_none(), thumb.lasting, replies), (true, false, vec![1]));
    assert!(q.next_drawing().is_none());
    assert!(q.memory.get(&key("a")).is_none(), "it is drawn once it is shown");
}

#[test]
fn a_drawing_without_stet_is_looked_at_again_when_it_is_asked_for_again() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, waiter("t", 1, 1));
    let lookup = q.next(false).unwrap();
    q.finish(&lookup.key, Outcome::NotCached);
    let make = q.next(true).unwrap();
    let (thumb, replies) = q.finish(&make.key, Outcome::NeedsStet).unwrap();
    assert_eq!((thumb.pixels.is_none(), thumb.lasting, replies), (true, true, vec![1]));
    assert!(q.memory.get(&key("a")).is_none(), "stet may be there by then");
}

#[test]
fn a_drawing_is_stopped_once_it_is_out_of_sight_and_begun_again_when_it_is_back() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, waiter("t", 1, 1));
    assert!(left_to_stet(&mut q, "A").is_none());
    let a = q.next_drawing().unwrap();
    // A prefetch of another pane's doesn't count.
    q.want(key("a"), "A".into(), false, ahead_waiter("u", 2, 2));
    assert_eq!(q.cancel("t", None, 1), vec![1]);
    assert!(!q.is_wanted(&a.key));
    // It came back before its drawing had stopped.
    q.want(key("a"), "A".into(), false, waiter("t", 3, 3));
    assert!(q.finish(&a.key, Outcome::Stopped).is_none());
    let again = q.next_drawing().unwrap();
    assert_eq!(again.path, "A");
    // This time it is gone for good.
    assert_eq!(q.cancel("t", None, 3), vec![3]);
    let (thumb, replies) = q.finish(&again.key, Outcome::Stopped).unwrap();
    assert_eq!((thumb.pixels.is_none(), thumb.lasting, replies), (true, false, vec![2]));
    assert!(q.jobs.is_empty() && q.next_drawing().is_none());
    // One that waits for its turn just goes.
    q.want(key("b"), "B".into(), false, waiter("t", 4, 4));
    assert!(left_to_stet(&mut q, "B").is_none());
    assert_eq!(q.cancel("t", None, 4), vec![4]);
    assert!(q.next_drawing().is_none());
}

#[test]
fn shares_one_job_between_panes() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, waiter("left", 1, 1));
    q.want(key("a"), "A".into(), false, waiter("right", 2, 2));
    let task = q.next(false).unwrap();
    assert!(q.next(true).is_none(), "one job for both");
    // One pane scrolls away; the other still waits for it.
    assert_eq!(q.cancel("left", None, 9), [1]);
    let (_, replies) = q.finish(&task.key, found()).unwrap();
    assert_eq!(replies, [2]);
}

#[test]
fn drops_requests_that_scrolled_away() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, waiter("tab1", 1, 1));
    q.want(key("b"), "B".into(), false, waiter("tab1", 2, 2));
    q.want(key("c"), "C".into(), false, waiter("tab2", 3, 3));
    let only: HashSet<String> = ["a".to_string()].into();
    assert_eq!(q.cancel("tab1", Some(&only), 5), [1]);
    // A request made after the cancel was sent survives it.
    q.want(key("b"), "B".into(), false, waiter("tab1", 7, 4));
    assert_eq!(q.cancel("tab1", None, 5), [2]);
    assert_eq!(q.next(false).unwrap().path, "B");
    assert_eq!(q.next(false).unwrap().path, "C");
    assert!(q.next(true).is_none());
}

#[test]
fn finishes_what_a_worker_started_even_when_dropped() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, waiter("tab1", 1, 1));
    let task = q.next(true).unwrap();
    assert!(q.cancel("tab1", None, 1).len() == 1 && q.jobs.contains_key(&key("a")));
    // Nobody waits: a lookup that missed isn't made, but a thumbnail found is kept.
    assert_eq!(q.finish(&task.key, Outcome::NotCached).map(|(_, r)| r), Some(vec![]));
    q.want(key("b"), "B".into(), false, waiter("tab1", 2, 2));
    let task = q.next(true).unwrap();
    q.cancel("tab1", None, 2);
    q.finish(&task.key, found());
    assert!(q.memory.get(&key("b")).is_some());
}

#[test]
fn makes_what_windows_has_only_at_a_smaller_size() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, waiter("tab1", 1, 1));
    let task = q.next(false).unwrap();
    // Windows has the list's little one: a tile's is made at its own size.
    assert!(
        q.finish(
            &task.key,
            Outcome::Smaller {
                pixels: px(&[9]),
                ms: 1.0
            }
        )
        .is_none(),
        "on to be made"
    );
    let make = q.next(true).unwrap();
    assert_eq!((make.path.as_str(), make.phase), ("A", Phase::Make));
    let (thumb, replies) = q.finish(&make.key, found()).unwrap();
    assert_eq!(
        (thumb.source, bgra(&thumb), replies),
        (ThumbFrom::Made, &[1, 2, 3][..], vec![1])
    );
    // Making it fails: the smaller one will do.
    q.want(key("b"), "B".into(), false, waiter("tab1", 2, 2));
    let task = q.next(false).unwrap();
    q.finish(
        &task.key,
        Outcome::Smaller {
            pixels: px(&[9]),
            ms: 1.0,
        },
    );
    let make = q.next(true).unwrap();
    let (thumb, _) = q.finish(&make.key, Outcome::Nothing { lasting: true }).unwrap();
    assert_eq!(
        (thumb.pixels.is_some(), thumb.source, bgra(&thumb)),
        (true, ThumbFrom::Cache, &[9][..])
    );
    assert!(q.memory.get(&key("b")).is_some_and(|t| t.pixels.is_some()));
    // Online-only files aren't made (that would download them), and nothing's kept for later.
    q.want(key("c"), "C".into(), true, waiter("tab1", 3, 3));
    let task = q.next(false).unwrap();
    let (thumb, replies) = q
        .finish(
            &task.key,
            Outcome::Smaller {
                pixels: px(&[9]),
                ms: 1.0,
            },
        )
        .unwrap();
    assert_eq!(
        (thumb.pixels.is_some(), thumb.source, replies),
        (true, ThumbFrom::Cache, vec![3])
    );
    assert!(q.memory.get(&key("c")).is_none());
    // Nobody waits any more: not kept either, so the next tile to ask has it made.
    q.want(key("d"), "D".into(), false, waiter("tab1", 4, 4));
    let task = q.next(false).unwrap();
    q.cancel("tab1", None, 4);
    assert_eq!(
        q.finish(
            &task.key,
            Outcome::Smaller {
                pixels: px(&[9]),
                ms: 1.0
            }
        )
        .map(|(_, r)| r),
        Some(vec![])
    );
    assert!(q.memory.get(&key("d")).is_none());
}

#[test]
fn tells_smaller_cached_sizes_from_small_pictures() {
    // Windows' 32 and 256 px versions, for a 120 px tile and a 320 px one.
    assert!(from_smaller_size(32, 20, 120) && from_smaller_size(256, 160, 320) && from_smaller_size(60, 96, 120));
    // What was asked for, and pictures that are that small themselves.
    assert!(!from_smaller_size(120, 75, 120) && !from_smaller_size(200, 150, 320) && !from_smaller_size(96, 60, 96));
}

#[test]
fn online_only_files_are_only_looked_up() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), true, waiter("tab1", 1, 1));
    let task = q.next(true).unwrap();
    let (thumb, replies) = q.finish(&task.key, Outcome::NotCached).unwrap();
    assert_eq!(
        (thumb.pixels.is_some(), thumb.lasting, replies),
        (false, false, vec![1])
    );
    // Not remembered: once the file is downloaded (or Windows has its thumbnail), it's asked again.
    assert!(q.memory.get(&key("a")).is_none());
    // Someone who may download it (the same file, not online-only any more) gets it made.
    q.want(key("a"), "A".into(), true, waiter("tab1", 2, 2));
    q.want(key("a"), "A".into(), false, waiter("tab1", 3, 3));
    let task = q.next(true).unwrap();
    assert!(q.finish(&task.key, Outcome::NotCached).is_none());
}

#[test]
fn remembers_files_without_thumbnails_unless_it_may_work_later() {
    let mut q: Queue<u32> = Queue::new(1 << 20);
    q.want(key("a"), "A".into(), false, waiter("tab1", 1, 1));
    let task = q.next(true).unwrap();
    let (none, _) = q.finish(&task.key, Outcome::Nothing { lasting: true }).unwrap();
    assert!(none.lasting && q.memory.get(&key("a")).unwrap().pixels.is_none());
    q.want(key("b"), "B".into(), false, waiter("tab1", 2, 2));
    let task = q.next(true).unwrap();
    let (none, _) = q.finish(&task.key, Outcome::Nothing { lasting: false }).unwrap();
    assert!(!none.lasting && q.memory.get(&key("b")).is_none());
}

#[test]
fn memory_drops_the_least_recently_used() {
    let thumb = |n: usize| Arc::new(Thumb::found(px(&vec![0; n]), ThumbFrom::Made, 0.0));
    let mut memory = Memory::new(3 * (100 + 128));
    memory.put(key("a"), thumb(100));
    memory.put(key("b"), thumb(100));
    memory.put(key("c"), thumb(100));
    assert!(memory.get(&key("a")).is_some());
    memory.put(key("d"), thumb(100));
    assert!(memory.get(&key("b")).is_none(), "b was used least recently");
    assert!(memory.get(&key("a")).is_some() && memory.get(&key("c")).is_some() && memory.get(&key("d")).is_some());
    assert_eq!(memory.bytes, 3 * 228);
    // Replacing an entry doesn't count it twice.
    memory.put(key("a"), thumb(10));
    assert_eq!(memory.bytes, 2 * 228 + 138);
}

#[test]
fn memory_lets_go_of_what_nobody_asked_for_since_the_time_before() {
    let thumb = || Arc::new(Thumb::found(px(&[0; 100]), ThumbFrom::Made, 0.0));
    let mut memory = Memory::new(1 << 20);
    memory.put(key("a"), thumb());
    memory.put(key("b"), thumb());
    // Both came since the last time (there was none): they stay.
    assert!(memory.let_go_unused().is_empty());
    assert!(memory.get(&key("a")).is_some());
    memory.put(key("c"), thumb());
    // b was not asked for since: it goes, with what it cost. a was, and c is new.
    assert_eq!(memory.let_go_unused().len(), 1);
    assert_eq!(memory.bytes, 2 * 228);
    assert!(memory.map.contains_key(&key("a")) && memory.map.contains_key(&key("c")));
    assert!(!memory.map.contains_key(&key("b")));
    // Nobody asked for anything since: nothing is left, and nothing is counted.
    assert_eq!(memory.let_go_unused().len(), 2);
    assert_eq!((memory.bytes, memory.map.len(), memory.order.len()), (0, 0, 0));
    // What comes after that is kept as before.
    memory.put(key("d"), thumb());
    assert!(memory.let_go_unused().is_empty() && memory.get(&key("d")).is_some());
}

#[test]
fn answers_share_the_pixels_and_say_where_they_came_from() {
    let thumb = Thumb::found(px(&[1, 2, 3, 255]), ThumbFrom::Made, 2.5);
    let answer = thumb.answer(ThumbFrom::Memory);
    assert_eq!((answer.from, answer.ms, answer.lasting), (ThumbFrom::Memory, 2.5, true));
    assert!(
        Arc::ptr_eq(answer.pixels.as_ref().unwrap(), thumb.pixels.as_ref().unwrap()),
        "shared, not copied"
    );
    // None yet: the window asks again next time.
    let none = Thumb::none(false).answer(ThumbFrom::Cache);
    assert!(none.pixels.is_none() && !none.lasting);
}

#[test]
fn straightens_alpha() {
    // No alpha at all: opaque.
    let mut none = vec![10, 20, 30, 0, 40, 50, 60, 0];
    straighten_alpha(&mut none);
    assert_eq!(none, [10, 20, 30, 255, 40, 50, 60, 255]);
    // Premultiplied: colors divided back out.
    let mut pre = vec![64, 32, 0, 128, 0, 0, 0, 0, 255, 255, 255, 255];
    straighten_alpha(&mut pre);
    assert_eq!(pre, [128, 64, 0, 128, 0, 0, 0, 0, 255, 255, 255, 255]);
    // Already straight (a color above its alpha): left alone.
    let mut straight = vec![200, 10, 10, 100];
    straighten_alpha(&mut straight);
    assert_eq!(straight, [200, 10, 10, 100]);
}

/// What only a password opens leaves no picture in Windows' thumbnail cache, which is on the disk.
#[test]
fn a_thumbnail_of_a_password_protected_file_is_not_in_windows_cache() {
    win::init_thread(false);
    // What this process extracted goes when the last test with one of these ends: not before this one does.
    let _kept = extract::testing::Scratch::new("protected-thumbnail");
    let folder = extract::new_folder(Extraction::Protected).unwrap();
    let picture = folder.join("a.png");
    std::fs::write(&picture, png(300, [200, 30, 30, 255])).unwrap();
    let made = win::outcome(&picture, 96, false);
    let Outcome::Found { pixels, .. } = made else {
        panic!("no thumbnail: {made:?}")
    };
    assert_eq!((pixels.width, pixels.height), (96, 96));
    let looked_up = win::outcome(&picture, 96, true);
    assert!(matches!(looked_up, Outcome::NotCached), "{looked_up:?}");
    extract::remove_tree(&folder);
}

/// Windows' answers for real files: a wallpaper Windows ships (made once, then from its cache), and
/// files that have no thumbnail.
#[test]
fn reads_windows_thumbnails() {
    win::init_thread(false);
    let wallpaper = r"C:\Windows\Web\Wallpaper\Windows\img0.jpg";
    if Path::new(wallpaper).exists() {
        let made = win::outcome(Path::new(wallpaper), 96, false);
        let Outcome::Found { pixels, .. } = made else {
            panic!("no thumbnail of {wallpaper}: {made:?}")
        };
        let (width, height) = (pixels.width, pixels.height);
        assert!(width == 96 && (40..=96).contains(&height), "{width}x{height}");
        assert_eq!(pixels.bgra.len(), (width * height * 4) as usize);
        assert!(
            matches!(win::outcome(Path::new(wallpaper), 96, true), Outcome::Found { .. }),
            "cached now"
        );
    }
    assert!(matches!(
        win::outcome(Path::new(r"C:\Windows\win.ini"), 96, false),
        Outcome::Nothing { lasting: true }
    ));
    // Only photo types are made in this process; text files have no handler, nameless ones no type.
    assert!(
        !win::photo_provider(Path::new(r"C:\Windows\win.ini"))
            && !win::photo_provider(Path::new(r"C:\Windows\no-extension"))
    );
    assert!(matches!(
        win::outcome(Path::new(r"C:\no\such\file.jpg"), 96, true),
        Outcome::Nothing { lasting: true }
    ));
}

/// A file's item is made from its folder's item, which the thread keeps while the files it is asked about are in that
/// folder: the item is the file's all the same, in the folder it was last asked about and in another one.
#[test]
fn a_files_item_made_from_its_folders_is_the_files() {
    win::init_thread(false);
    // By its long path, as Windows gives paths back.
    let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
    let temp = Path::new(temp.to_str().unwrap().trim_start_matches(r"\\?\")).to_owned();
    let dir = temp.join(format!("glint-thumbs-items-{}", std::process::id()));
    let (here, there) = (dir.join("here"), dir.join("there"));
    std::fs::create_dir_all(&here).unwrap();
    std::fs::create_dir_all(&there).unwrap();
    let files = [
        here.join("one.jpg"),
        here.join("two.jpg"),
        there.join("one.jpg"),
        here.join("one.jpg"),
    ];
    for file in &files {
        std::fs::write(file, "").unwrap();
    }
    let found: Vec<_> = files
        .iter()
        .map(|file| win::item_at(file).ok().and_then(|item| item.file_system_path()))
        .collect();
    let missing = win::item_at(&here.join("none.jpg")).is_err();
    let in_no_folder = win::item_at(&dir.join("nowhere").join("one.jpg")).is_err();
    // A folder that goes while its item is kept: what is asked about next is found where it is.
    std::fs::remove_dir_all(&here).unwrap();
    let gone = win::item_at(&here.join("one.jpg")).is_err();
    let elsewhere = win::item_at(&there.join("one.jpg"))
        .ok()
        .and_then(|item| item.file_system_path());
    // A drive has no folder to be made from.
    let drive = win::item_at(Path::new(r"C:\"))
        .ok()
        .and_then(|item| item.file_system_path());
    let _ = std::fs::remove_dir_all(&dir);
    for (file, found) in files.iter().zip(found) {
        let found = found.unwrap();
        assert!(
            found.as_os_str().eq_ignore_ascii_case(file.as_os_str()),
            "{found:?} for {file:?}"
        );
    }
    assert!(missing && in_no_folder && gone);
    assert!(
        elsewhere
            .unwrap()
            .as_os_str()
            .eq_ignore_ascii_case(there.join("one.jpg").as_os_str())
    );
    assert_eq!(drive.as_deref(), Some(Path::new(r"C:\")));
}

/// The first lookup of a run has no other beside it, and the ones after it don't wait for each other.
#[test]
fn the_first_lookup_is_made_alone_and_the_rest_together() {
    use std::sync::mpsc::channel;
    use std::time::Duration;
    let first = Arc::new(win::First::new());
    let (begun, has_begun) = channel();
    let (go_on, may_go_on) = channel::<()>();
    let (others_in, other_is_in) = channel();
    let one = {
        let first = first.clone();
        std::thread::spawn(move || {
            first.alone(|| {
                begun.send(()).unwrap();
                may_go_on.recv().unwrap();
            });
        })
    };
    has_begun.recv().unwrap();
    let others: Vec<_> = (0..3)
        .map(|n| {
            let (first, others_in) = (first.clone(), others_in.clone());
            std::thread::spawn(move || first.alone(|| others_in.send(n).unwrap()))
        })
        .collect();
    assert!(
        other_is_in.recv_timeout(Duration::from_millis(150)).is_err(),
        "the first one is still at it"
    );
    go_on.send(()).unwrap();
    one.join().unwrap();
    for other in others {
        other.join().unwrap();
    }
    assert_eq!(other_is_in.try_iter().count(), 3);
    // After the first, one that takes long holds up no other.
    let (begun, has_begun) = channel();
    let (go_on, may_go_on) = channel::<()>();
    let slow = {
        let first = first.clone();
        std::thread::spawn(move || {
            first.alone(|| {
                begun.send(()).unwrap();
                may_go_on.recv().unwrap();
            });
        })
    };
    has_begun.recv().unwrap();
    let (quick_done, quick_is_done) = channel();
    let quick = {
        let first = first.clone();
        std::thread::spawn(move || quick_done.send(first.alone(|| 7)).unwrap())
    };
    let beside = quick_is_done.recv_timeout(Duration::from_secs(20));
    go_on.send(()).unwrap();
    slow.join().unwrap();
    quick.join().unwrap();
    assert_eq!(beside, Ok(7));
}

/// A first lookup that doesn't come back, as of a folder on a network that doesn't answer, holds the others up for a
/// moment only, and once: after one has waited that long for it, none waits again.
#[test]
fn the_others_go_on_when_the_first_lookup_takes_too_long() {
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};
    let first = Arc::new(win::First::new());
    let (begun, has_begun) = channel();
    let (go_on, may_go_on) = channel::<()>();
    let stuck = {
        let first = first.clone();
        std::thread::spawn(move || {
            first.alone(|| {
                begun.send(()).unwrap();
                may_go_on.recv().unwrap();
            });
        })
    };
    has_begun.recv().unwrap();
    let asked = Instant::now();
    assert_eq!(first.alone(|| 7), 7);
    let waited = asked.elapsed();
    let asked = Instant::now();
    assert_eq!(first.alone(|| 8), 8);
    let waited_again = asked.elapsed();
    go_on.send(()).unwrap();
    stuck.join().unwrap();
    assert!(waited + Duration::from_millis(20) >= win::First::LONGEST, "{waited:?}");
    assert!(waited_again < win::First::LONGEST / 2, "{waited_again:?}");
}

/// A first lookup that panics (its thread goes on: `settle` catches it) leaves the next one to be the first.
#[test]
fn a_first_lookup_that_panics_holds_up_none_after_it() {
    use std::sync::atomic::Ordering;
    let first = win::First::new();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| first.alone(|| panic!("a bug"))));
    assert!(panicked.is_err());
    assert!(!first.done.load(Ordering::Acquire));
    assert_eq!(first.alone(|| 7), 7);
    assert!(first.done.load(Ordering::Acquire));
    assert_eq!(first.alone(|| 8), 8);
}

/// A program that is gone can leave its thumbnail handler behind, which then shows nothing of any file.
#[test]
fn what_windows_handler_fails_to_show_glint_shows_itself() {
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::UI::Shell::WTS_E_EXTRACTIONTIMEDOUT;
    let dir = extract::testing::Scratch::new("thumbs-handler");
    let file = |name: &str, bytes: &[u8]| {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let document = file("poster.psd", &own::testing::document());
    let at_once = std::time::Duration::ZERO;
    let Outcome::Found { pixels, .. } = win::without_handler(&document, 20, E_FAIL, at_once) else {
        panic!("Glint reads it");
    };
    assert_eq!((pixels.width, pixels.height), (20, 10));
    let lasting = |path: &Path, code, seconds| {
        let took = std::time::Duration::from_secs(seconds);
        match win::without_handler(path, 96, code, took) {
            Outcome::Nothing { lasting } => lasting,
            other => panic!("{other:?}"),
        }
    };
    let (broken, text) = (file("broken.psd", b"8BPS"), file("notes.txt", b"8BPS"));
    for nothing in [&broken, &text] {
        assert!(lasting(nothing, E_FAIL, 0), "{nothing:?}");
        assert!(!lasting(nothing, WTS_E_EXTRACTIONTIMEDOUT, 0), "{nothing:?}");
        // One that waited behind others may be read the next time.
        assert!(!lasting(nothing, E_FAIL, 9), "{nothing:?}");
    }
}

#[test]
fn windows_is_not_asked_for_a_video_in_typescript() {
    let folder = crate::testing::Scratch::new("thumbs-typescript");
    let is_source = |name: &str, bytes: &[u8]| {
        let path = folder.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        win::is_source(&path)
    };
    // A recording comes in packets of 188 bytes that begin with a G.
    let recording = [&b"G\x40\x00\x10\x00"[..], &[0xFF; 183]].concat().repeat(9);
    assert!(is_source("main.ts", b"export {};") && is_source("MAIN.MTS", b"") && !is_source("show.ts", &recording));
    assert!(!is_source("notes.txt", b"export {};") && !win::is_source(&folder.path().join("gone.ts")));
}

/// Not every PC has Windows' codec for them, and some have another picture's name.
#[test]
fn an_avif_is_shown_where_windows_has_no_codec_for_it() {
    use crate::avif::testing::{BY_WINDOWS, QUARTERS, quarters};
    use windows::Win32::Foundation::E_FAIL;
    win::init_thread(false);
    let without_handler = |path: &Path| win::without_handler(path, 24, E_FAIL, std::time::Duration::ZERO);
    let folder = crate::testing::Scratch::new("thumbs-avif");
    for name in ["photo.avif", "PHOTO.AVIF", "photo.jpg", "photo.webp"] {
        let path = folder.path().join(name);
        std::fs::write(&path, QUARTERS).unwrap();
        // As it is shown here, with the codec or without it, and without it.
        for made in [win::outcome(&path, 24, false), without_handler(&path)] {
            let Outcome::Found { pixels, .. } = made else {
                panic!("{name}: {made:?}");
            };
            assert_eq!((pixels.width, pixels.height), (24, 16), "{name}");
            assert_eq!(quarters(&pixels, BY_WINDOWS), "rgby", "{name}");
        }
    }
    let text = folder.path().join("notes.txt");
    std::fs::write(&text, QUARTERS).unwrap();
    let made = without_handler(&text);
    assert!(matches!(made, Outcome::Nothing { lasting: true }), "{made:?}");
}

/// Windows' codec shows 10 bits too bright and fills what is see-through. Its cache is asked for neither.
#[test]
fn an_avif_that_windows_gets_wrong_is_shown_as_it_is() {
    use crate::avif::testing::{SEE_THROUGH, TEN_BITS, quarters};
    win::init_thread(false);
    let folder = crate::testing::Scratch::new("thumbs-avif-colors");
    let thumbnail = |name: &str, file: &[u8]| {
        let path = folder.path().join(name);
        std::fs::write(&path, file).unwrap();
        // Windows makes its own where it has the codec, and keeps that.
        let _ = win::from_shell(&path, 24, false);
        let looked = win::outcome(&path, 24, true);
        assert!(matches!(looked, Outcome::NotCached), "{name}: {looked:?}");
        match win::outcome(&path, 24, false) {
            Outcome::Found { pixels, .. } => pixels,
            other => panic!("{name}: {other:?}"),
        }
    };
    assert_eq!(quarters(&thumbnail("ten bits.avif", TEN_BITS), 2), "rgby");
    let half = thumbnail("HALF.AVIF", SEE_THROUGH);
    assert_eq!((half.width, half.height), (24, 16));
    let alpha = |x: usize| half.bgra.as_chunks::<4>().0[8 * 24 + x][3];
    assert_eq!((alpha(4), alpha(20)), (255, 0));
}

#[test]
fn draws_a_pdfs_first_page() {
    let pdf = crate::testing::pdf_page((200, 100), "0 0 1 rg 20 20 160 60 re f");
    let dir = std::env::temp_dir().join(format!("glint-thumbs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("page.pdf");
    std::fs::write(&path, pdf).unwrap();
    let page = win::pdf_page(&path, 96);
    // An Illustrator drawing is a PDF by another name.
    let drawing = dir.join("page.ai");
    std::fs::copy(&path, &drawing).unwrap();
    let drawing = win::pdf_page(&drawing, 96);
    let missing = win::pdf_page(&dir.join("nope.pdf"), 96);
    let _ = std::fs::remove_dir_all(&dir);
    let page = page.unwrap();
    assert_eq!(drawing.unwrap().bgra, page.bgra);
    // The long side at the size asked, the shape kept, whatever the display's scale.
    let (width, height) = (page.width as usize, page.height as usize);
    assert_eq!((width, height), (96, 48));
    assert_eq!(page.bgra.len(), width * height * 4);
    let pixel = |x: usize, y: usize| &page.bgra[(y * width + x) * 4..][..4];
    // The page is white, the rectangle on it blue (BGRA, opaque).
    assert_eq!(pixel(2, 2), [255, 255, 255, 255]);
    let middle = pixel(48, 24);
    assert!(
        middle[0] > 200 && middle[1] < 60 && middle[2] < 60 && middle[3] == 255,
        "{middle:?}"
    );
    assert!(missing.is_err());
}

/// A request's key holds the file's time and size exactly as its listing gives them, so a file whose size or time
/// changed by a unit asks for a new thumbnail. They went through f64, which can't hold every size: 2^53 + 1 bytes
/// became 2^53, so a file growing from one to the other kept its old thumbnail.
#[test]
fn a_request_keys_the_files_time_and_size_exactly() {
    let big = (1u64 << 53) + 1;
    let key = Key::of("C:\\Films\\Big.MKV", 4096, i64::MAX - 1, big);
    assert_eq!(key.bytes, big);
    assert_eq!(key.modified, i64::MAX - 1);
    assert_ne!(key, Key::of("C:\\Films\\Big.MKV", 4096, i64::MAX - 1, big - 1));
    assert_eq!((key.path.as_str(), key.size), ("c:\\films\\big.mkv", 1024));
}
