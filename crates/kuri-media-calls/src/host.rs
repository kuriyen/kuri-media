//! What calls ask of the program they are in.

use std::future::Future;
use std::pin::Pin;

use crate::calls::Past;
use crate::id::{CallId, Dot, SeatId};

/// The host could not answer. The text is for its own log.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Failed(pub String);

/// What a [`Host`] answers with.
pub type Asked<'a, T> = Pin<Box<dyn Future<Output = Result<T, Failed>> + Send + 'a>>;

/// Who may be in a call with whom: the host's to say.
pub trait Host: Send + Sync {
    /// Two dots that may not be in one call, if there are any once `new` join
    /// `there`: one of `new`, and one of either. Nobody may be with one that
    /// does not exist.
    ///
    /// Asked before anyone is rung, before they come in, and before they see
    /// a call they have no part in. `there` are all who see who is in it, so
    /// also who said no or has left. No dot is in both lists, nor twice in
    /// one; `there` may be empty.
    fn apart<'a>(&'a self, there: &'a [Dot], new: &'a [Dot]) -> Asked<'a, Option<(Dot, Dot)>>;

    /// Whether `dot` may come into a call about this without being rung: into
    /// a group's, being in the group. What it is about is as whoever started
    /// the call said it, and is the host's to read.
    ///
    /// Asked also of who starts one, so nobody starts one about what they
    /// have no part in.
    fn welcome<'a>(&'a self, about: &'a str, dot: &'a Dot) -> Asked<'a, bool>;

    /// A device is in the call no longer: it left, was taken out, was silent
    /// for too long, or the call is over. What the host has for picture and
    /// sound is to send it nothing more, and to take nothing from it.
    ///
    /// Told once each time, after it is so; by then the device may have come
    /// back, which [`Calls::sits`](crate::Calls::sits) says.
    fn out(&self, _call: &CallId, _dot: &Dot, _seat: &SeatId) {}

    /// A call is over: what the host may keep of it. Told once for each.
    fn over(&self, _past: Past) {}
}
