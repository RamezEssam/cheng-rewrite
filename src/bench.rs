//! A fixed workload: the same search always visits the same number of positions.
//!
//! If the number changes, the search behaves differently. That's expected after
//! changing the evaluation or the pruning, and a bug after a pure speedup.

use std::time::Duration;

use crate::position::{History, Position};
use crate::search::{SearchLimits, Searcher, TranspositionTable};

/// The depth used by the `bench` command.
pub const DEPTH: u16 = 10;

/// Openings, middlegames, endgames and a few special cases.
const POSITIONS: [&str; 12] = [
    Position::START_FEN,
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
    "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
    "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3",
    "r1bq1rk1/pp2bppp/2n1pn2/2pp4/3P1B2/2PBPN2/PP1N1PPP/R2QK2R w KQ - 4 8",
    "3r1rk1/p1q2ppp/1p2pn2/2p5/8/1PB1PN2/P1Q2PPP/3R1RK1 b - - 0 18",
    "2r3k1/pp3ppp/4pn2/3p4/3P4/2P1PN2/PP3PPP/2R3K1 w - - 0 22",
    "8/5pk1/4p1p1/3pP2p/3P3P/5PP1/3B2K1/2n5 w - - 0 35",
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    "8/8/1p1k4/p1p2r2/P1P5/1P1K4/5R2/8 w - - 0 40",
    "8/k7/3p4/p2P1p2/P2P1P2/8/8/K7 w - - 0 1",
];

/// Searches every position to `depth`. Returns the number of positions visited
/// and the time it took.
///
/// # Panics
///
/// Never: the positions are fixed and valid.
#[must_use]
pub fn run(depth: u16) -> (u64, Duration) {
    let mut nodes = 0;
    let mut time = Duration::ZERO;
    for fen in POSITIONS {
        let position = Position::from_fen(fen).expect("bench positions are valid");
        let mut table = TranspositionTable::new(16);
        let mut searcher = Searcher::new(&mut table, History::new());
        let result = searcher.search(&position, &SearchLimits::depth(depth));
        nodes += result.nodes;
        time += result.time;
    }
    (nodes, time)
}

/// The line to show for the result of [`run`].
#[must_use]
pub fn summary(nodes: u64, time: Duration) -> String {
    format!("{nodes} nodes {} nps", nodes_per_second(nodes, time))
}

pub(crate) fn nodes_per_second(nodes: u64, time: Duration) -> u128 {
    u128::from(nodes) * 1_000_000 / time.as_micros().max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_count_is_stable() {
        let (first, _) = run(4);
        let (second, _) = run(4);
        assert_eq!(first, second);
    }
}
