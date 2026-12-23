//! The calls that go on, and the rules of what may be done in them.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::watch;

use crate::api::{
    CallList, CallView, Cursor, Decline, End, Event, Join, Leave, List, Look, PartyView, Remove,
    Ring, SeatView, Shows, Start, State, Stay, Tell,
};
use crate::fault::{Code, Fault};
use crate::host::Host;
use crate::id::{CallId, Dot, SeatId};

/// How long someone is rung.
pub const RING: Duration = Duration::from_secs(45);

/// How long a device that says nothing is taken to be there still.
pub const GONE_AFTER: Duration = Duration::from_secs(45);

/// How long a call that is over can still be looked at.
const KEPT: Duration = Duration::from_secs(60);

/// How long a [`Tell`] waits to be heard.
const TOLD_FOR: Duration = Duration::from_secs(30);

/// The most bytes of one [`Tell`], and of all that wait for one device.
pub const MAX_TOLD: usize = 64 * 1024;
pub const MAX_WAITING: usize = 4 * MAX_TOLD;

/// The most bytes of what a call is about.
pub const MAX_ABOUT: usize = 256;

/// The most devices of one dot in one call.
pub const SEATS: usize = 3;

/// How much there may be: the host's to say, since it depends on what
/// carries picture and sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most dots in a call or being rung into it.
    pub dots: usize,
    /// The most dots that ever have part in one call, with those who left,
    /// did not answer or were taken out: who keeps a call and takes out
    /// whom they rang rings no more than these.
    pub known: usize,
    /// The most calls that go on of those one dot started.
    pub started: usize,
}

impl Default for Limits {
    /// For calls whose devices send to one another, each to every other.
    fn default() -> Limits {
        Limits {
            dots: 4,
            known: 32,
            started: 4,
        }
    }
}

/// A call that is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Past {
    pub call: CallId,
    pub about: Option<String>,
    pub by: Dot,
    pub started_at: u64,
    pub ended_at: u64,
    /// Everyone who was rung or came in, with how many milliseconds they were
    /// in it.
    pub parties: Vec<(Dot, State, u64)>,
}

/// What there is to tell a follower, and where to go on from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Updates {
    pub events: Vec<Event>,
    pub after: Cursor,
}

/// Every call of one host.
///
/// Time passes in it when it is asked something, or while someone waits in
/// [`Calls::changed`]. A host that keeps what is [`Past`] and has nobody
/// follow asks [`Calls::settle`] now and then.
pub struct Calls {
    host: Arc<dyn Host>,
    limits: Limits,
    /// Unix milliseconds.
    clock: Box<dyn Fn() -> u64 + Send + Sync>,
    /// Which calls these are: a cursor from before the process began again
    /// is of others.
    age: String,
    now: Mutex<Now>,
    changed: watch::Sender<u64>,
}

#[derive(Default)]
struct Now {
    /// Counts what changes, in all calls.
    change: u64,
    calls: HashMap<CallId, Call>,
}

struct Call {
    about: Option<String>,
    stays: bool,
    by: Dot,
    started: u64,
    ended: Option<u64>,
    /// In the order they were rung or came in.
    parties: Vec<Party>,
    told: VecDeque<Told>,
    /// Its latest change.
    change: u64,
    /// Counts whoever is new in it or being rung: see [`Calls::apart`].
    comers: u64,
}

struct Party {
    dot: Dot,
    state: State,
    /// Taken out: they see nothing more of it.
    out: bool,
    /// Rung until then.
    until: u64,
    seats: Vec<Seat>,
    /// When they last came in, and for how long they were in before.
    since: u64,
    spent: u64,
    /// The change they were taken out at.
    change: u64,
}

struct Seat {
    id: SeatId,
    shows: Shows,
    /// When it last said that it is there.
    seen: u64,
}

struct Told {
    change: u64,
    at: u64,
    by: Dot,
    seat: SeatId,
    to: SeatId,
    what: String,
}

const fn ms(d: Duration) -> u64 {
    d.as_millis() as u64
}

fn refuse<T>(code: Code, why: &str) -> Result<T, Fault> {
    Err(Fault::new(code, why))
}

impl Party {
    fn new(dot: &Dot, state: State) -> Party {
        Party {
            dot: dot.clone(),
            state,
            out: false,
            until: 0,
            seats: Vec::new(),
            since: 0,
            spent: 0,
            change: 0,
        }
    }

    fn there(&self) -> bool {
        matches!(self.state, State::In | State::Ringing)
    }

    /// Their last seat was given up at `at`.
    fn left(&mut self, at: u64) {
        self.seats.clear();
        self.spent += at.saturating_sub(self.since);
        self.state = State::Left;
    }
}

impl Call {
    fn party(&mut self, dot: &Dot) -> Option<&mut Party> {
        self.parties.iter_mut().find(|p| p.dot == *dot)
    }

    /// Whether `dot` has part in it.
    fn has(&self, dot: &Dot) -> bool {
        self.parties.iter().any(|p| p.dot == *dot && !p.out)
    }

    fn is_in(&self, dot: &Dot) -> bool {
        let mut parties = self.parties.iter();
        parties.any(|p| p.dot == *dot && p.state == State::In)
    }

    /// Everyone who sees who is in it: also who said no, did not answer or
    /// has left. Nobody comes in, or is rung, whom one of them is kept from.
    fn sees(&self) -> Vec<Dot> {
        let see = self.parties.iter().filter(|p| !p.out);
        see.map(|p| p.dot.clone()).collect()
    }

    fn there(&self) -> Vec<Dot> {
        let there = self.parties.iter().filter(|p| p.there());
        there.map(|p| p.dot.clone()).collect()
    }

    fn keeper(&self) -> Option<&Dot> {
        if self.ended.is_some() {
            return None;
        }
        let within = self.parties.iter().filter(|p| p.state == State::In);
        // Two who came in at one time: the one who is earlier in the list.
        let longest = within.min_by_key(|p| (p.dot != self.by, p.since));
        longest.map(|p| &p.dot)
    }

    /// What time alone does to it by `now`. Answers whether it changed.
    fn pass(&mut self, now: u64) -> bool {
        self.told.retain(|t| t.at + ms(TOLD_FOR) > now);
        if self.ended.is_some() {
            return false;
        }
        let mut changed = false;
        // When the last of what ended it happened.
        let mut last = 0;
        let mut silent: Vec<SeatId> = Vec::new();
        for party in &mut self.parties {
            match party.state {
                State::Ringing if party.until <= now => {
                    party.state = State::Missed;
                    last = last.max(party.until);
                    changed = true;
                }
                State::In => {
                    let seen = party.seats.iter().map(|s| s.seen).max().unwrap_or(now);
                    let gone = |s: &mut Seat| s.seen + ms(GONE_AFTER) <= now;
                    silent.extend(party.seats.extract_if(.., gone).map(|s| s.id));
                    if party.seats.is_empty() {
                        party.left(seen);
                        last = last.max(seen + ms(GONE_AFTER));
                    }
                }
                _ => {}
            }
        }
        changed |= !silent.is_empty();
        self.untell(&silent);
        changed | self.over(last.min(now))
    }

    /// Forgets what was told to these devices, which are out, and by them:
    /// another may sit down under the same id.
    fn untell(&mut self, seats: &[SeatId]) {
        let of = |t: &Told| seats.contains(&t.to) || seats.contains(&t.seat);
        self.told.retain(|t| !of(t));
    }

    /// Whether there is room for these to have part in it, besides those who
    /// have or had.
    fn knows(&self, new: &[Dot], most: usize) -> bool {
        let known = |dot: &&Dot| self.parties.iter().any(|p| p.dot == **dot);
        let new = new.iter().filter(|dot| !known(dot)).count();
        self.parties.len() + new <= most
    }

    /// Ends it at `at` if nobody is left to go on with. Answers whether it
    /// did.
    fn over(&mut self, at: u64) -> bool {
        let count = |state| self.parties.iter().filter(|p| p.state == state).count();
        let goes_on = match count(State::In) {
            0 => false,
            1 => self.stays || count(State::Ringing) > 0,
            _ => true,
        };
        if goes_on || self.ended.is_some() {
            return false;
        }
        self.end(at);
        true
    }

    fn end(&mut self, at: u64) {
        for party in &mut self.parties {
            match party.state {
                State::In => party.left(at),
                State::Ringing => party.state = State::Missed,
                _ => {}
            }
        }
        self.told.clear();
        self.ended = Some(at);
    }

    /// When time will next do something to it.
    fn due(&self) -> u64 {
        if let Some(ended) = self.ended {
            return ended + ms(KEPT);
        }
        let parties = self.parties.iter().filter_map(|p| match p.state {
            State::Ringing => Some(p.until),
            State::In => p.seats.iter().map(|s| s.seen + ms(GONE_AFTER)).min(),
            _ => None,
        });
        parties.min().unwrap_or(self.started)
    }

    fn view(&self, id: &CallId) -> CallView {
        let parties = self.parties.iter().filter(|p| !p.out);
        let parties = parties.map(|p| PartyView {
            dot: p.dot.clone(),
            state: p.state,
            seats: p
                .seats
                .iter()
                .map(|s| SeatView {
                    seat: s.id.clone(),
                    shows: s.shows,
                })
                .collect(),
        });
        CallView {
            id: id.clone(),
            about: self.about.clone(),
            stays: self.stays,
            by: self.by.clone(),
            started_at: self.started,
            keeper: self.keeper().cloned(),
            parties: parties.collect(),
            ended_at: self.ended,
        }
    }

    fn past(&self, id: &CallId, ended_at: u64) -> Past {
        Past {
            call: id.clone(),
            about: self.about.clone(),
            by: self.by.clone(),
            started_at: self.started,
            ended_at,
            parties: self
                .parties
                .iter()
                .map(|p| (p.dot.clone(), p.state, p.spent))
                .collect(),
        }
    }

    /// Rings `dot`, whatever they did before.
    fn ring(&mut self, dot: &Dot, now: u64) {
        if self.party(dot).is_none() {
            self.parties.push(Party::new(dot, State::Ringing));
        }
        let party = self.party(dot).expect("they are in the list");
        if !party.there() {
            party.state = State::Ringing;
        }
        party.out = false;
        party.until = now + ms(RING);
        self.comers += 1;
    }

    /// Sits `dot` down, if the seat is free.
    fn sit(&mut self, dot: &Dot, seat: &SeatId, now: u64) -> Result<(), Fault> {
        for party in &mut self.parties {
            if let Some(taken) = party.seats.iter_mut().find(|s| s.id == *seat) {
                if party.dot != *dot {
                    return refuse(Code::Conflict, "the seat is another's");
                }
                taken.seen = now;
                return Ok(());
            }
        }
        if self.party(dot).is_none() {
            self.parties.push(Party::new(dot, State::Left));
        }
        let party = self.party(dot).expect("they are in the list");
        if party.seats.len() >= SEATS {
            return refuse(Code::TooMany, "too many devices of one dot in the call");
        }
        party.seats.push(Seat {
            id: seat.clone(),
            shows: Shows::default(),
            seen: now,
        });
        if party.state != State::In {
            party.state = State::In;
            party.since = now;
            self.comers += 1;
        }
        Ok(())
    }
}

impl Now {
    /// Every device that is in a call.
    fn seats(&self) -> HashSet<(CallId, Dot, SeatId)> {
        let mut seats = HashSet::new();
        for (id, call) in &self.calls {
            for party in &call.parties {
                let of = |s: &Seat| (id.clone(), party.dot.clone(), s.id.clone());
                seats.extend(party.seats.iter().map(of));
            }
        }
        seats
    }

    /// Notes that a call changed.
    fn touch(&mut self, id: &CallId) {
        self.change += 1;
        if let Some(call) = self.calls.get_mut(id) {
            call.change = self.change;
        }
    }

    /// The call, if `dot` has part in it.
    fn of(&mut self, dot: &Dot, id: &CallId) -> Result<&mut Call, Fault> {
        match self.calls.get_mut(id).filter(|c| c.has(dot)) {
            Some(call) => Ok(call),
            None => refuse(Code::NotFound, "no such call"),
        }
    }

    /// The same, if it goes on.
    fn on(&mut self, dot: &Dot, id: &CallId) -> Result<&mut Call, Fault> {
        let call = self.of(dot, id)?;
        match call.ended {
            None => Ok(call),
            Some(_) => refuse(Code::Over, "the call is over"),
        }
    }

    /// The same, if `dot` keeps it.
    fn kept(&mut self, dot: &Dot, id: &CallId) -> Result<&mut Call, Fault> {
        let call = self.on(dot, id)?;
        match call.keeper() == Some(dot) {
            true => Ok(call),
            false => refuse(Code::NotAllowed, "only who keeps the call may do this"),
        }
    }
}

impl Calls {
    /// `age` is the process's own, never used before; `clock` tells Unix
    /// milliseconds.
    pub fn new(
        host: Arc<dyn Host>,
        limits: Limits,
        age: impl Into<String>,
        clock: impl Fn() -> u64 + Send + Sync + 'static,
    ) -> Calls {
        Calls {
            host,
            limits,
            clock: Box::new(clock),
            age: age.into(),
            now: Mutex::default(),
            changed: watch::channel(0).0,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Does `act` to the calls as they are by now, and says what changed: to
    /// those who follow, and to the host, of those that are over.
    fn with<T>(&self, act: impl FnOnce(&mut Now, u64) -> T) -> T {
        let time = (self.clock)();
        let mut now = self.lock();
        let before = now.change;
        let mut past = Vec::new();
        let sat = now.seats();
        let ids: Vec<CallId> = now.calls.keys().cloned().collect();
        for id in &ids {
            let call = now.calls.get_mut(id).expect("it is there");
            if call.ended.is_some_and(|at| at + ms(KEPT) <= time) {
                now.calls.remove(id);
                continue;
            }
            let ended = call.ended.is_some();
            if call.pass(time) {
                if let Some(at) = call.ended.filter(|_| !ended) {
                    past.push(call.past(id, at));
                }
                now.touch(id);
            }
        }
        let on: HashSet<CallId> = now
            .calls
            .iter()
            .filter(|(_, c)| c.ended.is_none())
            .map(|(id, _)| id.clone())
            .collect();
        let done = act(&mut now, time);
        for id in on {
            let call = &now.calls[&id];
            if let Some(at) = call.ended {
                past.push(call.past(&id, at));
            }
        }
        let change = now.change;
        let sit = now.seats();
        drop(now);
        if change != before {
            self.changed.send_replace(change);
        }
        for (call, dot, seat) in sat.difference(&sit) {
            self.host.out(call, dot, seat);
        }
        for past in past {
            self.host.over(past);
        }
        done
    }

    /// Lets the time that has passed do what it does.
    pub fn settle(&self) {
        self.with(|_, _| ());
    }

    /// Everyone who is in a call or being rung, each once: whom the host may
    /// have to [`forget`](Calls::forget).
    pub fn dots(&self) -> Vec<Dot> {
        self.with(|now, _| {
            let there: HashSet<Dot> = now.calls.values().flat_map(Call::there).collect();
            there.into_iter().collect()
        })
    }

    /// Whether this device of `dot` is in the call now.
    pub fn sits(&self, call: &CallId, dot: &Dot, seat: &SeatId) -> bool {
        self.with(|now, _| {
            let party = now.calls.get_mut(call).and_then(|c| c.party(dot));
            party.is_some_and(|p| p.seats.iter().any(|s| s.id == *seat))
        })
    }

    // ---- who may be with whom ----

    async fn apart(&self, there: &[Dot], new: &[Dot]) -> Result<(), Fault> {
        match self.host.apart(there, new).await? {
            None => Ok(()),
            Some((a, b)) if a == b => refuse(Code::Unreachable, &format!("{a} cannot be reached")),
            Some(_) => refuse(
                Code::Unreachable,
                // Not who: the asker may not know that they are kept apart.
                "two of these may not be in one call",
            ),
        }
    }

    async fn welcome(&self, about: Option<&str>, dot: &Dot) -> Result<bool, Fault> {
        match about {
            Some(about) => Ok(self.host.welcome(about, dot).await?),
            None => Ok(false),
        }
    }

    /// Whether `dot`, who has no part in a call, may see it: being kept from
    /// one of these, who have, they are not told that it is there.
    async fn may_see(&self, dot: &Dot, these: &[Dot]) -> Result<bool, Fault> {
        let apart = self.host.apart(these, std::slice::from_ref(dot)).await?;
        Ok(apart.is_none())
    }

    // ---- what is asked ----

    pub async fn start(&self, me: &Dot, ask: Start) -> Result<CallView, Fault> {
        let mut ring: Vec<Dot> = Vec::new();
        for dot in ask.ring {
            if dot != *me && !ring.contains(&dot) {
                ring.push(dot);
            }
        }
        if ring.is_empty() && !ask.stays {
            return refuse(Code::BadRequest, "a call that does not stay rings someone");
        }
        if ring.len() + 1 > self.limits.dots {
            return self.full();
        }
        if ask
            .about
            .as_ref()
            .is_some_and(|a| a.is_empty() || a.len() > MAX_ABOUT)
        {
            return refuse(Code::BadRequest, "about is 1 to 256 bytes");
        }
        // Started before, and sent again.
        let again = |now: &mut Now| match now.calls.get(&ask.call) {
            Some(call) if call.by == *me => Some(Ok(call.view(&ask.call))),
            Some(_) => Some(refuse(Code::Conflict, "the call's id is another's")),
            None => None,
        };
        if let Some(done) = self.with(|now, _| again(now)) {
            return done;
        }
        if ask.about.is_some() && !self.welcome(ask.about.as_deref(), me).await? {
            return refuse(Code::NotFound, "the asker has no part in what it is about");
        }
        self.apart(std::slice::from_ref(me), &ring).await?;
        self.with(|now, time| {
            if let Some(done) = again(now) {
                return done;
            }
            let mine = |c: &&Call| c.by == *me && c.ended.is_none();
            if now.calls.values().filter(mine).count() >= self.limits.started {
                return refuse(Code::TooMany, "too many calls of one dot go on");
            }
            let mut call = Call {
                about: ask.about.clone(),
                stays: ask.stays,
                by: me.clone(),
                started: time,
                ended: None,
                parties: Vec::new(),
                told: VecDeque::new(),
                change: 0,
                comers: 0,
            };
            call.sit(me, &ask.seat, time)?;
            for dot in &ring {
                call.ring(dot, time);
            }
            now.calls.insert(ask.call.clone(), call);
            now.touch(&ask.call);
            Ok(now.calls[&ask.call].view(&ask.call))
        })
    }

    fn full<T>(&self) -> Result<T, Fault> {
        let most = self.limits.dots;
        refuse(Code::TooMany, &format!("a call is of at most {most}"))
    }

    pub async fn ring(&self, me: &Dot, ask: Ring) -> Result<CallView, Fault> {
        let id = &ask.call;
        loop {
            let (there, with, new, comers) = self.with(|now, _| {
                let call = now.on(me, id)?;
                if !call.is_in(me) {
                    return refuse(Code::NotAllowed, "the asker is not in the call");
                }
                let there = call.there();
                let mut new: Vec<Dot> = Vec::new();
                for dot in &ask.dots {
                    if there.contains(dot) || new.contains(dot) {
                        continue;
                    }
                    // Whoever keeps the call took them out.
                    let out = call.parties.iter().any(|p| p.dot == *dot && p.out);
                    if out && call.keeper() != Some(me) {
                        return refuse(Code::NotAllowed, "only who keeps the call may ring them");
                    }
                    new.push(dot.clone());
                }
                let mut with = call.sees();
                with.retain(|dot| !new.contains(dot));
                Ok((there, with, new, call.comers))
            })?;
            if there.len() + new.len() > self.limits.dots {
                return self.full();
            }
            if !new.is_empty() {
                self.apart(&with, &new).await?;
            }
            let rung = self.with(|now, time| -> Result<_, Fault> {
                let call = now.on(me, id)?;
                if !call.is_in(me) {
                    return refuse(Code::NotAllowed, "the asker is not in the call");
                }
                // Someone came meanwhile, of whom the host was not asked.
                if call.comers != comers {
                    return Ok(None);
                }
                if !call.knows(&new, self.limits.known) {
                    return refuse(Code::TooMany, "too many have had part in the call");
                }
                for dot in &new {
                    call.ring(dot, time);
                }
                if !new.is_empty() {
                    now.touch(id);
                }
                Ok(Some(now.calls[id].view(id)))
            })?;
            if let Some(view) = rung {
                return Ok(view);
            }
        }
    }

    pub async fn join(&self, me: &Dot, ask: Join) -> Result<CallView, Fault> {
        let id = &ask.call;
        loop {
            let (part, about) = self.with(|now, _| match now.calls.get(id) {
                Some(call) if call.parties.iter().any(|p| p.dot == *me && p.out) => {
                    refuse(Code::NotFound, "no such call")
                }
                Some(call) => Ok((call.has(me), call.about.clone())),
                None => refuse(Code::NotFound, "no such call"),
            })?;
            if !part && !self.welcome(about.as_deref(), me).await? {
                return refuse(Code::NotFound, "no such call");
            }
            let (mut there, mut with, comers, over) =
                self.with(|now, _| match now.calls.get(id) {
                    Some(c) => Ok((c.there(), c.sees(), c.comers, c.ended.is_some())),
                    None => refuse(Code::NotFound, "no such call"),
                })?;
            there.retain(|dot| dot != me);
            with.retain(|dot| dot != me);
            if !part && !self.may_see(me, &with).await? {
                return refuse(Code::NotFound, "no such call");
            }
            if over {
                return refuse(Code::Over, "the call is over");
            }
            if there.len() + 1 > self.limits.dots {
                return self.full();
            }
            self.apart(&with, std::slice::from_ref(me)).await?;
            let sat = self.with(|now, time| {
                let Some(call) = now.calls.get_mut(id) else {
                    return refuse(Code::NotFound, "no such call");
                };
                if call.ended.is_some() {
                    return refuse(Code::Over, "the call is over");
                }
                if call.parties.iter().any(|p| p.dot == *me && p.out) {
                    return refuse(Code::NotFound, "no such call");
                }
                if call.comers != comers {
                    return Ok(None);
                }
                if !call.knows(std::slice::from_ref(me), self.limits.known) {
                    return refuse(Code::TooMany, "too many have had part in the call");
                }
                call.sit(me, &ask.seat, time)?;
                now.touch(id);
                Ok(Some(now.calls[id].view(id)))
            })?;
            if let Some(view) = sat {
                return Ok(view);
            }
        }
    }

    pub fn decline(&self, me: &Dot, ask: &Decline) -> Result<CallView, Fault> {
        let id = &ask.call;
        self.with(|now, time| {
            let call = now.of(me, id)?;
            let party = call.party(me).expect("they have part in it");
            if party.state == State::Ringing {
                party.state = State::Declined;
                call.over(time);
                now.touch(id);
            }
            Ok(now.calls[id].view(id))
        })
    }

    pub fn leave(&self, me: &Dot, ask: &Leave) -> Result<CallView, Fault> {
        let id = &ask.call;
        self.with(|now, time| {
            let call = now.of(me, id)?;
            let party = call.party(me).expect("they have part in it");
            let before = party.seats.len();
            party.seats.retain(|s| s.id != ask.seat);
            if party.seats.len() != before {
                if party.seats.is_empty() {
                    party.left(time);
                }
                call.untell(std::slice::from_ref(&ask.seat));
                call.over(time);
                now.touch(id);
            }
            Ok(now.calls[id].view(id))
        })
    }

    pub fn remove(&self, me: &Dot, ask: &Remove) -> Result<CallView, Fault> {
        let id = &ask.call;
        if ask.dot == *me {
            return refuse(Code::BadRequest, "to go oneself is to leave");
        }
        self.with(|now, time| {
            let call = now.kept(me, id)?;
            if !call.has(&ask.dot) {
                return refuse(Code::NotFound, "they have no part in the call");
            }
            take_out(now, id, &ask.dot, time);
            Ok(now.calls[id].view(id))
        })
    }

    pub fn end(&self, me: &Dot, ask: &End) -> Result<CallView, Fault> {
        let id = &ask.call;
        self.with(|now, time| {
            if now.of(me, id)?.ended.is_none() {
                now.kept(me, id)?.end(time);
                now.touch(id);
            }
            Ok(now.calls[id].view(id))
        })
    }

    /// Says that a device is there. `not_found` or `not_allowed` once it was
    /// taken for gone: it may [`join`](Calls::join) again.
    pub fn stay(&self, me: &Dot, ask: &Stay) -> Result<CallView, Fault> {
        let id = &ask.call;
        self.with(|now, time| {
            let seat = seat(now.on(me, id)?, me, &ask.seat)?;
            seat.seen = time;
            if seat.shows != ask.shows {
                seat.shows = ask.shows;
                now.touch(id);
            }
            Ok(now.calls[id].view(id))
        })
    }

    pub fn tell(&self, me: &Dot, ask: Tell) -> Result<(), Fault> {
        if ask.what.len() > MAX_TOLD {
            return refuse(Code::BadRequest, "that is too long to tell");
        }
        self.with(|now, time| {
            let change = now.change + 1;
            let call = now.on(me, &ask.call)?;
            seat(call, me, &ask.seat)?.seen = time;
            let mut seats = call.parties.iter().flat_map(|p| &p.seats);
            if ask.to == ask.seat || !seats.any(|s| s.id == ask.to) {
                return refuse(Code::NotFound, "no such device in the call");
            }
            let waiting = call.told.iter().filter(|t| t.to == ask.to);
            let waiting: usize = waiting.map(|t| t.what.len()).sum();
            if waiting + ask.what.len() > MAX_WAITING {
                return refuse(Code::TooMany, "too much waits for that device already");
            }
            call.told.push_back(Told {
                change,
                at: time,
                by: me.clone(),
                seat: ask.seat,
                to: ask.to,
                what: ask.what,
            });
            // Not the call's own change: nothing of it is to be told again.
            now.change = change;
            Ok(())
        })
    }

    pub async fn look(&self, me: &Dot, ask: &Look) -> Result<CallView, Fault> {
        let found = self.with(|now, _| {
            let call = now.calls.get(&ask.call)?;
            let out = call.parties.iter().any(|p| p.dot == *me && p.out);
            (!out).then(|| (call.has(me), call.sees(), call.view(&ask.call)))
        });
        if let Some((part, with, view)) = found
            && (part
                || self.welcome(view.about.as_deref(), me).await?
                    && self.may_see(me, &with).await?)
        {
            return Ok(view);
        }
        refuse(Code::NotFound, "no such call")
    }

    pub async fn list(&self, me: &Dot, ask: &List) -> Result<CallList, Fault> {
        if ask.about.is_some() && !self.welcome(ask.about.as_deref(), me).await? {
            return refuse(Code::NotFound, "the asker has no part in that");
        }
        let found: Vec<(bool, Vec<Dot>, CallView)> = self.with(|now, _| {
            let on = now.calls.iter().filter(|(_, c)| c.ended.is_none());
            let asked = on.filter(|(_, c)| match &ask.about {
                Some(about) => {
                    let out = c.parties.iter().any(|p| p.dot == *me && p.out);
                    c.about.as_ref() == Some(about) && !out
                }
                None => c.has(me),
            });
            let with = asked.map(|(id, c)| (c.has(me), c.sees(), c.view(id)));
            with.collect()
        });
        let mut calls = Vec::new();
        for (part, with, view) in found {
            if part || self.may_see(me, &with).await? {
                calls.push(view);
            }
        }
        calls.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
        Ok(CallList { calls })
    }

    /// Takes these out of every call: they are the host's no longer, may make
    /// no calls any more, or are kept from someone they were not kept from
    /// before.
    pub fn forget(&self, dots: &[Dot]) {
        self.with(|now, time| {
            let ids: Vec<CallId> = now.calls.keys().cloned().collect();
            for id in ids {
                for dot in dots {
                    if now.calls[&id].has(dot) {
                        take_out(now, &id, dot, time);
                    }
                }
            }
        });
    }

    // ---- following ----

    /// What `me` is to be told after `after`; without it, the calls that go
    /// on, after a [`Event::Ready`]. One from another time of the process is
    /// as none.
    pub fn updates(&self, me: &Dot, after: Option<&Cursor>) -> Updates {
        let from = after.and_then(|c| {
            let (age, change) = c.0.rsplit_once('.')?;
            (age == self.age).then(|| change.parse::<u64>().ok())?
        });
        self.with(|now, _| {
            let from = from.filter(|from| *from <= now.change);
            let at = |change: u64| Cursor(format!("{}.{change}", self.age));
            let mut events: Vec<(u64, Event)> = Vec::new();
            for (id, call) in &now.calls {
                let Some(party) = call.parties.iter().find(|p| p.dot == *me) else {
                    continue;
                };
                let new = |change: u64| from.is_none_or(|from| change > from);
                if party.out {
                    if from.is_some() && new(party.change) {
                        let call = id.clone();
                        let cursor = at(party.change);
                        events.push((party.change, Event::Gone { call, cursor }));
                    }
                    continue;
                }
                if new(call.change) && (from.is_some() || call.ended.is_none()) {
                    let (call, cursor) = (Box::new(call.view(id)), at(call.change));
                    events.push((now.calls[id].change, Event::Call { call, cursor }));
                }
                let told = call.told.iter().filter(|t| new(t.change));
                for told in told.filter(|t| party.seats.iter().any(|s| s.id == t.to)) {
                    let event = Event::Told {
                        call: id.clone(),
                        by: told.by.clone(),
                        seat: told.seat.clone(),
                        to: told.to.clone(),
                        what: told.what.clone(),
                        cursor: at(told.change),
                    };
                    events.push((told.change, event));
                }
            }
            events.sort_by_key(|(change, _)| *change);
            Updates {
                events: events.into_iter().map(|(_, e)| e).collect(),
                after: at(now.change),
            }
        })
    }

    /// The first thing a follower is told: which calls there are for `me`,
    /// and where they go on from.
    pub fn ready(&self, me: &Dot, after: Option<&Cursor>) -> Event {
        self.with(|now, _| {
            let calls = now.calls.iter();
            let mine = calls.filter(|(_, c)| c.ended.is_none() && c.has(me));
            Event::Ready {
                calls: mine.map(|(id, _)| id.clone()).collect(),
                cursor: match after {
                    Some(after) => after.clone(),
                    None => Cursor(format!("{}.0", self.age)),
                },
            }
        })
    }

    /// Answers once something has changed after `after`, in any call.
    pub async fn changed(&self, after: &Cursor) {
        let mut changes = self.changed.subscribe();
        loop {
            self.settle();
            let here = after.0.rsplit_once('.');
            let here = here.filter(|(age, _)| *age == self.age);
            let from = here.and_then(|(_, change)| change.parse::<u64>().ok());
            let (change, due) = {
                let now = self.lock();
                (now.change, now.calls.values().map(Call::due).min())
            };
            if from != Some(change) {
                return;
            }
            let wait = due.map(|due| due.saturating_sub((self.clock)()).max(1));
            let time = async {
                match wait {
                    Some(wait) => tokio::time::sleep(Duration::from_millis(wait)).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = changes.changed() => {}
                () = time => {}
            }
        }
    }
}

/// `dot`'s device in the call.
fn seat<'a>(call: &'a mut Call, dot: &Dot, id: &SeatId) -> Result<&'a mut Seat, Fault> {
    let party = call.party(dot).filter(|p| p.state == State::In);
    let seat = party.and_then(|p| p.seats.iter_mut().find(|s| s.id == *id));
    match seat {
        Some(seat) => Ok(seat),
        None => refuse(Code::NotAllowed, "the device is not in the call"),
    }
}

fn take_out(now: &mut Now, id: &CallId, dot: &Dot, time: u64) {
    let change = now.change + 1;
    let call = now.calls.get_mut(id).expect("it is there");
    let party = call.party(dot).expect("they have part in it");
    let seats: Vec<SeatId> = party.seats.iter().map(|s| s.id.clone()).collect();
    match party.state {
        State::In => party.left(time),
        State::Ringing => party.state = State::Missed,
        _ => {}
    }
    party.out = true;
    party.change = change;
    call.untell(&seats);
    call.over(time);
    now.touch(id);
}
