use std::path::PathBuf;

use scraper::{Html, Selector};
use url::Url;

#[derive(Debug, Clone)]
pub struct BskyPostData {
    /// Format: `{display_name} (@{username})`
    pub author: String,

    /// Profile picture of the author user.
    /// Probably starts with `https://cdn.bsky.app/img/avatar/plain/did:plc:`.
    pub author_avatar_url: Url,

    /// The post content. Can be empty for media-only posts.
    pub description: String,

    /// When the post was crated.
    pub timestamp: jiff::Timestamp,

    /// Image or video (or nothing).
    pub medium: Medium,

    /// Like/repost/reply counts.
    pub stats: Stats,
}

#[derive(Debug, Clone, Default)]
pub enum Medium {
    #[default]
    None,
    Image {
        /// Probably starts with `https://cdn.bsky.app/img/feed_fullsize/plain/did:plc:`.
        url: Url,
    },
    Video {
        /// Probably starts with `https://bracket.us-west.host.bsky.network/xrpc/com.atproto.sync.getBlob?`.
        url: Url,
    },
}

#[derive(Debug, Clone)]
pub struct Stats {
    pub likes: u64,
    pub reposts: u64,
    pub replies: u64,
}

pub fn get_bluesky(mut url: Url) -> BskyPostData {
    match url.scheme() {
        "http" => url.set_scheme("https").unwrap(),
        "https" => {}
        other => panic!("invalid url scheme {other}"),
    }
    match url.domain() {
        Some("bsky.app") => url.set_host(Some("bskyx.app")).unwrap(),
        Some("bskyx.app") => {}
        Some(other) => panic!("non-bluesky domain {other}"),
        None => panic!("no domain in url"),
    }
    assert_eq!(url.domain(), Some("bskyx.app"));
    let mut parts = url.path_segments().expect("no path in url");
    assert_eq!(parts.next(), Some("profile"));
    let username: &str = parts.next().expect("missing username");
    assert_eq!(parts.next(), Some("post"));
    let post_id: &str = parts.next().expect("missing post id");
    assert_eq!(parts.next(), None);

    assert!(!username.is_empty(), "username is empty");
    let user = if let Some(did) = username.strip_prefix("did:plc:") {
        assert!(did.chars().all(validate_did_char), "invalid user did {username:?}");
        did.to_owned()
    } else {
        assert!(!username.starts_with('.'), "username starts with a dot: {username:?}");
        assert!(!username.ends_with('.'), "username ends with a dot: {username:?}");
        assert!(username.chars().all(validate_username_char), "invalid username {username:?}");
        format!("@{username}")
    };

    assert_eq!(post_id.len(), 13);
    assert!(post_id.chars().all(validate_did_char), "bad post id {post_id:?}");

    let cache_path = PathBuf::from(format!("scrapedata/embedcache/{user}_{post_id}.html"));
    let html_string: String = match std::fs::read_to_string(&cache_path) {
        Ok(string) => string,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let resp = reqwest::blocking::get(url).expect("failed to send request");
            _ = resp.error_for_status_ref().expect("bad response status");
            let text = resp.text().expect("failed to get response text");
            std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
            std::fs::write(cache_path, &text).expect("failed to write embed cache file");
            text
        }
        Err(e) => panic!("failed to read cache embed file: {e}"),
    };

    let html = scraper::html::Html::parse_document(&html_string);
    drop(html_string);
    extract_post_data(&html)
}

fn extract_post_data(html: &Html) -> BskyPostData {
    let mut author = None;
    let mut author_avatar_url = None;
    let mut description = None;
    let mut timestamp = None;
    let mut image_url = None;
    let mut video_url = None;
    let mut stats = None;

    for meta in html.select(&Selector::parse("meta").unwrap()) {
        let Some(property) = meta.attr("property") else {
            continue;
        };
        let content = meta.attr("content").expect("missing `content` attribute");
        match property {
            "og:description" => description = Some(content),
            "og:title" => author = Some(content),
            "article:published_time" => timestamp = Some(content.parse().expect("bad timestamp")),
            "og:image" => image_url = Some(Url::parse(content).expect("bad image url")),
            "og:video" => video_url = Some(Url::parse(content).expect("bad video url")),
            _ => {}
        }
    }

    for link in html.select(&Selector::parse("link").unwrap()) {
        if link.attr("rel") != Some("alternate") {
            continue;
        }
        let href = link.attr("href").expect("missing href for link tag");
        let url = url::Url::parse(href).expect("bad href in link tag");

        let mut likes = None;
        let mut reposts = None;
        let mut replies = None;

        for (key, value) in url.query_pairs() {
            match &*key {
                "likes" => likes = Some(value.parse().expect("bad like count")),
                "reposts" => reposts = Some(value.parse().expect("bad repost count")),
                "replies" => replies = Some(value.parse().expect("bad reply count")),
                "avatar" => author_avatar_url = Some(Url::parse(&value).expect("bad avatar url")),
                _ => {}
            }
        }

        stats = Some(Stats {
            likes: likes.expect("missing like count"),
            reposts: reposts.expect("missing repost count"),
            replies: replies.expect("missing reply count"),
        });
    }

    let author_avatar_url = author_avatar_url.expect("missing author avatar");
    let medium = if let Some(url) = video_url {
        // For videos, the image URL is also always set (video thumbnail).
        Medium::Video { url }
    } else if let Some(url) = image_url
        && url != author_avatar_url
    {
        Medium::Image { url }
    } else {
        Medium::None
    };

    let mut description = description.expect("missing description").to_owned();
    if let Some(idx) = description.rfind("\n\n↪ Replying to ") {
        _ = description.drain(idx..);
    }

    BskyPostData {
        author: author.expect("missing author").to_owned(),
        author_avatar_url,
        description,
        timestamp: timestamp.expect("missing timestamp"),
        medium,
        stats: stats.expect("missing stats"),
    }
}

const fn validate_username_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-'
}

const fn validate_did_char(c: char) -> bool {
    // base32
    c.is_ascii_lowercase() || matches!(c, '2'..='7')
}
