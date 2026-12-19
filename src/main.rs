mod message;
mod snowflake;

use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

use clap::Parser;
use reqwest::blocking::Response;

use crate::{
    message::{DisplayReactions, Message, MessageFlags, User},
    snowflake::Snowflake,
};

const API_URL: &str = "https://discord.com/api/v9";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:159.0) Gecko/20100101 Firefox/159.0";
const SERVER: u64 = 566861759210586112;
const CHANNELS: &[(u64, &str)] = &[
    (568157776929488916, "rules"),
    (589826508957286400, "announcements"),
    (604807700156514304, "undernet"),
    (640898433594687525, "temmie-zone"),
    (604807820650741791, "showcase"),
    (1519743359395303547, "dr-ch-5-showcase"),
    (1108602140617887815, "your-creations"),
    (1108782890101256364, "not-your-art"),
    (568625491876118528, "undermining"),
    (566864888954093589, "undermodding"),
    (568950566122946580, "tool-development"),
    (589987720483307540, "gamemaker"),
    (674139062709387264, "underbugs"),
    (737368823262478446, "technical"),
    (824382000621289492, "undertas"),
    (822237986863054860, "consoles-workshop"),
    (586954521880690690, "help"),
    (586954547893633093, "memes"),
    (834683388031270912, "garf-zone"),
    (823973141088567346, "underminecraft"), // (NEEDS ROLE)
    (642907741131767818, "hopes-and-dreams"),
    (566861759210586114, "general"),
    (569986944394592264, "off-topic"),
    (1359028562493050911, "cheese"),
    (887879539278098483, "dr-general"),
    (888061784357998619, "dr-theories"),
    (888061949902995507, "dr-deltamining"),
    (888830792933986375, "dr-modding"),
    (889170998765715486, "dr-help"),
    (888608522818949161, "dr-bugs"),
    (926862070287310848, "dr-ch-5-theories"),
    (914390374666080256, "dr-ch-5-memes"),
    (1380270292848607242, "dr-ch-5-fanart"),
    (613089879567499475, "art-legacy"),
    (856037677216301056, "nerd-fridge"),
    (788829862668271647, "starboard"),
    (586952180326596609, "music"),
    (586954547893633093, "memes"),
    (588041777324228656, "bot-commands"),
    (586960112321822741, "indie"),
];

const MESSAGE_BATCH: u64 = 100;

const TOKEN: &str = include_str!("../token.txt");

/// Not yet stable
#[derive(Debug, Parser)]
enum Args {
    Scrape {
        #[arg(long)]
        refresh: bool,
    },
    Eval {
        /// Format as plain text instead of markdown
        #[arg(long)]
        plain: bool,
    },
}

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

fn deserialize_json<T: serde::de::DeserializeOwned>(string: String) -> T {
    let de = &mut serde_json::Deserializer::from_str(&string);
    let error = match serde_path_to_error::deserialize(de) {
        Ok(x) => return x,
        Err(e) => e,
    };
    let path = error.path();
    println!("\x1B[31;1mJSON Error\x1B[22m at `\x1B[95m{path}\x1B[31m`\x1B[0m");
    let error = ::format_serde_error::SerdeError::new(string, error.into_inner());
    println!("{error}");
    std::process::exit(1);
}

fn save_progress(progress: &BTreeMap<u64, Option<u64>>) {
    let text = serde_json::to_string_pretty(progress).expect("progress json serialization failed");
    std::fs::write("progress.json", text).expect("failed to save progress file");
}

fn main() {
    match Args::parse() {
        Args::Scrape { refresh } => scrape(refresh),
        Args::Eval { plain } => eval(plain),
    }
}

fn scrape(refresh: bool) {
    let mut progress: BTreeMap<u64, Option<u64>> = match std::fs::read_to_string("progress.json") {
        Ok(string) => deserialize_json(string),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => panic!("Failed to read progress file: {e}"),
    };
    std::fs::create_dir_all("messages").unwrap();

    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("Authorization", reqwest::header::HeaderValue::from_static(TOKEN.trim()));
    let client = reqwest::blocking::Client::builder()
        .default_headers(headers)
        .user_agent(USER_AGENT)
        .build()
        .unwrap();

    println!("Initialized");

    'channel: for (channel, channel_name) in CHANNELS {
        if !refresh && progress.get(channel) == Some(&None) {
            // exhausted channel
            continue;
        }

        let mut url = format!("{API_URL}/guilds/{SERVER}/messages/search?channel_id={channel}");
        if let Some(Some(message_id)) = progress.get(channel) {
            // The name `max_id` is slightly misleading; it is excluded.
            url += &format!("&max_id={message_id}");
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
                println!("Fetching channel {channel_name:?} before {message_id}")
            } else {
                println!("Fetching channel {channel_name:?}");
            };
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
                        url += &format!("%3A{}", snowflake.0);
                    };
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

                let path = format!("messages/{channel}.json");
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

fn eval(plain: bool) {
    assert!(std::fs::exists("messages").unwrap(), "needs messages dir");
    let instant = Instant::now();
    let mut map: BTreeMap<u64, Vec<Message>> = BTreeMap::new();

    for &(channel, channel_name) in CHANNELS {
        let path = format!("messages/{channel}.json");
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
        map.insert(channel, messages);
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
        messages.sort_by_key(|x| usize::MAX - x.reacted_user_count());
        //messages.drain(messages.len().min(10)..);
        messages.retain(|x| x.reacted_user_count() > 5);
    }
    let duration = instant.elapsed();
    println!("Took {duration:.2?} to sort messages by reaction user count");

    if plain {
        plain_printing(&map);
    } else {
        markdown_printing(&map).expect("bad evil io error");
    }
}

fn find_popular_emojis(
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
                    popular_emojis.insert(key, old + reaction.count);
                }
            }
        }
    }
    let mut popular_emojis: Vec<(&String, Option<Snowflake>, u64)> =
        popular_emojis.into_iter().map(|x| (x.0.0, x.0.1, x.1)).collect();
    popular_emojis.sort_unstable_by_key(|x| u64::MAX - x.2);
    // _ = popular_emojis.drain(popular_emojis.len().min(20)..);
    popular_emojis.retain(|x| x.2 >= 20);
    popular_emojis
}

fn find_top_reactors(map: &BTreeMap<u64, Vec<Message>>) -> Vec<(&User, u64)> {
    let mut reactors: HashMap<&User, u64> = HashMap::new();
    for messages in map.values() {
        for message in messages {
            for reaction in &message.reactions {
                for user in &reaction.emoji.users {
                    if let Some(old) = reactors.insert(user, 1u64) {
                        reactors.insert(user, old + 1);
                    }
                }
            }
        }
    }

    let mut reactors: Vec<(&User, u64)> = reactors.into_iter().collect();
    reactors.sort_unstable_by_key(|x| u64::MAX - x.1);
    reactors.drain(reactors.len().min(420)..);
    reactors
}

fn makefile(path: impl AsRef<Path>) -> std::io::Result<File> {
    let mut file = File::options().create(true).truncate(true).write(true).open(path)?;
    writeln!(file, "[Go back](/README.md)\n")?;
    Ok(file)
}

fn markdown_printing(map: &BTreeMap<u64, Vec<Message>>) -> std::io::Result<()> {
    std::fs::create_dir_all("channels")?;

    let mut all_messages: Vec<(&Message, u64)> = Vec::new();
    for (&channel, messages) in map {
        if messages.is_empty() {
            continue;
        }
        let channel_name = get_channel_name(channel);
        let file = &mut makefile(format!("channels/{channel_name}.md"))?;
        for (num, msg) in messages.iter().enumerate() {
            if !matches!(channel_name, "rules" | "announcements") {
                all_messages.push((msg, channel));
            }
            write_message_markdown(msg, file, num + 1, channel, channel_name, false)?;
        }
    }

    all_messages.sort_by_key(|x| usize::MAX - x.0.reacted_user_count());

    let file = &mut makefile("GLOBAL.md")?;
    writeln!(
        file,
        "*Note: The rules and announcements channels have been excluded from \
        this list. You can still view them in their per-channel list.*\n"
    )?;
    for (num, (msg, channel)) in all_messages.iter().enumerate().take(500) {
        let channel_name = get_channel_name(*channel);
        write_message_markdown(msg, file, num + 1, *channel, channel_name, true)?;
    }

    let file = &mut makefile("EMOJIS.md")?;
    writeln!(
        file,
        "*Note: The rules channel is excluded from this list since it features reaction-roles.*\n"
    )?;
    for (num, (name, id, count)) in find_popular_emojis(map).iter().enumerate() {
        let num = num + 1;
        let emoji =
            if let Some(id) = id { resolve_emoji(id.0, name, false) } else { name.to_string() };
        writeln!(file, "{num}. {emoji} – {count} reactions")?;
    }

    let file = &mut makefile("REACTORS.md")?;
    for (num, (user, count)) in find_top_reactors(map).iter().enumerate() {
        let num = num + 1;
        writeln!(file, "{num}. {} reacted **{count}** times", user_name(user))?;
    }

    Ok(())
}

fn write_message_markdown(
    msg: &Message,
    file: &mut File,
    num: usize,
    channel: u64,
    channel_name: &str,
    global: bool,
) -> std::io::Result<()> {
    let reactors = msg.reacted_user_count();
    let author = user_name(&msg.author);

    write!(file, "## {num}{} - {reactors} reactors", place_number(num))?;
    if global {
        write!(file, " ({channel_name})")?;
    }
    writeln!(file)?;

    for (idx, reaction) in msg.reactions.iter().enumerate() {
        write!(file, "{} ", reaction.count)?;
        let name = &reaction.emoji.name;
        if let Some(id) = reaction.emoji.id {
            write!(file, "{}", resolve_emoji(id.0, name, false))?;
        } else {
            write!(file, "{name}")?;
        }
        if idx != msg.reactions.len() - 1 {
            write!(file, " | ")?;
        }
    }
    writeln!(file)?;

    writeln!(file, "- [Message link](https://discord.com/channels/{SERVER}/{channel}/{})", msg.id,)?;
    writeln!(file, "- Posted at {} by {author}", msg.id.timestamp().strftime("%F"))?;

    let mut noter = NoteWriter::new(file);
    if msg.message_type != Default::default() {
        write!(noter, "{:?}", msg.message_type)?;
    }
    for (flag_name, flag) in msg.flags.iter_names() {
        if flag == MessageFlags::SHOULD_SHOW_LINK_NOT_DISCORD_WARNING {
            continue;
        }
        write!(noter, "{flag_name}")?;
    }
    if msg.pinned {
        write!(noter, "Pinned")?;
    }
    if msg.mention_everyone {
        write!(noter, "Mentions \\@everyone")?;
    }
    noter.finish()?;

    for line in msg.content.lines() {
        let mut line = line.replace("@", "\\@"); // breaks in code but whatever
        while let Some(idx) = line.rfind("<:").or_else(|| line.rfind("<a:")) {
            let animated = line[idx..].starts_with("<a:");
            let end = idx + line[idx..].find(">").expect("unclosed custom emoji");
            let start = if animated { idx + 3 } else { idx + 2 };
            let slice = &line[start..end];
            let (name, id) = slice.split_once(':').expect("no colon in custom emoji");
            if !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                panic!("bad emoji name {name:?}");
            }
            let id = id.parse::<u64>().expect("bad emoji id");
            let img_tag = resolve_emoji(id, name, animated);
            line.replace_range(idx..=end, &img_tag);
        }
        writeln!(file, "> {line}")?;
    }

    for (num, attachment) in msg.attachments.iter().enumerate() {
        let num = num + 1;
        let url = &attachment.url;
        writeln!(file, "<img height=420 alt=\"Attachment #{num}\" src={url:?}>")?;
    }

    writeln!(file)
}

fn user_name(user: &User) -> String {
    if let Some(display_name) = &user.global_name {
        format!("**{display_name}**")
    } else {
        format!("\\@{}", user.username)
    }
}

fn place_number(n: usize) -> &'static str {
    match n % 10 {
        1 if n != 11 => "st",
        2 if n != 12 => "nd",
        3 if n != 13 => "rd",
        _ => "th",
    }
}

fn resolve_emoji(id: u64, name: &str, animated: bool) -> String {
    format!(
        "<img height=20 align=\"absmiddle\" src=\"https://cdn.discordapp.com/emojis/{id}.webp{}\" alt={name:?}>",
        if animated { "?animated=true" } else { "" }
    )
}

fn get_channel_name(id: u64) -> &'static str {
    CHANNELS.iter().find(|x| x.0 == id).unwrap().1
}

fn plain_printing(map: &BTreeMap<u64, Vec<Message>>) {
    for (&channel, messages) in map {
        let channel_name = get_channel_name(channel);
        println!("============== {channel_name} ==============");
        for (num, msg) in messages.iter().enumerate() {
            let num = num + 1;
            let message_id = msg.id;
            println!(
                "\x1B[1;96m#{num}:\x1B[0m \x1B[1m{}\x1B[0m reactors - {}",
                msg.reacted_user_count(),
                DisplayReactions(&msg.reactions),
            );
            println!("Link: https://discord.com/channels/{SERVER}/{channel}/{message_id}");
            print!("Type: {:?} | Flags: {:?}", msg.message_type, msg.flags);
            if msg.pinned || msg.mention_everyone {
                print!(" | ");
                if msg.pinned {
                    print!("Pinned");
                }
                if msg.mention_everyone {
                    if msg.pinned {
                        print!(", ");
                    }
                    print!("Mentions everyone");
                }
            }
            println!();
            println!(
                "Author: {:?}{} ({})",
                msg.author.global_name.as_deref().unwrap_or(&msg.author.username),
                if msg.author.bot { " [BOT]" } else { "" },
                msg.author.id,
            );
            if !msg.content.is_empty() {
                println!("Content: {}", ::strip_ansi_escapes::strip_str(&msg.content));
            }
            for att in &msg.attachments {
                println!("Attachment: {}", att.url);
            }
            println!();
        }
        println!();
    }
}

struct NoteWriter<'a> {
    file: &'a mut File,
    written: bool,
}

impl<'a> NoteWriter<'a> {
    fn new(file: &'a mut File) -> Self {
        Self { file, written: false }
    }

    fn write_fmt(&mut self, args: core::fmt::Arguments) -> std::io::Result<()> {
        if self.written {
            write!(self.file, " | ")
        } else {
            self.written = true;
            write!(self.file, "- ")
        }?;
        self.file.write_fmt(args)
    }

    fn finish(self) -> std::io::Result<()> {
        if self.written { writeln!(self.file) } else { Ok(()) }
    }
}
