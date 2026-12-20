use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    time::Instant,
};

use crate::{
    CHANNELS, deserialize_json, get_channel_name,
    message::{Message, User},
    snowflake::Snowflake,
};

pub fn eval() {
    assert!(std::fs::exists("scrapedata/messages").unwrap(), "needs messages dir");
    assert!(std::fs::exists("README.md").unwrap(), "no README.md here; go into the repo root");

    let instant = Instant::now();
    let mut map: BTreeMap<u64, Vec<Message>> = BTreeMap::new();

    for &(channel, channel_name) in CHANNELS {
        let path = format!("scrapedata/messages/{channel}.json");
        let text: String = match std::fs::read_to_string(path) {
            Ok(x) => x,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                println!("Skipping non-existent channel {channel_name:?} ({channel})");
                String::new()
            }
            Err(e) => panic!("Failed to read {channel_name} ({channel}) JSON: {e}"),
        };
        let mut messages = Vec::new();
        for line in text.lines() {
            let line = line.trim().to_owned();
            if line.is_empty() {
                continue;
            }
            let message: Message = deserialize_json(line);
            messages.push(message);
        }
        messages.shrink_to_fit();
        _ = map.insert(channel, messages);
    }
    let duration = instant.elapsed();
    println!("Took {duration:.2?} to load all of this data into memory");

    let instant = Instant::now();
    for messages in map.values_mut() {
        for message in &mut *messages {
            message.reactions.retain_mut(|reaction| {
                reaction.count = reaction.emoji.users.iter().filter(|x| !x.bot).count() as u64;
                reaction.count > 0
            });
        }
        messages.sort_by_key(|x| Reverse(x.reacted_user_count()));
        //messages.drain(messages.len().min(10)..);
        messages.retain(|x| x.reacted_user_count() > 5);
    }
    let duration = instant.elapsed();
    println!("Took {duration:.2?} to sort messages by reaction user count");

    crate::markdown::print_markdown(&map).expect("bad evil io error");
}

pub fn find_popular_emojis(
    map: &BTreeMap<u64, Vec<Message>>,
) -> Vec<(&String, Option<Snowflake>, u64)> {
    let mut popular_emojis = HashMap::new();
    for (channel, messages) in map {
        let channel_name = get_channel_name(*channel);
        if channel_name == "rules" {
            continue;
        }
        for message in messages {
            for reaction in &message.reactions {
                let key = (&reaction.emoji.name, reaction.emoji.id);
                if let Some(old) = popular_emojis.insert(key, reaction.count) {
                    _ = popular_emojis.insert(key, old + reaction.count);
                }
            }
        }
    }
    let mut popular_emojis: Vec<(&String, Option<Snowflake>, u64)> =
        popular_emojis.into_iter().map(|x| (x.0.0, x.0.1, x.1)).collect();
    popular_emojis.sort_by_key(|x| Reverse(x.2));
    // _ = popular_emojis.drain(popular_emojis.len().min(20)..);
    popular_emojis.retain(|x| x.2 >= 20);
    popular_emojis
}

pub fn find_top_reactors(map: &BTreeMap<u64, Vec<Message>>) -> Vec<(&User, u64)> {
    let mut reactors: HashMap<&User, u64> = HashMap::new();
    for messages in map.values() {
        for message in messages {
            for reaction in &message.reactions {
                for user in &reaction.emoji.users {
                    if let Some(old) = reactors.insert(user, 1u64) {
                        _ = reactors.insert(user, old + 1);
                    }
                }
            }
        }
    }

    let mut reactors: Vec<(&User, u64)> = reactors.into_iter().collect();
    reactors.sort_by_key(|x| Reverse(x.1));
    _ = reactors.drain(reactors.len().min(420)..);
    reactors
}
