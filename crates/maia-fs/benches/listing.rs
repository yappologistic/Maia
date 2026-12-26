//! How long the parts of a list take on a real tree: `cargo bench -p maia-fs -- /usr`.
#![expect(
    clippy::print_stdout,
    clippy::unwrap_used,
    reason = "it reports to a person"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use maia_base::Wake;
use maia_base::people;
use maia_base::work::Cancel;
use maia_fs::gather::{All, Gather, Piece, read_folder};
use maia_fs::listing::Listing;
use maia_fs::look::SortKey;
use maia_fs::query::parse;
use maia_fs::stats;
use maia_fs::view::{Ask, Shape, build};
use maia_fs::walk::Options;

/// The median of a few runs.
fn time<T>(what: &str, mut run: impl FnMut() -> T) -> T {
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..7 {
        let begun = Instant::now();
        last = Some(run());
        times.push(begun.elapsed());
    }
    times.sort();
    println!(
        "{:>9.2} ms  {what}",
        times.get(3).unwrap().as_secs_f64() * 1e3
    );
    last.unwrap()
}

fn read(root: &Path) -> Listing {
    let options = Options {
        hidden: true,
        other_disks: false,
        threads: 0,
    };
    let mut gather = Gather::below(root.to_path_buf(), options, All, Wake::none());
    let mut listing = Listing::new(root);
    while !gather.is_done() {
        match gather.take() {
            Some(Piece::Part(batch)) => listing.push(batch),
            _ => std::thread::sleep(Duration::from_micros(200)),
        }
    }
    listing
}

fn main() {
    let root = std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let root = PathBuf::from(root.unwrap_or_else(|| "/usr".into()));
    let listing = time("read everything below", || read(&root));
    println!("{:>9} items, {} KB", listing.end(), listing.memory() / 1024);
    time("add up everything below", || {
        stats::count(&root, 0, &Cancel::new())
    });
    for big in ["share/doc", "lib/x86_64-linux-gnu", "bin"] {
        let folder = root.join(big);
        if folder.is_dir() {
            let read = time(&format!("read {big}"), || {
                read_folder(&folder, "".as_ref()).unwrap()
            });
            println!("{:>9} items", read.len());
        }
    }
    let mut ask = Ask::new(listing);
    (ask.shape, ask.show_hidden, ask.show_system) = (Shape::Flat, true, true);
    let queries = "|lib|lib size>10k|lib modified<1y size>1k|lib -test ext:so,h,py|/^lib.*\\.so(\\.\\d+)*$/|re:^[a-m] -ext:gz,png modified>30d owner:root|type:png|*.h -name:config";
    for query in queries.split('|') {
        ask.filter = Arc::new(parse(query, ask.now, &people::numbers));
        let view = time(&format!("list with filter {query:?}"), || {
            build(&ask, &Cancel::new()).unwrap()
        });
        println!("{:>9} shown", view.items.len());
    }
    ask.filter = Arc::default();
    for key in [SortKey::Size, SortKey::Modified, SortKey::Type] {
        ask.settings.sort = key;
        time(&format!("list by {key:?}"), || {
            build(&ask, &Cancel::new()).unwrap()
        });
    }
}
