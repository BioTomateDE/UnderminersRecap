mod embed;
mod evaluate;
mod markdown;
mod message;
mod scrape;
mod snowflake;

use clap::Parser;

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
    (823973141088567346, "underminecraft"), // (needs role)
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

const OTHER_CHANNELS: &[(u64, &str)] = &[
    (576960016452419595, "github-updates"),
    (977275242386952233, "other-githubs"),
    (592091622590906371, "reddit-webhook"),
    (617135933782884368, "faq"),
    (888960115330387979, "welcomes"),
    (659282384813817875, "ness"),
];

/// Not yet stable
#[derive(Debug, Parser)]
enum Args {
    /// Scrape messages from all channels
    Scrape {
        /// Your Discord token. If unspecified, uses token.txt
        #[arg(long)]
        token: Option<String>,
    },
    // Evaluate results and write markdown files
    Eval,
}

fn main() {
    match Args::parse() {
        Args::Scrape { token } => {
            let token = token.unwrap_or_else(|| {
                std::fs::read_to_string("token.txt")
                    .expect("could not read token.txt")
                    .trim()
                    .to_owned()
            });
            crate::scrape::scrape(&token);
        }
        Args::Eval => crate::evaluate::eval(),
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

fn try_get_channel_name(id: u64) -> Option<&'static str> {
    CHANNELS.iter().chain(OTHER_CHANNELS).find(|x| x.0 == id).map(|x| x.1)
}

#[track_caller]
fn get_channel_name(id: u64) -> &'static str {
    try_get_channel_name(id).unwrap_or_else(|| panic!("could not find channel with id {id}"))
}
