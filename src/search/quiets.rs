//! Learning which quiet moves are worth trying first.

use super::MAX_PLY;
use crate::chess_move::Move;
use crate::types::{Color, Square};

/// No history score ever goes beyond this, in either direction.
pub(super) const MAX_HISTORY: i32 = 16_384;

/// The scores for the two killer moves. Both beat any history score.
const FIRST_KILLER: i32 = MAX_HISTORY + 2;
pub(super) const SECOND_KILLER: i32 = MAX_HISTORY + 1;
pub(super) const MAX_QUIET: i32 = FIRST_KILLER;

/// The most one result can add to a history score.
const MAX_BONUS: i32 = 1_200;

/// Quiet moves that have refuted something earlier in this search.
pub(super) struct QuietStats {
    /// The last two refutations at each ply. What works against one move there
    /// often works against its alternatives too.
    killers: Vec<[Option<Move>; 2]>,
    /// How well each move has done anywhere in the tree, by color, from and to.
    history: Vec<i32>,
}

impl QuietStats {
    pub(super) fn new() -> Self {
        Self {
            killers: vec![[None; 2]; usize::from(MAX_PLY) + 1],
            history: vec![0; Color::COUNT * 64 * 64],
        }
    }

    /// Higher is more promising, from `-MAX_HISTORY` to `MAX_QUIET`.
    pub(super) fn score(&self, side: Color, ply: u16, mv: Move) -> i32 {
        let killers = self.killers[usize::from(ply)];
        if killers[0] == Some(mv) {
            FIRST_KILLER
        } else if killers[1] == Some(mv) {
            SECOND_KILLER
        } else {
            self.history[history_index(side, mv.from(), mv.to())]
        }
    }

    /// Records that the quiet move `best` refuted the position, after the moves
    /// in `failed` had been tried without success. Only the quiet ones count.
    pub(super) fn record(
        &mut self,
        side: Color,
        ply: u16,
        depth: u16,
        best: Move,
        failed: &[Move],
    ) {
        let killers = &mut self.killers[usize::from(ply)];
        if killers[0] != Some(best) {
            *killers = [Some(best), killers[0]];
        }

        // deeper searches are better evidence
        let depth = i32::from(depth);
        let bonus = (depth * depth).min(MAX_BONUS);
        self.adjust(side, best, bonus);
        for &mv in failed.iter().filter(|mv| !mv.is_tactical()) {
            self.adjust(side, mv, -bonus);
        }
    }

    /// Moves a score towards `MAX_HISTORY`, or its negative. The closer it
    /// already is, the smaller the step, so it can never go past.
    fn adjust(&mut self, side: Color, mv: Move, bonus: i32) {
        let score = &mut self.history[history_index(side, mv.from(), mv.to())];
        *score += bonus - *score * bonus.abs() / MAX_HISTORY;
    }
}

fn history_index(side: Color, from: Square, to: Square) -> usize {
    (side.index() * 64 + from.index()) * 64 + to.index()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess_move::MoveFlag;

    const A: Move = Move::new(Square::G1, Square::F3, MoveFlag::Quiet);
    const B: Move = Move::new(Square::B1, Square::C3, MoveFlag::Quiet);
    const C: Move = Move::new(Square::E2, Square::E4, MoveFlag::DoublePush);

    #[test]
    fn keeps_the_last_two_different_killers() {
        let mut stats = QuietStats::new();
        let white = Color::White;
        stats.record(white, 3, 1, A, &[]);
        stats.record(white, 3, 1, B, &[]);
        assert_eq!(stats.killers[3], [Some(B), Some(A)]);
        // the same one again must not push the other out
        stats.record(white, 3, 1, B, &[]);
        assert_eq!(stats.killers[3], [Some(B), Some(A)]);
        stats.record(white, 3, 1, C, &[]);
        assert_eq!(stats.killers[3], [Some(C), Some(B)]);

        assert_eq!(stats.score(white, 3, C), FIRST_KILLER);
        assert_eq!(stats.score(white, 3, B), SECOND_KILLER);
        // killers belong to one ply only
        assert!(stats.score(white, 4, C) < SECOND_KILLER);
    }

    #[test]
    fn history_rewards_success_and_punishes_failure() {
        let mut stats = QuietStats::new();
        stats.record(Color::White, 0, 4, A, &[B]);
        let score = |side, mv| stats.score(side, 9, mv);
        assert_eq!(score(Color::White, A), 16);
        assert_eq!(score(Color::White, B), -16);
        assert_eq!(score(Color::White, C), 0);
        // the other side is not affected
        assert_eq!(score(Color::Black, A), 0);
        // captures have their own ordering
        let capture = Move::new(Square::E2, Square::D3, MoveFlag::Capture);
        stats.record(Color::White, 0, 4, A, &[capture]);
        assert_eq!(stats.score(Color::White, 9, capture), 0);
    }

    #[test]
    fn history_never_outgrows_the_killers() {
        // the old engine's scores grew without limit and ended up ahead of
        // captures and even the principal variation
        let mut stats = QuietStats::new();
        for _ in 0..100_000 {
            stats.record(Color::White, 0, MAX_PLY, A, &[B]);
        }
        let (best, worst) = (
            stats.score(Color::White, 9, A),
            stats.score(Color::White, 9, B),
        );
        assert!((MAX_HISTORY - 100..=MAX_HISTORY).contains(&best), "{best}");
        assert!(
            (-MAX_HISTORY..100 - MAX_HISTORY).contains(&worst),
            "{worst}"
        );
        // and it can still change its mind
        for _ in 0..50 {
            stats.record(Color::White, 0, MAX_PLY, B, &[A]);
        }
        assert!(stats.score(Color::White, 9, A) < 0);
    }
}
