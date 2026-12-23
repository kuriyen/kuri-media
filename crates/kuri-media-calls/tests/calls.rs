//! What a call does as people ring, answer, come and go, with a host that
//! keeps some apart and a clock that is moved by hand.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kuri_media_calls::api::*;
use kuri_media_calls::{
    Asked, CallId, Calls, Code, Dot, Fault, GONE_AFTER, Host, Limits, MAX_TOLD, Past, RING, SeatId,
};

#[derive(Default)]
struct Home {
    /// Pairs that may not be in one call.
    kept: Mutex<Vec<(&'static str, &'static str)>>,
    /// Who has part in `family`.
    family: Vec<&'static str>,
    past: Mutex<Vec<Past>>,
    /// The devices that are in a call no longer.
    out: Mutex<Vec<String>>,
}

impl Host for Home {
    fn apart<'a>(&'a self, there: &'a [Dot], new: &'a [Dot]) -> Asked<'a, Option<(Dot, Dot)>> {
        Box::pin(async move {
            if let Some(nobody) = new.iter().find(|d| d.as_str() == "nobody") {
                return Ok(Some((nobody.clone(), nobody.clone())));
            }
            let kept = self.kept.lock().unwrap();
            for a in new {
                for b in there.iter().chain(new) {
                    let pair = |x: &str, y: &str| a.as_str() == x && b.as_str() == y;
                    if kept.iter().any(|(x, y)| pair(x, y) || pair(y, x)) {
                        return Ok(Some((a.clone(), b.clone())));
                    }
                }
            }
            Ok(None)
        })
    }

    fn welcome<'a>(&'a self, about: &'a str, dot: &'a Dot) -> Asked<'a, bool> {
        Box::pin(async move { Ok(about == "family" && self.family.contains(&dot.as_str())) })
    }

    fn out(&self, call: &CallId, dot: &Dot, seat: &SeatId) {
        let out = format!("{call} {dot} {seat}");
        self.out.lock().unwrap().push(out);
    }

    fn over(&self, past: Past) {
        self.past.lock().unwrap().push(past);
    }
}

struct Here {
    calls: Calls,
    home: Arc<Home>,
    clock: Arc<AtomicU64>,
}

fn here() -> Here {
    let home = Arc::new(Home {
        family: vec!["ana", "bo", "cy", "di", "ed"],
        ..Home::default()
    });
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let time = clock.clone();
    let calls = Calls::new(home.clone(), Limits::default(), "a", move || {
        time.load(Ordering::Relaxed)
    });
    Here { calls, home, clock }
}

fn dot(name: &str) -> Dot {
    name.parse().unwrap()
}

fn dots(names: &[&str]) -> Vec<Dot> {
    names.iter().map(|n| dot(n)).collect()
}

fn code<T: std::fmt::Debug>(refused: Result<T, Fault>) -> Code {
    refused.unwrap_err().code
}

/// What each is, in the order they came.
fn states(call: &CallView) -> Vec<(&str, State)> {
    let parties = call.parties.iter();
    parties.map(|p| (p.dot.as_str(), p.state)).collect()
}

impl Here {
    fn pass(&self, time: Duration) {
        let time = time.as_millis() as u64;
        self.clock.fetch_add(time, Ordering::Relaxed);
    }

    /// `by` rings these from a device called after them.
    async fn start(&self, by: &str, ring: &[&str]) -> Result<CallView, Fault> {
        let ask = Start {
            call: "c".parse().unwrap(),
            seat: by.parse().unwrap(),
            ring: dots(ring),
            about: None,
            stays: false,
        };
        self.calls.start(&dot(by), ask).await
    }

    async fn meet(&self, by: &str) -> Result<CallView, Fault> {
        let ask = Start {
            call: "m".parse().unwrap(),
            seat: by.parse().unwrap(),
            ring: vec![],
            about: Some("family".into()),
            stays: true,
        };
        self.calls.start(&dot(by), ask).await
    }

    async fn join(&self, who: &str, call: &str, seat: &str) -> Result<CallView, Fault> {
        let ask = Join {
            call: call.parse().unwrap(),
            seat: seat.parse().unwrap(),
        };
        self.calls.join(&dot(who), ask).await
    }

    fn leave(&self, who: &str, call: &str, seat: &str) -> CallView {
        let ask = Leave {
            call: call.parse().unwrap(),
            seat: seat.parse().unwrap(),
        };
        self.calls.leave(&dot(who), &ask).unwrap()
    }

    fn stay(&self, who: &str, call: &str, shows: Shows) -> Result<CallView, Fault> {
        let ask = Stay {
            call: call.parse().unwrap(),
            seat: who.parse().unwrap(),
            shows,
        };
        self.calls.stay(&dot(who), &ask)
    }

    async fn ring(&self, who: &str, call: &str, whom: &[&str]) -> Result<CallView, Fault> {
        let ask = Ring {
            call: call.parse().unwrap(),
            dots: dots(whom),
        };
        self.calls.ring(&dot(who), ask).await
    }

    fn remove(&self, who: &str, call: &str, whom: &str) -> Result<CallView, Fault> {
        let ask = Remove {
            call: call.parse().unwrap(),
            dot: dot(whom),
        };
        self.calls.remove(&dot(who), &ask)
    }

    async fn look(&self, who: &str, call: &str) -> Result<CallView, Fault> {
        let call = call.parse().unwrap();
        self.calls.look(&dot(who), &Look { call }).await
    }

    fn tell(&self, who: &str, to: &str, what: &str) -> Result<(), Fault> {
        let ask = Tell {
            call: "c".parse().unwrap(),
            seat: who.parse().unwrap(),
            to: to.parse().unwrap(),
            what: what.into(),
        };
        self.calls.tell(&dot(who), ask)
    }

    fn past(&self) -> Vec<Past> {
        std::mem::take(&mut self.home.past.lock().unwrap())
    }
}

#[tokio::test]
async fn one_rings_another_who_answers_and_goes() {
    let h = here();
    let call = h.start("ana", &["bo"]).await.unwrap();
    assert_eq!(states(&call), [("ana", State::In), ("bo", State::Ringing)]);
    assert_eq!(call.keeper, Some(dot("ana")));
    // Sent again, it is the same call.
    assert_eq!(h.start("ana", &["bo"]).await.unwrap(), call);
    assert_eq!(code(h.start("cy", &["bo"]).await), Code::Conflict);
    // Nobody else knows of it.
    assert_eq!(code(h.look("cy", "c").await), Code::NotFound);
    assert_eq!(code(h.join("cy", "c", "cy").await), Code::NotFound);

    h.pass(Duration::from_secs(5));
    let call = h.join("bo", "c", "bo").await.unwrap();
    assert_eq!(states(&call)[1], ("bo", State::In));
    assert!(h.past().is_empty());

    // With one of two gone, it is over for both.
    h.pass(Duration::from_secs(30));
    let call = h.leave("bo", "c", "bo");
    assert_eq!(states(&call), [("ana", State::Left), ("bo", State::Left)]);
    assert!(call.ended_at.is_some() && call.keeper.is_none());
    let past = h.past();
    assert_eq!(past.len(), 1);
    assert_eq!(past[0].ended_at - past[0].started_at, 35_000);
    assert_eq!(
        past[0].parties,
        [
            (dot("ana"), State::Left, 35_000),
            (dot("bo"), State::Left, 30_000)
        ]
    );
    assert_eq!(code(h.join("bo", "c", "bo").await), Code::Over);
    // It can be looked at for a while, and is told of once.
    assert_eq!(h.look("ana", "c").await.unwrap(), call);
    h.pass(Duration::from_secs(60));
    assert_eq!(code(h.look("ana", "c").await), Code::NotFound);
    assert!(h.past().is_empty());
}

#[tokio::test]
async fn whoever_does_not_answer_ends_it() {
    let h = here();
    h.start("ana", &["bo"]).await.unwrap();
    let decline = Decline {
        call: "c".parse().unwrap(),
    };
    let call = h.calls.decline(&dot("bo"), &decline).unwrap();
    assert_eq!(
        states(&call),
        [("ana", State::Left), ("bo", State::Declined)]
    );
    assert_eq!(h.past().len(), 1);

    // Nobody says anything at all: it ends when the ringing does, whenever
    // someone next looks.
    let h = here();
    let call = h.start("ana", &["bo", "cy"]).await.unwrap();
    h.pass(RING - Duration::from_secs(1));
    h.stay("ana", "c", Shows::default()).unwrap();
    h.pass(Duration::from_secs(11));
    let over = h.look("ana", "c").await.unwrap();
    assert_eq!(over.ended_at, Some(call.started_at + 45_000));
    let missed = [("bo", State::Missed), ("cy", State::Missed)];
    assert_eq!(states(&over)[1..], missed);

    // Whoever rang hangs up.
    let h = here();
    h.start("ana", &["bo"]).await.unwrap();
    let over = h.leave("ana", "c", "ana");
    assert_eq!(states(&over), [("ana", State::Left), ("bo", State::Missed)]);

    // One declines, and may still come while another rings.
    let h = here();
    h.start("ana", &["bo", "cy"]).await.unwrap();
    let call = h.calls.decline(&dot("bo"), &decline).unwrap();
    assert_eq!(call.ended_at, None);
    h.join("bo", "c", "bo").await.unwrap();
}

#[tokio::test]
async fn a_device_that_says_nothing_is_gone() {
    let h = here();
    h.start("ana", &["bo"]).await.unwrap();
    h.join("bo", "c", "bo").await.unwrap();
    h.join("bo", "c", "laptop").await.unwrap();
    for _ in 0..4 {
        h.pass(GONE_AFTER / 3);
        h.stay("ana", "c", Shows::default()).unwrap();
        h.stay("bo", "c", Shows::default()).unwrap();
    }
    // The laptop went to sleep, and the call goes on without it.
    let call = h.look("ana", "c").await.unwrap();
    assert_eq!(call.parties[1].seats.len(), 1);
    assert_eq!(call.ended_at, None);
    // Then the phone lost its network. It was there until it was last heard.
    h.pass(GONE_AFTER / 3);
    h.stay("ana", "c", Shows::default()).unwrap();
    h.pass(GONE_AFTER * 2 / 3);
    assert_eq!(code(h.stay("bo", "c", Shows::default())), Code::Over);
    let past = h.past().remove(0);
    assert_eq!(past.parties[1], (dot("bo"), State::Left, 60_000));
    assert_eq!(past.ended_at - past.started_at, 105_000);
}

#[tokio::test]
async fn a_dot_answers_once_and_sits_down_with_several_devices() {
    let h = here();
    h.start("ana", &["bo"]).await.unwrap();
    for seat in ["phone", "phone", "laptop", "tablet"] {
        h.join("bo", "c", seat).await.unwrap();
    }
    assert_eq!(code(h.join("bo", "c", "watch").await), Code::TooMany);
    // A seat is its device's.
    assert_eq!(code(h.join("bo", "c", "ana").await), Code::Conflict);
    h.leave("bo", "c", "phone");
    let call = h.leave("bo", "c", "laptop");
    assert_eq!(call.parties[1].state, State::In);
    // One that is another's is not taken out, nor is one said to be there.
    let same = h.leave("bo", "c", "ana");
    assert_eq!(same.parties[0].state, State::In);
    let ask = Stay {
        call: "c".parse().unwrap(),
        seat: "ana".parse().unwrap(),
        shows: Shows::default(),
    };
    assert_eq!(code(h.calls.stay(&dot("bo"), &ask)), Code::NotAllowed);
    assert!(h.leave("bo", "c", "tablet").ended_at.is_some());
}

#[tokio::test]
async fn nobody_is_in_a_call_with_someone_they_are_kept_from() {
    let h = here();
    *h.home.kept.lock().unwrap() = vec![("ana", "di"), ("bo", "cy")];
    assert_eq!(code(h.start("ana", &["di"]).await), Code::Unreachable);
    assert_eq!(code(h.start("ana", &["nobody"]).await), Code::Unreachable);
    assert_eq!(code(h.start("ana", &["bo", "cy"]).await), Code::Unreachable);
    h.start("ana", &["bo"]).await.unwrap();
    assert_eq!(code(h.ring("ana", "c", &["cy"]).await), Code::Unreachable);
    // One who was rung and was kept from someone since does not come in.
    h.ring("ana", "c", &["ed"]).await.unwrap();
    h.home.kept.lock().unwrap().push(("ed", "ana"));
    assert_eq!(code(h.join("ed", "c", "ed").await), Code::Unreachable);
    // Only from within is anyone rung.
    assert_eq!(code(h.ring("bo", "c", &["di"]).await), Code::NotAllowed);
    assert_eq!(code(h.ring("cy", "c", &["di"]).await), Code::NotFound);
}

/// Bo and di are kept from one another, and ana from neither.
#[tokio::test]
async fn nobody_sees_that_someone_they_are_kept_from_is_in_a_call() {
    for (one, other) in [("bo", "di"), ("di", "bo")] {
        let h = here();
        h.home.kept.lock().unwrap().push(("bo", "di"));
        // Who said no, did not answer or has left still sees the call.
        h.start("ana", &[one, "cy"]).await.unwrap();
        h.join("cy", "c", "cy").await.unwrap();
        let no = Decline {
            call: "c".parse().unwrap(),
        };
        h.calls.decline(&dot(one), &no).unwrap();
        assert_eq!(code(h.ring("ana", "c", &[other]).await), Code::Unreachable);
        h.join(one, "c", one).await.unwrap();
        h.leave(one, "c", one);
        assert_eq!(code(h.ring("ana", "c", &[other]).await), Code::Unreachable);
        // Not once they were taken out.
        let out = Remove {
            call: "c".parse().unwrap(),
            dot: dot(one),
        };
        h.calls.remove(&dot("ana"), &out).unwrap();
        h.ring("ana", "c", &[other]).await.unwrap();
        assert_eq!(code(h.look(one, "c").await), Code::NotFound);
        assert_eq!(code(h.ring("ana", "c", &[one]).await), Code::Unreachable);

        // Both have part in what a meeting is about: the one who comes second
        // is not told that there is one, nor who is in it.
        h.meet("ana").await.unwrap();
        let about = List {
            about: Some("family".into()),
        };
        let sees = async |who: &str| h.calls.list(&dot(who), &about).await.unwrap().calls.len();
        assert_eq!((sees(one).await, sees(other).await), (1, 1));
        h.join(one, "m", one).await.unwrap();
        for _ in 0..2 {
            assert_eq!((sees(one).await, sees(other).await), (1, 0));
            assert_eq!(code(h.look(other, "m").await), Code::NotFound);
            assert_eq!(code(h.join(other, "m", other).await), Code::NotFound);
            assert_eq!(sees("cy").await, 1);
            h.leave(one, "m", one);
        }
    }
}

#[tokio::test]
async fn a_meeting_waits_and_lets_in_whoever_has_part_in_what_it_is_about() {
    let h = here();
    assert_eq!(code(h.meet("fay").await), Code::NotFound);
    let call = h.meet("ana").await.unwrap();
    assert_eq!((call.ended_at, call.parties.len()), (None, 1));
    let about = List {
        about: Some("family".into()),
    };
    let found = h.calls.list(&dot("bo"), &about).await.unwrap();
    assert_eq!(found.calls, std::slice::from_ref(&call));
    // It is not bo's until bo comes in.
    let own = h.calls.list(&dot("bo"), &List::default()).await.unwrap();
    assert!(own.calls.is_empty());
    assert_eq!(
        code(h.calls.list(&dot("fay"), &about).await),
        Code::NotFound
    );
    assert_eq!(code(h.join("fay", "m", "fay").await), Code::NotFound);
    assert_eq!(code(h.look("fay", "m").await), Code::NotFound);

    h.pass(Duration::from_secs(1));
    h.join("bo", "m", "bo").await.unwrap();
    // Whoever started it is gone, and who was there longest keeps it.
    h.pass(Duration::from_secs(1));
    h.join("cy", "m", "cy").await.unwrap();
    let call = h.leave("ana", "m", "ana");
    assert_eq!((call.ended_at, call.keeper), (None, Some(dot("bo"))));
    let call = h.leave("bo", "m", "bo");
    assert_eq!((call.ended_at, call.keeper), (None, Some(dot("cy"))));
    // And has it back.
    let call = h.join("ana", "m", "ana").await.unwrap();
    assert_eq!(call.keeper, Some(dot("ana")));

    for who in ["bo", "di"] {
        h.join(who, "m", who).await.unwrap();
    }
    assert_eq!(code(h.join("ed", "m", "ed").await), Code::TooMany);
    let end = End {
        call: "m".parse().unwrap(),
    };
    assert_eq!(code(h.calls.end(&dot("bo"), &end)), Code::NotAllowed);
    let call = h.calls.end(&dot("ana"), &end).unwrap();
    assert!(call.ended_at.is_some());
    // Ended again, it is ended.
    assert_eq!(h.calls.end(&dot("bo"), &end).unwrap(), call);
}

#[tokio::test]
async fn one_taken_out_stays_out() {
    let h = here();
    h.meet("ana").await.unwrap();
    h.join("bo", "m", "bo").await.unwrap();
    h.join("cy", "m", "cy").await.unwrap();
    assert_eq!(code(h.remove("bo", "m", "cy")), Code::NotAllowed);
    assert_eq!(code(h.remove("ana", "m", "ana")), Code::BadRequest);
    assert_eq!(code(h.remove("ana", "m", "di")), Code::NotFound);
    let at = h.calls.updates(&dot("bo"), None).after;
    let call = h.remove("ana", "m", "bo").unwrap();
    assert_eq!(states(&call), [("ana", State::In), ("cy", State::In)]);

    // They have part in the family, and still do not come back by themselves
    // or see it, nor are they rung by another.
    assert_eq!(code(h.join("bo", "m", "bo").await), Code::NotFound);
    assert_eq!(code(h.look("bo", "m").await), Code::NotFound);
    let about = List {
        about: Some("family".into()),
    };
    let list = h.calls.list(&dot("bo"), &about).await.unwrap();
    assert!(list.calls.is_empty());
    assert_eq!(code(h.ring("cy", "m", &["bo"]).await), Code::NotAllowed);
    let told = h.calls.updates(&dot("bo"), Some(&at)).events;
    assert!(matches!(&told[..], [Event::Gone { call, .. }] if call.as_str() == "m"));
    h.ring("ana", "m", &["bo"]).await.unwrap();
    h.join("bo", "m", "bo").await.unwrap();

    // The host has them no longer.
    h.calls.forget(&dots(&["bo", "cy", "ana"]));
    let past = h.past().remove(0);
    assert_eq!(past.parties.len(), 3);
}

#[tokio::test]
async fn what_one_device_tells_another_is_heard_by_whose_it_is() {
    let h = here();
    h.start("ana", &["bo", "cy"]).await.unwrap();
    assert_eq!(code(h.tell("ana", "bo", "hi")), Code::NotFound);
    h.join("bo", "c", "bo").await.unwrap();
    h.join("cy", "c", "cy").await.unwrap();
    let at = h.calls.updates(&dot("bo"), None).after;
    h.tell("ana", "bo", "one").unwrap();
    h.tell("ana", "bo", "two").unwrap();
    assert_eq!(code(h.tell("ana", "ana", "me")), Code::NotFound);

    let heard = |who: &str| -> Vec<String> {
        let events = h.calls.updates(&dot(who), Some(&at)).events;
        let told = events.into_iter().map(|e| match e {
            Event::Told { by, seat, what, .. } => {
                assert_eq!((by.as_str(), seat.as_str()), ("ana", "ana"));
                what
            }
            other => panic!("{other:?}"),
        });
        told.collect()
    };
    assert_eq!(heard("bo"), ["one", "two"]);
    assert!(heard("cy").is_empty() && heard("ana").is_empty());
    // It goes on after the first one alone.
    let events = h.calls.updates(&dot("bo"), Some(&at)).events;
    let Event::Told { cursor, .. } = &events[0] else {
        unreachable!()
    };
    assert_eq!(h.calls.updates(&dot("bo"), Some(cursor)).events.len(), 1);

    let long = "x".repeat(MAX_TOLD);
    assert_eq!(
        code(h.tell("ana", "cy", &format!("{long}x"))),
        Code::BadRequest
    );
    for _ in 0..4 {
        h.tell("ana", "cy", &long).unwrap();
    }
    assert_eq!(code(h.tell("bo", "cy", "x")), Code::TooMany);
    h.pass(Duration::from_secs(30));
    assert!(heard("bo").is_empty());
    h.tell("bo", "cy", "x").unwrap();
}

#[tokio::test]
async fn a_follower_is_told_of_calls_as_they_are() {
    let h = here();
    let bo = dot("bo");
    let first = h.calls.updates(&bo, None);
    assert!(first.events.is_empty());
    h.start("ana", &["bo"]).await.unwrap();
    let rung = h.calls.updates(&bo, Some(&first.after));
    let [Event::Call { call, .. }] = &rung.events[..] else {
        panic!("{:?}", rung.events)
    };
    assert_eq!(states(call)[1], ("bo", State::Ringing));
    assert!(h.calls.updates(&dot("cy"), None).events.is_empty());

    // Two changes are told as one.
    h.join("bo", "c", "bo").await.unwrap();
    let shows = Shows {
        sound: true,
        ..Shows::default()
    };
    h.stay("bo", "c", shows).unwrap();
    let news = h.calls.updates(&bo, Some(&rung.after));
    let [Event::Call { call, .. }] = &news.events[..] else {
        panic!("{:?}", news.events)
    };
    assert_eq!(call.parties[1].seats[0].shows, shows);
    // To be there still is no change.
    h.stay("bo", "c", shows).unwrap();
    let quiet = h.calls.updates(&bo, Some(&news.after));
    assert!(quiet.events.is_empty());

    // From before the process began again: as from nowhere.
    let old = Cursor("z.999".into());
    assert_eq!(h.calls.updates(&bo, Some(&old)).events.len(), 1);
    let Event::Ready { calls, .. } = h.calls.ready(&bo, Some(&old)) else {
        unreachable!()
    };
    assert_eq!(calls, ["c".parse().unwrap()]);
    h.leave("bo", "c", "bo");
    let Event::Ready { calls, .. } = h.calls.ready(&bo, None) else {
        unreachable!()
    };
    assert!(calls.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_follower_hears_of_what_time_alone_does() {
    let home = Arc::new(Home::default());
    let began = tokio::time::Instant::now();
    let clock = move || began.elapsed().as_millis() as u64;
    let calls = Arc::new(Calls::new(home, Limits::default(), "a", clock));
    let ask = Start {
        call: "c".parse().unwrap(),
        seat: "s".parse().unwrap(),
        ring: dots(&["bo"]),
        about: None,
        stays: false,
    };
    let at = calls.updates(&dot("bo"), None).after;
    let waiting = {
        let (calls, at) = (calls.clone(), at.clone());
        tokio::spawn(async move { calls.changed(&at).await })
    };
    tokio::task::yield_now().await;
    calls.start(&dot("ana"), ask).await.unwrap();
    waiting.await.unwrap();
    let rung = calls.updates(&dot("bo"), Some(&at));
    assert_eq!(rung.events.len(), 1);

    let from = tokio::time::Instant::now();
    calls.changed(&rung.after).await;
    assert_eq!(from.elapsed().as_secs(), RING.as_secs());
    let over = calls.updates(&dot("bo"), Some(&rung.after));
    let [Event::Call { call, .. }] = &over.events[..] else {
        panic!("{:?}", over.events)
    };
    assert_eq!(states(call)[1], ("bo", State::Missed));
}

#[tokio::test]
async fn there_are_only_so_many() {
    let h = here();
    let all = h.start("ana", &["bo", "cy", "di", "ed"]).await;
    assert_eq!(code(all), Code::TooMany);
    assert_eq!(code(h.start("ana", &["ana"]).await), Code::BadRequest);
    h.start("ana", &["bo", "cy"]).await.unwrap();
    assert_eq!(code(h.ring("ana", "c", &["di", "ed"]).await), Code::TooMany);
    h.ring("ana", "c", &["di", "di", "bo"]).await.unwrap();
    for i in 0..4 {
        let ask = Start {
            call: format!("n{i}").parse().unwrap(),
            seat: "s".parse().unwrap(),
            ring: vec![],
            about: None,
            stays: true,
        };
        let started = h.calls.start(&dot("ana"), ask).await;
        match i {
            3 => assert_eq!(code(started), Code::TooMany),
            _ => assert_eq!(started.unwrap().ended_at, None),
        }
    }
}

#[test]
fn what_is_asked_and_told_reads_as_it_is_written() {
    let start: Start = serde_json::from_str(r#"{"call":"c","seat":"s","ring":["bo"]}"#).unwrap();
    assert!(!start.stays && start.about.is_none());
    for bad in [
        r#"{"call":"c c","seat":"s"}"#,
        r#"{"call":"c","seat":"s","loud":true}"#,
        r#"{"call":"c"}"#,
    ] {
        assert!(serde_json::from_str::<Start>(bad).is_err(), "{bad}");
    }
    let told = Event::Told {
        call: "c".parse().unwrap(),
        by: dot("ana"),
        seat: "s".parse().unwrap(),
        to: "t".parse().unwrap(),
        what: "x".into(),
        cursor: Cursor("a.1".into()),
    };
    let text = serde_json::to_string(&told).unwrap();
    assert_eq!(
        text,
        r#"{"event":"told","call":"c","by":"ana","seat":"s","to":"t","what":"x","cursor":"a.1"}"#
    );
    assert_eq!(serde_json::from_str::<Event>(&text).unwrap(), told);
}

#[tokio::test]
async fn the_host_is_told_of_every_device_that_is_out() {
    let h = here();
    let out = || {
        let mut out = std::mem::take(&mut *h.home.out.lock().unwrap());
        out.sort();
        out
    };
    let sits = |who: &str, seat: &str| {
        let (call, seat) = ("m".parse().unwrap(), seat.parse().unwrap());
        h.calls.sits(&call, &dot(who), &seat)
    };
    h.meet("ana").await.unwrap();
    for (who, seat) in [("bo", "bo"), ("bo", "laptop"), ("cy", "cy"), ("di", "di")] {
        h.join(who, "m", seat).await.unwrap();
    }
    assert!(out().is_empty());
    let mut there = h.calls.dots();
    there.sort();
    assert_eq!(there, dots(&["ana", "bo", "cy", "di"]));
    // One leaves, one is taken out, one may be in no call any more.
    h.leave("bo", "m", "laptop");
    assert_eq!(out(), ["m bo laptop"]);
    assert!(sits("bo", "bo") && !sits("bo", "laptop") && !sits("cy", "bo"));
    h.remove("ana", "m", "cy").unwrap();
    assert_eq!(out(), ["m cy cy"]);
    h.calls.forget(&[dot("di")]);
    assert_eq!(out(), ["m di di"]);
    // One is not heard of, which nobody has to ask about.
    h.pass(GONE_AFTER / 2);
    h.stay("ana", "m", Shows::default()).unwrap();
    h.pass(GONE_AFTER / 2);
    h.calls.settle();
    assert_eq!(out(), ["m bo bo"]);
    // It comes back, and then it is over for all.
    h.join("bo", "m", "bo").await.unwrap();
    assert!(sits("bo", "bo"));
    let call = "m".parse().unwrap();
    h.calls.end(&dot("ana"), &End { call }).unwrap();
    assert_eq!(out(), ["m ana ana", "m bo bo"]);
    assert!(h.calls.dots().is_empty() && !sits("bo", "bo"));
    h.calls.settle();
    assert!(out().is_empty());
}

#[tokio::test]
async fn what_waits_for_a_silent_device_is_nobody_elses() {
    let h = here();
    h.start("ana", &["bo", "cy"]).await.unwrap();
    for who in ["bo", "cy"] {
        h.join(who, "c", who).await.unwrap();
    }
    let quiet = GONE_AFTER - Duration::from_secs(1);
    h.pass(quiet / 2);
    for who in ["ana", "cy"] {
        h.stay(who, "c", Shows::default()).unwrap();
    }
    h.pass(quiet / 2);
    h.tell("ana", "bo", "for bo").unwrap();
    h.pass(Duration::from_secs(2));
    // Bo's phone was silent for too long, and Cy sits down under its id.
    h.join("cy", "c", "bo").await.unwrap();
    let heard = h.calls.updates(&dot("cy"), None).events;
    let told = |e: &&Event| matches!(e, Event::Told { .. });
    assert_eq!(heard.iter().filter(told).count(), 0);
}

#[tokio::test]
async fn there_is_an_end_to_whom_one_call_rings() {
    let h = here();
    h.meet("ana").await.unwrap();
    let most = Limits::default().known;
    for n in 1..most {
        let one = format!("d{n}");
        h.ring("ana", "m", &[&one]).await.unwrap();
        h.remove("ana", "m", &one).unwrap();
    }
    assert_eq!(code(h.ring("ana", "m", &["more"]).await), Code::TooMany);
    assert_eq!(code(h.join("bo", "m", "bo").await), Code::TooMany);
    // Whoever had part in it may be rung again.
    h.ring("ana", "m", &["d1"]).await.unwrap();
}

#[tokio::test]
async fn who_is_kept_from_whom_is_not_said() {
    let h = here();
    *h.home.kept.lock().unwrap() = vec![("bo", "cy")];
    let why = h.start("ana", &["bo", "cy"]).await.unwrap_err();
    assert_eq!(why.code, Code::Unreachable);
    assert!(!why.detail.contains("bo") && !why.detail.contains("cy"));
}
