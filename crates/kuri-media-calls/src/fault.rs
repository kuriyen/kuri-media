//! Refusals.

use std::fmt;

use crate::host::Failed;
use crate::id::BadId;

macro_rules! codes {
    ($($(#[$doc:meta])* $name:ident = $text:literal,)+) => {
        /// Why something was refused.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Code {
            $($(#[$doc])* $name,)+
        }

        /// Every code, for tests and documentation.
        pub const CODES: [Code; [$($text),+].len()] = [$(Code::$name),+];

        impl Code {
            /// The code as it appears on the wire.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Code::$name => $text,)+
                }
            }
        }
    };
}

codes! {
    /// A name breaks its rule.
    BadId = "bad_id",
    /// What was asked does not read, or makes no sense.
    BadRequest = "bad_request",
    /// There is no such call, or none that the asker may know of.
    NotFound = "not_found",
    /// The call is over.
    Over = "over",
    /// The asker may not do this in the call.
    NotAllowed = "not_allowed",
    /// Two who may not be in one call would be.
    Unreachable = "unreachable",
    /// There are as many as there may be.
    TooMany = "too_many",
    /// The id is another's.
    Conflict = "conflict",
    /// The host could not say who may be in a call with whom.
    Failed = "failed",
}

/// A refusal, printed as `<code>: <detail>`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{code}: {detail}")]
pub struct Fault {
    /// What to match on.
    pub code: Code,
    /// For people; never parsed.
    pub detail: String,
}

impl Fault {
    pub fn new(code: Code, detail: impl Into<String>) -> Fault {
        Fault {
            code,
            detail: detail.into(),
        }
    }

    /// Reads a fault back from what it prints; `None` if it is not one.
    pub fn parse(message: &str) -> Option<Fault> {
        let (code, detail) = message.split_once(": ")?;
        let code = CODES.into_iter().find(|c| c.as_str() == code)?;
        Some(Fault::new(code, detail))
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<BadId> for Fault {
    fn from(bad: BadId) -> Fault {
        Fault::new(Code::BadId, bad.0)
    }
}

impl From<Failed> for Fault {
    fn from(failed: Failed) -> Fault {
        Fault::new(Code::Failed, failed.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_reads_back() {
        for code in CODES {
            let fault = Fault::new(code, "a detail: with a colon");
            assert_eq!(Fault::parse(&fault.to_string()), Some(fault));
        }
        assert_eq!(Fault::parse("not_a_code: x"), None);
    }
}
