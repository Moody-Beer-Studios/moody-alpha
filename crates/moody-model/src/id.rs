//! Stable ids. Everything that can be referred to has one, and actions refer to ids, never
//! to indices. They are UUIDv7, so they sort roughly by creation time.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use uuid::Uuid;

macro_rules! id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            #[allow(clippy::new_without_default)]
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }

            /// One that is the same everywhere: an id written into Moody itself.
            pub const fn fixed(id: u128) -> Self {
                Self(Uuid::from_u128(id))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }

        impl FromStr for $name {
            type Err = uuid::Error;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(s).map(Self)
            }
        }
    };
}

id!(SourceId);
id!(TrackId);
id!(LaneId);
id!(ItemId);
id!(SectionId);
id!(FxId);
id!(SendId);
id!(AutoId);
id!(SetId);
id!(GroupId);
id!(ArrangementId);
id!(
    /// A conversation in the comments (O-1): it stays the same while what it is on changes.
    ConversationId
);
id!(
    /// One line of the comments' file: what it says happened, in the order of these ids.
    EventId
);
id!(
    /// Who wrote a comment: kept on their computer, so that a name can change.
    AuthorId
);

impl EventId {
    /// When it was made, milliseconds since 1970 by the clock of the computer that made it.
    pub fn unix_ms(&self) -> u64 {
        self.0.get_timestamp().map_or(0, |t| {
            let (secs, nanos) = t.to_unix();
            secs * 1000 + nanos as u64 / 1_000_000
        })
    }
}

impl FxId {
    /// The id node `node` of the pedal board `self` runs under: the same every time, and
    /// another for every board and node.
    pub fn of_node(self, node: u32) -> FxId {
        let mix = (node as u128 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835);
        FxId(Uuid::from_u128(self.0.as_u128() ^ mix))
    }
}
