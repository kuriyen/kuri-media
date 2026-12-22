//! Calls between dots: who rings whom, who answers, who is in and what each
//! of them shows. A dot is a person or an agent.
//!
//! This crate is the contract ([`api`]) and the rules ([`Calls`]). It carries
//! no picture and no sound and never sees any: the devices in a call send
//! them to one another, or by way of something their host has for it, and
//! what they must tell each other to do so goes through [`api::Tell`] unread.
//! It does not know what a household or an organisation is either: its
//! [`Host`] says who may be in a call with whom.
//!
//! **A call is only in memory.** Nothing of it is written down, and what is
//! left once it is over is a [`Past`] for the host to keep if it wants to. If
//! the process stops, its calls stop.
//!
//! **A seat is one device in a call.** It says every so often that it is
//! still there ([`api::Stay`]), and one that has not for [`GONE_AFTER`] is
//! taken out: a phone without a network cannot say that it leaves.

pub mod api;
mod calls;
mod fault;
mod host;
mod id;

pub use calls::{
    Calls, GONE_AFTER, Limits, MAX_ABOUT, MAX_TOLD, MAX_WAITING, Past, RING, SEATS, Updates,
};
pub use fault::{CODES, Code, Fault};
pub use host::{Asked, Failed, Host};
pub use id::{BadId, CallId, Dot, SeatId};
