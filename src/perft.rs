//! Counting move sequences, to check the move generator against known totals.

use crate::chess_move::Move;
use crate::position::Position;

/// The number of move sequences of exactly `depth` moves.
#[must_use]
pub fn perft(position: &Position, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let moves = position.legal_moves();
    if depth == 1 {
        return moves.len() as u64;
    }
    moves
        .iter()
        .map(|&mv| perft(&position.make_move(mv), depth - 1))
        .sum()
}

/// `perft` split by first move. `depth` must be at least 1.
///
/// To find a move generator bug, compare this with another engine, play the
/// move whose count differs, and repeat one level deeper.
#[must_use]
pub fn divide(position: &Position, depth: u32) -> Vec<(Move, u64)> {
    position
        .legal_moves()
        .iter()
        .map(|&mv| (mv, perft(&position.make_move(mv), depth - 1)))
        .collect()
}
