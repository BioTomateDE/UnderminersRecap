use std::cmp::Reverse;
use std::{collections::BTreeMap, fs::File, io::Write, path::Path};

use url::Url;

use crate::embed::{BskyPostData, Medium, Stats};
use crate::evaluate::{find_popular_emojis, find_top_reactors};
use crate::message::{Message, MessageFlags, MessageKind, User};
use crate::{SERVER, get_channel_name};

type Res = std::io::Result<()>;

pub fn print_markdown(map: &BTreeMap<u64, Vec<Message>>) -> Res {
    std::fs::create_dir_all("channels")?;

    let mut all_messages: Vec<(&Message, u64)> = Vec::new();
    for (&channel, messages) in map {
        if messages.is_empty() {
            continue;
        }
        let channel_name = get_channel_name(channel);
        assert!(
            channel_name.chars().all(|c| c == '-' || c.is_ascii_alphanumeric()),
            "bad channel name"
        );
        let file = &mut create_file(format!("channels/{channel_name}.md"))?;
        for (num, msg) in messages.iter().enumerate() {
            if !matches!(channel_name, "rules" | "announcements") {
                all_messages.push((msg, channel));
            }
            write_message_markdown(msg, file, num + 1, channel, channel_name, false)?;
        }
    }

    all_messages.sort_by_key(|x| Reverse(x.0.reacted_user_count()));

    let file = &mut create_file("GLOBAL.md")?;
    writeln!(
        file,
        "*Note: The rules and announcements channels have been excluded from \
        this list. You can still view them in their per-channel list.*\n"
    )?;
    for (num, &(msg, channel)) in all_messages.iter().take(500).enumerate() {
        let channel_name = get_channel_name(channel);
        write_message_markdown(msg, file, num + 1, channel, channel_name, true)?;
    }

    let file = &mut create_file("EMOJIS.md")?;
    writeln!(
        file,
        "*Note: The rules channel is excluded from this list since it features reaction-roles.*\n"
    )?;
    for (num, (name, id, count)) in find_popular_emojis(map).iter().enumerate() {
        let num = num + 1;
        let emoji = if let Some(id) = id {
            resolve_custom_emoji(id.0, name, false)
        } else {
            (*name).clone()
        };
        writeln!(file, "{num}. {emoji} – {count} reactions")?;
    }

    let file = &mut create_file("REACTORS.md")?;
    for (num, (user, count)) in find_top_reactors(map).iter().enumerate() {
        let num = num + 1;
        writeln!(file, "{num}.  {} reacted **{count}** times", user_name(user))?;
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
) -> Res {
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
            validate_emoji_name(name);
            write!(file, "{}", resolve_custom_emoji(id.0, name, false))?;
        } else {
            write!(file, "{name}")?;
        }
        if idx != msg.reactions.len() - 1 {
            write!(file, " | ")?;
        }
    }
    writeln!(file)?;

    writeln!(file, "- [Message link](https://discord.com/channels/{SERVER}/{channel}/{})", msg.id)?;
    if !(msg.author.bot && matches!(channel_name, "undernet" | "temmie-zone" | "reddit-webhook")) {
        writeln!(file, "- Posted at {} by {author}", msg.id.timestamp().strftime("%F"))?;
    }

    let mut noter = NoteWriter::new(file);
    if msg.kind != MessageKind::default() {
        write!(noter, "{:?}", msg.kind)?;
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

    let content: String = escape(msg.content.clone(), false);
    for line in content.lines() {
        writeln!(file, "> {line}")?;
    }

    for url in find_urls(&content) {
        if matches!(url.domain(), Some("bsky.app" | "bskyx.app")) {
            let BskyPostData {
                author,
                author_avatar_url,
                description,
                timestamp,
                medium,
                stats: Stats { likes, reposts, replies },
            } = crate::embed::get_bluesky(url);
            writeln!(
                file,
                "\n> #### <img height=24 align=\"absmiddle\" alt=\"Bluesky profile picture of {author}\" src=\"{author_avatar_url}\"> {author}"
            )?;
            writeln!(file, "> - **💙 {likes} | ♻️ {reposts} | 🗨️ {replies}**")?;
            writeln!(file, "> - Posted at {}", timestamp.strftime("%F"))?;
            if !description.is_empty() {
                let description = escape(description, true);
                for line in description.lines() {
                    writeln!(file, "> {line}")?;
                }
                writeln!(file, ">")?;
            }
            match medium {
                Medium::None => {}
                Medium::Image { url } => {
                    writeln!(file, "> <img height=420 alt=\"Bluesky image\" src=\"{url}\">")?;
                }
                Medium::Video { url } => {
                    writeln!(file, "> ![Bluesky video]({url} Bluesky video)")?;
                }
            }
        }
    }

    for (num, attachment) in msg.attachments.iter().enumerate() {
        let num = num + 1;
        let url = &attachment.url;
        assert!(url.starts_with("https://"), "bad protocol for url {url:?}");
        writeln!(file, "<img height=420 alt=\"Attachment #{num}\" src={url:?}>")?;
    }

    writeln!(file)
}

fn user_name(user: &User) -> String {
    let User { username, global_name, id, .. } = user;
    if user.bot {
        return if let Some(display_name) = global_name {
            let display_name = escape(display_name.to_owned(), true);
            format!("**{display_name}** \\[BOT\\]")
        } else {
            // bots still use the old discriminator-based username system;
            // their usernames are basically also display names
            format!("\\@{} \\[BOT\\]", escape(username.to_owned(), true))
        };
    }
    if username == "Deleted User" {
        return format!("Deleted User ({id})");
    }
    assert!(validate_username(username), "bad username {username:?}");
    let username_link = format!("[\\@{username}](https://discord.com/users/{id})");
    if let Some(display_name) = global_name {
        let display_name = escape(display_name.to_owned(), true);
        format!("**{display_name}** ({username_link})")
    } else {
        username_link
    }
}

fn create_file(path: impl AsRef<Path>) -> std::io::Result<File> {
    let mut file = File::options().create(true).truncate(true).write(true).open(path)?;
    writeln!(file, "[Go back](/README.md)\n")?;
    Ok(file)
}

const fn place_number(n: usize) -> &'static str {
    match n % 10 {
        1 if n != 11 => "st",
        2 if n != 12 => "nd",
        3 if n != 13 => "rd",
        _ => "th",
    }
}

fn escape(mut string: String, strict: bool) -> String {
    let mut idx = 0;
    while let Some(ch) = string[idx..].chars().next() {
        if !strict {
            // TODO: also replace roles and users somehow?
            if ch == '`' {
                idx = skip_code(&string, idx);
                continue;
            }
            if string[idx..].starts_with("<:") {
                idx = replace_custom_emoji(&mut string, idx, false);
                continue;
            }
            if string[idx..].starts_with("<a:") {
                idx = replace_custom_emoji(&mut string, idx, true);
                continue;
            }
            if string[idx..].starts_with("<#") {
                idx = replace_channel_link(&mut string, idx);
                continue;
            }
            if string[idx..].starts_with("http://") || string[idx..].starts_with("https://") {
                // keep urls intact
                idx = string[idx..].find(char::is_whitespace).map_or(string.len(), |x| x + idx);
                continue;
            }
        }

        if matches!(ch, '<' | '@')
            || (strict && matches!(ch, |'*'| '_' | '#' | '[' | ']' | '`'))
            || (strict && starter_char(ch) && last_line_basically_empty(&string[..=idx]))
        {
            string.insert(idx, '\\');
            idx += 1;
        }
        idx += ch.len_utf8();
    }
    string
}

fn skip_code(string: &str, mut idx: usize) -> usize {
    let start_idx = idx;
    while string[idx..].starts_with('`') {
        idx += 1;
    }
    let depth = idx - start_idx;

    let mut cur_depth = 0;
    while let Some(ch) = string[idx..].chars().next() {
        idx += ch.len_utf8();
        if ch != '`' {
            cur_depth = 0;
            continue;
        }
        cur_depth += 1;
        if cur_depth >= depth {
            return idx;
        }
    }

    // code never closed
    string.len()
}

fn last_line_basically_empty(string: &str) -> bool {
    let line = string.lines().next_back().unwrap_or(string);
    line.trim().chars().all(starter_char)
}

const fn starter_char(c: char) -> bool {
    matches!(c, '>' | '-' | '*' | '+')
}

fn replace_custom_emoji(string: &mut String, idx: usize, animated: bool) -> usize {
    // TODO: also replace some builtin emojis like regional_indicator_a with https://discord.com/assets/14e7b7bb932136a4.svg
    let start = if animated { idx + 3 } else { idx + 2 };
    let end = start + string[start..].find('>').expect("unclosed custom emoji");
    let slice = &string[start..end];
    let (name, id) = slice.split_once(':').expect("no colon in custom emoji");
    validate_emoji_name(name);
    let id = id.parse::<u64>().expect("bad emoji id");
    let img_tag = resolve_custom_emoji(id, name, animated);
    string.replace_range(idx..=end, &img_tag);
    idx + img_tag.len()
}

fn replace_channel_link(string: &mut String, idx: usize) -> usize {
    let start = idx + 2;
    let end = start + string[start..].find('>').expect("unclosed channel link");
    let slice = &string[start..end];
    let id = slice.parse::<u64>().expect("bad channel id in link");
    let name = if let Some(name) = crate::try_get_channel_name(id) {
        format!("\\#{name}")
    } else {
        format!("\\#unknown-channel-{id}")
    };
    let new = format!("[{name}](https://discord.com/channels/{SERVER}/{id})");
    string.replace_range(idx..=end, &new);
    idx + new.len()
}

fn resolve_custom_emoji(id: u64, name: &str, animated: bool) -> String {
    format!(
        "<img height=20 align=\"absmiddle\" src=\"https://cdn.discordapp.com/emojis/{id}.webp{}\" alt={name:?}>",
        if animated { "?animated=true" } else { "" }
    )
}

fn validate_emoji_name(name: &str) {
    assert!(name.chars().all(|c| c.is_alphanumeric() || c == '_'), "bad emoji name {name:?}");
}

fn validate_username(username: &str) -> bool {
    username.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_')
}

fn find_urls(soup: &str) -> Vec<Url> {
    let mut idx = 0;
    let mut urls = Vec::new();
    while let Some(start) = find_http_schema(&soup[idx..]) {
        let start = idx + start;
        let end = soup[start..].find(char::is_whitespace).map_or(soup.len(), |x| x + start);
        let slice = &soup[start..end];
        match Url::parse(slice) {
            Ok(url) => urls.push(url),
            Err(e) => panic!("invalid url {slice:?}: {e}"),
        }
        idx = end;
    }
    urls
}

fn find_http_schema(string: &str) -> Option<usize> {
    string.find("https://").or_else(|| string.find("http://"))
}

struct NoteWriter<'a> {
    file: &'a mut File,
    written: bool,
}

impl<'a> NoteWriter<'a> {
    const fn new(file: &'a mut File) -> Self {
        Self { file, written: false }
    }

    fn write_fmt(&mut self, args: core::fmt::Arguments) -> Res {
        if self.written {
            write!(self.file, " | ")
        } else {
            self.written = true;
            write!(self.file, "- ")
        }?;
        self.file.write_fmt(args)
    }

    fn finish(self) -> Res {
        if self.written { writeln!(self.file) } else { Ok(()) }
    }
}
