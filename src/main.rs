use std::io;

use cheng::{bench, uci};

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("bench") {
        let (nodes, time) = bench::run(bench::DEPTH);
        println!("{}", bench::summary(nodes, time));
        return Ok(());
    }
    uci::run(io::stdin().lock(), io::stdout())
}
