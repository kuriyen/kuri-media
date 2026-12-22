//! Names.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A name that breaks its rule. Printed as `bad_id: <detail>`, as the
/// [`Fault`](crate::Fault) it is: a host whose request does not read can
/// still tell that a name was why.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("bad_id: {0}")]
pub struct BadId(pub String);

/// A dot, by the id its host gave it: 1 to 128 bytes, with no control
/// characters. It is compared, and nothing is read out of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Dot(Arc<str>);

/// A call: 1 to 64 bytes of `A-Z`, `a-z`, `0-9`, `-` and `_`.
///
/// Whoever starts it picks it, at random and long enough never to meet
/// another (a UUID does), and sends the same one when it tries again: so a
/// call is started once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallId(Arc<str>);

/// One device in one call, which picks it as [`CallId`] is picked. Nobody
/// else can sit down as it while it is there.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SeatId(Arc<str>);

fn dot(s: &str) -> Result<(), &'static str> {
    if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
        return Err("a dot: 1 to 128 bytes, no control characters");
    }
    Ok(())
}

fn picked(s: &str) -> Result<(), &'static str> {
    let good = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    if !(1..=64).contains(&s.len()) || !s.bytes().all(good) {
        return Err("an id: 1 to 64 bytes of A-Z, a-z, 0-9, - and _");
    }
    Ok(())
}

macro_rules! names {
    ($($t:ident by $rule:ident),*) => {$(
        impl $t {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl FromStr for $t {
            type Err = BadId;

            fn from_str(s: &str) -> Result<$t, BadId> {
                match $rule(s) {
                    Ok(()) => Ok($t(s.into())),
                    Err(what) => Err(BadId(format!("{s:?} is not {what}"))),
                }
            }
        }

        impl fmt::Display for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl Serialize for $t {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<$t, D::Error> {
                String::deserialize(d)?
                    .parse()
                    .map_err(|bad: BadId| serde::de::Error::custom(bad))
            }
        }
    )*};
}

names!(Dot by dot, CallId by picked, SeatId by picked);
