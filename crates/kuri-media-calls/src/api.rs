//! What is asked of calls and what they answer, whatever carries it. Every
//! time is in Unix milliseconds.

use serde::{Deserialize, Serialize};

use crate::id::{CallId, Dot, SeatId};

/// Starts a call, with the asker in it. Sent again while it goes on, or
/// within a minute after, it is the same call; later it would be another, that
/// rings anew.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub call: CallId,
    /// The device it is started from.
    pub seat: SeatId,
    /// Whom to ring.
    #[serde(default)]
    pub ring: Vec<Dot>,
    /// What it is about, as the host names such things: a conversation, an
    /// event. Whoever has part in that may come in without being rung.
    #[serde(default)]
    pub about: Option<String>,
    /// Whether it goes on with only one in it, who waits for others: a
    /// meeting does. A call that does not is over once nobody else is in it
    /// or being rung.
    #[serde(default)]
    pub stays: bool,
}

/// Rings more dots into a call the asker is in. One who is in it, or is
/// being rung, is left as they are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ring {
    pub call: CallId,
    pub dots: Vec<Dot>,
}

/// Comes into a call: answers it, comes back to it, or sits down with one
/// more device. The asker's other devices stop ringing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Join {
    pub call: CallId,
    pub seat: SeatId,
}

/// Does not answer. It can still be joined while it lasts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decline {
    pub call: CallId,
}

/// Takes one of the asker's devices out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leave {
    pub call: CallId,
    pub seat: SeatId,
}

/// Takes someone out, or stops ringing them. Only [`CallView::keeper`] may.
/// They do not come back unless they are rung again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remove {
    pub call: CallId,
    pub dot: Dot,
}

/// Ends the call for everyone. Only [`CallView::keeper`] may.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct End {
    pub call: CallId,
}

/// Says that a device is still in the call, and what it shows now. To be
/// sent when that changes, and otherwise every
/// [`GONE_AFTER`](crate::GONE_AFTER) divided by three.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stay {
    pub call: CallId,
    pub seat: SeatId,
    pub shows: Shows,
}

/// What a device lets the others see and hear. It is what the device says:
/// nothing here opens or closes a microphone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shows {
    #[serde(default)]
    pub sound: bool,
    #[serde(default)]
    pub picture: bool,
    #[serde(default)]
    pub screen: bool,
    /// Whoever sits there would like to speak.
    #[serde(default)]
    pub hand: bool,
}

/// Tells one device in the call something from another: what the two need to
/// reach each other, whichever way they do. Whoever hears it is told whose
/// device it is from, and so whose key or address is in it. It is not read
/// here: what is not text goes in as text, as in base64. It waits half a minute for the
/// device to hear it, and is then forgotten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tell {
    pub call: CallId,
    /// The asker's own.
    pub seat: SeatId,
    pub to: SeatId,
    /// At most [`MAX_TOLD`](crate::MAX_TOLD) bytes.
    pub what: String,
}

/// One call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    pub call: CallId,
}

/// The calls that go on: those the asker has part in, or else those about
/// this.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct List {
    #[serde(default)]
    pub about: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallList {
    /// The latest first.
    pub calls: Vec<CallView>,
}

/// A call as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallView {
    pub id: CallId,
    pub about: Option<String>,
    pub stays: bool,
    /// Who started it.
    pub by: Dot,
    pub started_at: u64,
    /// Who may take others out and end it: whoever started it, or, while they
    /// are not in it, who has been in it longest.
    pub keeper: Option<Dot>,
    /// Everyone who was rung or came in, in that order, but not those taken
    /// out.
    pub parties: Vec<PartyView>,
    /// None while it goes on.
    pub ended_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyView {
    pub dot: Dot,
    pub state: State,
    /// Their devices in it; none unless they are `in`. One that is no longer
    /// here, for whatever reason, is to be sent nothing more.
    pub seats: Vec<SeatView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Being rung.
    Ringing,
    In,
    /// Said no.
    Declined,
    /// Did not answer in time, or not before it was over.
    Missed,
    /// Was in it.
    Left,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatView {
    pub seat: SeatId,
    pub shows: Shows,
}

/// Where someone who follows is: given back as it came. What it says is the
/// calls' own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Cursor(pub String);

/// Follows the asker's calls: answered with [`Event`]s for as long as the
/// host lets it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    /// Where to go on. Without it the calls that go on are told first.
    #[serde(default)]
    pub after: Option<Cursor>,
}

/// What someone who follows is told, on each of their devices. More kinds
/// may come: one that is not known is passed over.
///
/// A call is told as it is, not what happened in it: one that changed ten
/// times while nobody listened is told once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The first. A call that is not among these is over, or no longer the
    /// asker's.
    Ready { calls: Vec<CallId>, cursor: Cursor },
    /// The asker is rung, or a call they have part in changed.
    Call { call: Box<CallView>, cursor: Cursor },
    /// The asker was taken out, and may ask nothing more about it.
    Gone { call: CallId, cursor: Cursor },
    /// For the device `to`, from another in the call. The asker's other
    /// devices hear it too, and pass it over.
    Told {
        call: CallId,
        by: Dot,
        seat: SeatId,
        to: SeatId,
        what: String,
        cursor: Cursor,
    },
    /// Nothing, but whoever listens knows that it still would be told.
    Heartbeat {},
    /// The last, when it ends for a reason: a [`Fault`](crate::Fault), as it
    /// prints.
    End { fault: String },
}
