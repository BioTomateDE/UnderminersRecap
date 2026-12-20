use std::{
    collections::HashSet,
    fmt::{self, Write},
};

use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

use crate::snowflake::Snowflake;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Message {
    pub id: Snowflake,
    #[serde(rename = "type")]
    pub kind: MessageKind,
    pub content: String,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    #[serde(with = "flags_as_bits")]
    pub flags: MessageFlags,
    pub author: User,
    pub pinned: bool,
    pub mention_everyone: bool,
}

impl Message {
    pub fn get_reaction_count(&self, emoji: &str) -> Option<u64> {
        for reaction in &self.reactions {
            if reaction.emoji.name == emoji {
                return Some(reaction.count);
            }
        }
        None
    }

    /// Needs to be called after all `reaction.emoji.users` are fetched and set.
    pub fn reacted_user_count(&self) -> usize {
        let mut users = HashSet::new();
        for reaction in &self.reactions {
            for user in &reaction.emoji.users {
                if user.bot {
                    continue;
                }
                _ = users.insert(user.id);
            }
        }
        users.len()
    }
}

/// <https://discord.js.org/docs/packages/discord-api-types/main/MessageType:Enum>
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize_repr, Serialize_repr)]
#[repr(u8)]
pub enum MessageKind {
    #[default]
    Default = 0,
    RecipientAdd = 1,
    RecipientRemove = 2,
    Call = 3,
    ChannelNameChange = 4,
    ChannelIconChange = 5,
    ChannelPinnedMessage = 6,
    UserJoin = 7,
    GuildBoost = 8,
    GuildBoostTier1 = 9,
    GuildBoostTier2 = 10,
    GuildBoostTier3 = 11,
    ChannelFollowAdd = 12,
    GuildDiscoveryDisqualified = 14,
    GuildDiscoveryRequalified = 15,
    GuildDiscoveryGracePeriodInitialWarning = 16,
    GuildDiscoveryGracePeriodFinalWarning = 17,
    ThreadCreated = 18,
    Reply = 19,
    ChatInputCommand = 20,
    ThreadStarterMessage = 21,
    GuildInviteReminder = 22,
    ContextMenuCommand = 23,
    AutoModerationAction = 24,
    RoleSubscriptionPurchase = 25,
    InteractionPremiumUpsell = 26,
    StageStart = 27,
    StageEnd = 28,
    StageSpeaker = 29,
    StageRaiseHand = 30,
    StageTopic = 31,
    GuildApplicationPremiumSubscription = 32,
    GuildIncidentAlertModeEnabled = 36,
    GuildIncidentAlertModeDisabled = 37,
    GuildIncidentReportRaid = 38,
    GuildIncidentReportFalseAlarm = 39,
    PurchaseNotification = 44,
    PollResult = 46,
}

bitflags::bitflags! {
/// <https://discord.js.org/docs/packages/discord-api-types/main/MessageFlags:Enum>
/// <https://github.com/discordjs/discord-api-types/blob/6bde4157c6e/payloads/v9/message.ts#L402>
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MessageFlags: u32 {
    /// This message has been published to subscribed channels (via Channel Following).
    const CROSSPOSTED = 1;
    /// This message originated from a message in another channel (via Channel Following).
    const IS_CROSSPOST = 2;
    /// Do not include any embeds when serializing this message.
    const SUPPRESS_EMBEDS = 4;
    /// The source message for this crosspost has been deleted (via Channel Following)/
    const SOURCE_MESSAGE_DELETED = 8;
    /// This message came from the urgent message system/
    const URGENT = 16;
    /// This message has an associated thread, which shares its ID.
    const HAS_THREAD = 32;
    /// This message is only visible to the user who invoked the Interaction.
    const EPHERMAL = 64;
    /// This message is an Interaction Response and the bot is "thinking".
    const LOADING = 128;
    /// This message failed to mention some roles and add their members to the thread.
    const FAILED_TO_MENTION_SOME_ROLES_IN_THIS_THREAD = 256;
    /// This message flag is currently not documented by Discord but
    /// has a known value which we will try to keep up to date.
    const SHOULD_SHOW_LINK_NOT_DISCORD_WARNING = 1024;
    /// This message will not trigger push and desktop notifications.
    const SUPPRESS_NOTIFICATIONS = 4096;
    /// This message is a voice message.
    const IS_VOICE_MESSAGE = 8192;
    /// This message has a snapshot (via Message Forwarding).
    const HAS_SNAPSHOT = 16384;
    /// Allows you to create fully component-driven messages.
    /// See <https://discord.com/developers/docs/components/overview>
    const IS_COMPONENTS_V2 = 32768;
}}

#[derive(Debug, Clone, Eq, Deserialize, Serialize)]
pub struct User {
    pub id: Snowflake,
    pub username: String,
    pub global_name: Option<String>,
    #[serde(default)]
    pub bot: bool,
}

impl PartialEq for User {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl core::hash::Hash for User {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Attachment {
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Reaction {
    pub count: u64,
    pub emoji: Emoji,
}

impl fmt::Display for Reaction {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let count = self.count;
        let emoji = &self.emoji.name;
        if emoji.is_ascii() {
            write!(f, "({count} {emoji})")
        } else {
            write!(f, "({count} {emoji} )")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Emoji {
    pub id: Option<Snowflake>,
    /// name for custom emojis, unicode emoji string for builtins
    pub name: String,
    /// The users who reacted to this message with this emoji.
    /// Custom field; not returned by discord's `messages` endpoint.
    #[serde(default)]
    pub users: Vec<User>,
}

pub struct DisplayReactions<'a>(pub &'a [Reaction]);
impl fmt::Display for DisplayReactions<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_char('[')?;
        for (idx, reaction) in self.0.iter().enumerate() {
            write!(f, "{reaction}")?;
            if idx < self.0.len() - 1 {
                f.write_str(", ")?;
            }
        }
        f.write_char(']')
    }
}

/// ai slop to make bitflags serde work
mod flags_as_bits {
    use bitflags::Flags;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<F, S>(flags: &F, serializer: S) -> Result<S::Ok, S::Error>
    where
        F: Flags,
        F::Bits: Serialize,
        S: Serializer,
    {
        flags.bits().serialize(serializer)
    }

    pub fn deserialize<'de, F, D>(deserializer: D) -> Result<F, D::Error>
    where
        F: Flags,
        F::Bits: Deserialize<'de>,
        D: Deserializer<'de>,
    {
        // from_bits_retain keeps unknown bits; swap for from_bits(..).ok_or_else(..)
        // to reject them, or from_bits_truncate to drop them.
        Ok(F::from_bits_retain(F::Bits::deserialize(deserializer)?))
    }
}
