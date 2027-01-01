//! Asks the network this computer is in who is there, or takes a first look at one address. For
//! trying the searches against real devices:
//!
//! ```text
//! cargo run -p nocturne-netprobe --example who_is_there                 # everybody here
//! cargo run -p nocturne-netprobe --example who_is_there -- 192.168.1.10 # one device
//! ```

use futures::StreamExt;
use nocturne_identify::{Observation, Packs};
use nocturne_netprobe::finders::common::Common;
use nocturne_netprobe::finders::{self, Search, Targets};
use nocturne_netprobe::traces::{Direct, Look, first_look};

fn print(seen: &[Observation]) {
    for seen in seen {
        let note = seen.note.as_deref().unwrap_or_default();
        println!(
            "  {:<22} {:?} {} {note}  [{}]",
            seen.field, seen.state, seen.value, seen.via
        );
    }
}

async fn run(
    name: &str,
    mut search: Search,
    read: impl Fn(&finders::Heard) -> Result<Vec<Observation>, String>,
) {
    println!("== {name}");
    while let Some(heard) = search.next().await {
        println!("{} by {}", heard.from, heard.card.name);
        match read(&heard) {
            Ok(seen) => print(&seen),
            Err(why) => println!("  {why}"),
        }
    }
    println!("  {:?}", search.report());
}

#[tokio::main]
async fn main() {
    let packs = Packs::built_in();
    if let Some(address) = std::env::args().nth(1) {
        let Ok(address) = address.parse() else {
            eprintln!("{address} is no address");
            std::process::exit(2);
        };
        let looked = first_look(&Direct(address), &Look::new(&packs)).await;
        print(&looked.seen);
        let now = chrono::Utc::now().timestamp_millis();
        println!("{:#?}", packs.identify(&looked.seen, now).kind);
        println!(
            "left: {:?}, {} connections",
            looked.left, looked.connections
        );
        return;
    }
    let cards = finders::cards();
    println!("{cards:?}");
    for finder in packs.finders().filter(|finder| finder.on) {
        // Only searches that use a number look at it, and this one is good enough to try them.
        let number = "7b0a0000-0000-4000-8000-000000000001";
        let everybody = Targets::Everybody {
            cards: cards.clone(),
        };
        let search = finders::ask(finder.question(number), everybody);
        run(&finder.name, search, |heard| {
            finder
                .read(number, &heard.bytes, heard.at, &heard.from.to_string())
                .map_err(|why| why.to_string())
        })
        .await;
    }
    for question in [Common::Onvif, Common::Mdns, Common::Ssdp]
        .into_iter()
        .flat_map(Common::questions)
    {
        let everybody = Targets::Everybody {
            cards: cards.clone(),
        };
        let search = finders::ask(question.packet.clone(), everybody);
        run(question.common.id(), search, |heard| {
            question
                .read(heard)
                .map(|read| read.seen)
                .map_err(|why| why.to_string())
        })
        .await;
    }
}
