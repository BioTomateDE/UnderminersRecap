use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, PickFirst, serde_as};

const DISCORD_EPOCH: u64 = 1_420_070_400_000; // 2015-01-01 00:00:00 UTC

#[serde_as]
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize, Serialize)]
pub struct Snowflake(#[serde_as(as = "PickFirst<(_, DisplayFromStr)>")] pub u64);

impl Snowflake {
    /// The UTC timestamp of this snowflake, extracted from the 42 highest bits.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    pub fn timestamp(self) -> jiff::Timestamp {
        let millis = (self.0 >> 22) + DISCORD_EPOCH;
        let secs = (millis / 1000) as i64;
        let nanos = ((millis % 1000) * 1_000_000) as i32;
        jiff::Timestamp::new(secs, nanos).unwrap()
    }
}

impl core::fmt::Debug for Snowflake {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        write!(f, "Snowflake({})", self.0)
    }
}

impl core::fmt::Display for Snowflake {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl core::str::FromStr for Snowflake {
    type Err = core::num::ParseIntError;

    fn from_str(string: &str) -> Result<Self, Self::Err> {
        string.parse::<u64>().map(Self)
    }
}

impl TryFrom<&str> for Snowflake {
    type Error = core::num::ParseIntError;

    fn try_from(string: &str) -> Result<Self, Self::Error> {
        string.parse()
    }
}

impl From<Snowflake> for u64 {
    fn from(snowflake: Snowflake) -> Self {
        snowflake.0
    }
}

impl From<u64> for Snowflake {
    fn from(integer: u64) -> Self {
        Self(integer)
    }
}
