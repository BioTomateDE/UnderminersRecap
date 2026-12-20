use std::{collections::BTreeMap, fmt::Write as _, io::Write as _, time::Duration};

use reqwest::blocking::Response;

use crate::{
    CHANNELS, SERVER, deserialize_json,
    message::{DisplayReactions, Message, User},
    snowflake::Snowflake,
};

const API_URL: &str = "https://discord.com/api/v9";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:159.0) Gecko/20100101 Firefox/159.0";
const MESSAGE_BATCH: u64 = 100;

#[derive(Debug, Clone, Copy, serde::Deserialize)]
struct RespRateLimit {
    retry_after: f64,
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
struct RespSearch {
    total_results: u64,
}

fn send_request<T: serde::de::DeserializeOwned>(request: reqwest::blocking::RequestBuilder) -> T {
    let (client, request) = request.build_split();
    let request = request.expect("failed to build request");
    loop {
        // std::thread::sleep(const { Duration::from_millis(420) });
        let request = request.try_clone().unwrap();
        // eprintln!("\x1B[2mSending GET request to {}\x1B[0m", request.url());
        let resp: Response = client.execute(request).expect("failed to send request");
        let status = resp.status();
        let text: String = resp.text().expect("bad response text body");
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let RespRateLimit { retry_after } = deserialize_json(text);
            eprintln!("\x1B[33mRetrying after {retry_after} seconds\x1B[0m");
            std::thread::sleep(Duration::from_secs_f64(retry_after));
            continue;
        }
        if status.is_success() {
            break deserialize_json(text);
        }
        println!("\x1B[31mRequest failed with status {status}\x1B[0m");
        println!("{}", strip_ansi_escapes::strip_str(text));
        panic!("everything sucks");
    }
}

fn save_progress(progress: &BTreeMap<u64, Option<u64>>) {
    let text = serde_json::to_string_pretty(progress).expect("progress json serialization failed");
    std::fs::write("scrapedata/progress.json", text).expect("failed to save progress file");
}

#[allow(clippy::too_many_lines)]
pub fn scrape(token: &str) {
    let mut progress: BTreeMap<u64, Option<u64>> =
        match std::fs::read_to_string("scrapedata/progress.json") {
            Ok(string) => deserialize_json(string),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => panic!("Failed to read progress file: {e}"),
        };
    std::fs::create_dir_all("scrapedata/messages").unwrap();

    let mut headers = reqwest::header::HeaderMap::new();
    let token_header = reqwest::header::HeaderValue::from_str(token).expect("invalid token");
    _ = headers.insert("Authorization", token_header);
    let client = reqwest::blocking::Client::builder()
        .default_headers(headers)
        .user_agent(USER_AGENT)
        .build()
        .unwrap();

    println!("Initialized");

    'channel: for (channel, channel_name) in CHANNELS {
        if progress.get(channel) == Some(&None) {
            // exhausted channel
            continue;
        }

        let mut url = format!("{API_URL}/guilds/{SERVER}/messages/search?channel_id={channel}");
        if let Some(Some(message_id)) = progress.get(channel) {
            // The name `max_id` is slightly misleading; it is excluded.
            _ = write!(url, "&max_id={message_id}");
        }
        let RespSearch { total_results } = send_request(client.get(url));
        let total_results = total_results / MESSAGE_BATCH;

        let url = format!("{API_URL}/channels/{channel}/messages");

        for batch_num in 1u64.. {
            let progress_message_id = progress.get(channel).copied();
            if progress_message_id == Some(None) {
                // TODO: make refreshing work (needs progress info of latest message id)
                continue 'channel;
            }
            let mut req = client.get(&url).query(&[("limit", MESSAGE_BATCH.to_string())]);
            if let Some(Some(message_id)) = progress_message_id {
                req = req.query(&[("before", message_id.to_string())]);
                println!("Fetching channel {channel_name:?} before {message_id}");
            } else {
                println!("Fetching channel {channel_name:?}");
            }
            let mut messages: Vec<Message> = send_request(req);
            if messages.is_empty() {
                _ = progress.insert(*channel, None);
                save_progress(&progress);
                println!("Exhausted channel {channel_name} ({channel})");
                break;
            }

            let total_message_count = messages.len() as u64;
            let earliest_message_id = messages.last().unwrap().id.0;
            messages.retain(|message| {
                if message.reactions.is_empty() {
                    return false;
                }
                let cumcount: u64 = message.reactions.iter().map(|x| x.count).sum();
                if cumcount < 3 {
                    // println!(
                    //     "Skipping kinda irrelevant message {}",
                    //     DisplayReactions(&message.reactions)
                    // );
                    return false;
                }
                if *channel_name == "starboard"
                    && message.get_reaction_count("⭐") == Some(1)
                    && message.get_reaction_count("📌") == Some(1)
                    && message.get_reaction_count("Underminers_Award") == Some(1)
                {
                    return false;
                }
                true
            });
            let msg_count = messages.len();

            for (num, mut message) in messages.into_iter().enumerate() {
                let num = num + 1;
                let message_id = message.id.0;
                for reaction in &mut message.reactions {
                    // std::thread::sleep(const { Duration::from_millis(50) });
                    let emoji_name: &str = &reaction.emoji.name;

                    if matches!(
                        emoji_name,
                        "\u{2122}\u{FE0F}" | "\u{A9}\u{FE0F}" | "\u{AE}\u{FE0F}"
                    ) {
                        // For some fucking reason, there's two separate trademark emojis in Discord:
                        // The trademark symbol is U+2122 TRADE MARK '™'.
                        // If there is a U+FE0F "VARIATION SELECTOR-16" right after it, then it looks like an emoji.
                        // Discord fails to fetch reactions for the latter; it returns 400 Bad request "Unknown emoji".
                        // Older message reactions seem to use the latter variant, newer reactions use the bare symbol.
                        // This means that replacing the emoji in the query will not fix the issue, because then it
                        // just returns an empty list.
                        // I guess we have no choice but to skip this emoji.
                        // Edit: same thing for U+00A9 COPYRIGHT SIGN '©' and for U+00AE REGISTERED SIGN '®'.
                        println!("Skipping old trademark emoji reaction (Discord is stupid)");
                        continue;
                    }
                    let mut url = format!(
                        "{API_URL}/channels/{channel}/messages/{message_id}/reactions/{}",
                        urlencoding::encode(emoji_name)
                    );
                    if let Some(snowflake) = reaction.emoji.id {
                        _ = write!(url, "%3A{}", snowflake.0);
                    }
                    let mut reacted_users: Vec<User> = Vec::new();
                    let mut after_user: Option<Snowflake> = None;
                    loop {
                        let limit = 100;
                        let mut req = client.get(&url).query(&[("limit", limit.to_string())]);
                        if let Some(user_id) = after_user {
                            req = req.query(&[("after", user_id.0.to_string().as_str())]);
                        }
                        let users: Vec<User> = send_request(req);
                        if users.is_empty() {
                            break;
                        }
                        reacted_users.extend_from_slice(&users);
                        if reacted_users.len() < limit {
                            break;
                        }
                        if after_user.is_none() {
                            println!("(Message has a lot of reactions, please wait a while...)");
                        }
                        after_user = Some(reacted_users.last().unwrap().id);
                    }
                    reaction.emoji.users = reacted_users;
                }

                let reactor_count = message.reacted_user_count();
                let reactions = DisplayReactions(&message.reactions);
                println!(
                    "\x1B[96m({num}/{msg_count} | {batch_num}/{total_results})\x1B[0m Message {message_id} \
                    in {channel_name} has \x1B[1m{reactor_count}\x1B[0m reactors: {reactions}"
                );

                let path = format!("scrapedata/messages/{channel}.json");
                let mut file = std::fs::File::options()
                    .append(true)
                    .create(true)
                    .open(path)
                    .expect("failed to open message file");
                serde_json::to_writer(&mut file, &message)
                    .expect("failed to write message json to file");
                file.write_all(b"\n").unwrap();
                drop(file);

                _ = progress.insert(*channel, Some(message_id));
                save_progress(&progress);
            }

            if total_message_count < MESSAGE_BATCH {
                _ = progress.insert(*channel, None);
                save_progress(&progress);
                break;
            }

            _ = progress.insert(*channel, Some(earliest_message_id));
            save_progress(&progress);
        }
        println!("\n============================");
    }

    println!("All done!");
}
