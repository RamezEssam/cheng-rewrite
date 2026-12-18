//! Prints varied, balanced opening positions for test matches.
//!
//! Without them two engines would play the same few games over and over. Each
//! position comes from random moves and is kept only if a short search finds it
//! roughly equal. The random numbers are fixed, so the output never changes
//! unless the engine does.
//!
//! `cargo run --release --example openings > tools/openings.epd`

use std::collections::HashSet;

use cheng::position::{History, Position};
use cheng::search::{SearchLimits, Searcher, TranspositionTable};

const COUNT: usize = 1_000;
const RANDOM_MOVES: usize = 8;

/// The largest advantage for either side, in centipawns.
const MAX_SCORE: i32 = 60;
const DEPTH: u16 = 8;

fn main() {
    let mut state = 0x9E37_79B9_7F4A_7C15;
    let mut seen = HashSet::new();
    while seen.len() < COUNT {
        let Some(position) = random_position(&mut state) else {
            continue;
        };
        if is_balanced(&position) && seen.insert(position.hash()) {
            // EPD is a FEN without the two counters
            let fen = position.to_fen();
            let fields: Vec<&str> = fen.split(' ').take(4).collect();
            println!("{}", fields.join(" "));
        }
    }
}

/// Plays random moves from the start, or returns `None` if the game ends.
fn random_position(state: &mut u64) -> Option<Position> {
    let mut position = Position::from_fen(Position::START_FEN).ok()?;
    for _ in 0..RANDOM_MOVES {
        let moves = position.legal_moves();
        // xorshift
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        let choice = usize::try_from(*state >> 33).ok()?;
        position = position.make_move(*moves.get(choice.checked_rem(moves.len())?)?);
    }
    (!position.legal_moves().is_empty() && !position.in_check()).then_some(position)
}

fn is_balanced(position: &Position) -> bool {
    let mut table = TranspositionTable::new(1);
    let result =
        Searcher::new(&mut table, History::new()).search(position, &SearchLimits::depth(DEPTH));
    result.score.abs() <= MAX_SCORE
}
