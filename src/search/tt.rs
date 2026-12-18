//! The transposition table: what the search already found out about positions
//! it meets again, often through a different order of moves.

use super::value::{from_table, to_table};
use crate::chess_move::Move;

/// What a stored score says about the real one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Bound {
    /// It is the real score.
    Exact,
    /// The real score is at least this, because the search was cut off.
    Lower,
    /// The real score is at most this, because no move was good enough.
    Upper,
}

/// One remembered position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Entry {
    /// The half of the hash that isn't used to find the slot.
    key: u32,
    best_move: Move,
    score: i16,
    depth: u8,
    age: u8,
    bound: Bound,
}

impl Entry {
    /// The best move found, if there was one.
    pub(super) fn best_move(&self) -> Option<Move> {
        (self.best_move != Move::NULL).then_some(self.best_move)
    }

    /// The stored score, if it settles a search to `depth` with this window.
    ///
    /// A score strictly between `alpha` and `beta` is not used: that is the
    /// line the search will report, so it's worth walking through in full.
    pub(super) fn cutoff(&self, depth: u16, ply: u16, alpha: i32, beta: i32) -> Option<i32> {
        if u16::from(self.depth) < depth {
            return None;
        }
        let score = from_table(self.score, ply);
        let settled = match self.bound {
            Bound::Exact => score <= alpha || score >= beta,
            Bound::Lower => score >= beta,
            Bound::Upper => score <= alpha,
        };
        settled.then_some(score)
    }
}

/// A fixed-size table that outlives a single search, so that each move of a
/// game starts with what the previous search found out.
pub struct TranspositionTable {
    /// The length is a power of two.
    slots: Vec<Option<Entry>>,
    age: u8,
}

impl TranspositionTable {
    /// A table of at most `megabytes`, and at least one.
    #[must_use]
    pub fn new(megabytes: usize) -> Self {
        let bytes = megabytes.max(1).saturating_mul(1024 * 1024);
        let fitting = bytes / size_of::<Option<Entry>>();
        // round down to a power of two
        let len = 1 << fitting.ilog2();
        Self {
            slots: vec![None; len],
            age: 0,
        }
    }

    /// Forgets everything, for a new game.
    pub fn clear(&mut self) {
        self.slots.fill(None);
        self.age = 0;
    }

    /// How full the table is with results of the current search, in permille.
    #[must_use]
    pub fn permille_used(&self) -> usize {
        let is_current = |slot: &&Option<Entry>| slot.is_some_and(|entry| entry.age == self.age);
        self.slots.iter().take(1000).filter(is_current).count()
    }

    /// Marks everything stored so far as old, so that it's replaced first.
    pub(super) fn start_search(&mut self) {
        self.age = self.age.wrapping_add(1);
    }

    pub(super) fn get(&self, hash: u64) -> Option<Entry> {
        self.slots[self.index(hash)].filter(|entry| entry.key == key(hash))
    }

    pub(super) fn store(
        &mut self,
        hash: u64,
        depth: u16,
        ply: u16,
        score: i32,
        bound: Bound,
        best_move: Option<Move>,
    ) {
        let index = self.index(hash);
        let old = self.slots[index];
        // Deeper results took more work, so they stay, unless they are left
        // over from an earlier search.
        if old.is_some_and(|old| old.age == self.age && u16::from(old.depth) > depth) {
            return;
        }
        // without a new best move, the old one is still a good first guess
        let known = old.filter(|old| old.key == key(hash));
        let best_move = best_move.or_else(|| known.and_then(|old| old.best_move()));
        self.slots[index] = Some(Entry {
            key: key(hash),
            best_move: best_move.unwrap_or(Move::NULL),
            score: to_table(score, ply),
            depth: u8::try_from(depth).unwrap_or(u8::MAX),
            age: self.age,
            bound,
        });
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "only the low bits are kept anyway"
    )]
    fn index(&self, hash: u64) -> usize {
        hash as usize & (self.slots.len() - 1)
    }
}

/// The upper half of the hash. The slot is found with the lower half.
fn key(hash: u64) -> u32 {
    (hash >> 32) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess_move::MoveFlag;
    use crate::search::value::{INFINITY, mate_distance, mated_at};
    use crate::types::Square;

    const E4: Move = Move::new(Square::E2, Square::E4, MoveFlag::DoublePush);
    const D4: Move = Move::new(Square::D2, Square::D4, MoveFlag::DoublePush);
    const HASH: u64 = 0x1234_5678_9ABC_DEF0;

    /// Another position that lands in the same slot.
    const SAME_SLOT: u64 = HASH ^ (1 << 63);

    fn table() -> TranspositionTable {
        TranspositionTable::new(1)
    }

    #[test]
    fn size_is_a_power_of_two_within_the_limit() {
        assert_eq!(size_of::<Option<Entry>>(), 12);
        for megabytes in [1, 3, 16, 64] {
            let table = TranspositionTable::new(megabytes);
            assert!(table.slots.len().is_power_of_two());
            let bytes = table.slots.len() * 12;
            assert!(bytes <= megabytes << 20 && bytes * 2 > megabytes << 20);
        }
        // zero is treated as one
        let smallest = TranspositionTable::new(0).slots.len();
        assert_eq!(smallest, TranspositionTable::new(1).slots.len());
    }

    #[test]
    fn stored_entries_are_found() {
        let mut table = table();
        assert_eq!(table.get(HASH), None);
        table.store(HASH, 5, 0, -37, Bound::Exact, Some(E4));
        let entry = table.get(HASH).unwrap();
        assert_eq!(entry.best_move(), Some(E4));
        assert_eq!((entry.depth, entry.score), (5, -37));
        assert_eq!(entry.bound, Bound::Exact);
        // a different position in the same slot is not mistaken for it
        assert_eq!(table.get(SAME_SLOT), None);
        table.clear();
        assert_eq!(table.get(HASH), None);
    }

    #[test]
    fn cutoff_needs_enough_depth_and_the_right_bound() {
        let cutoff = |bound, score, depth, alpha, beta| {
            let mut table = table();
            table.store(HASH, 5, 0, score, bound, None);
            table.get(HASH).unwrap().cutoff(depth, 0, alpha, beta)
        };
        // at least 100, and the opponent only allows 50
        assert_eq!(cutoff(Bound::Lower, 100, 5, 0, 50), Some(100));
        assert_eq!(cutoff(Bound::Lower, 100, 4, 0, 50), Some(100));
        assert_eq!(cutoff(Bound::Lower, 100, 6, 0, 50), None); // too shallow
        // at least 100 says nothing about reaching 200
        assert_eq!(cutoff(Bound::Lower, 100, 5, 0, 200), None);
        assert_eq!(cutoff(Bound::Lower, 100, 5, 150, 200), None);
        // at most 100, and something worth 150 is already known
        assert_eq!(cutoff(Bound::Upper, 100, 5, 150, 200), Some(100));
        assert_eq!(cutoff(Bound::Upper, 100, 5, 0, 50), None);
        // exact works on both sides, but not inside the window
        assert_eq!(cutoff(Bound::Exact, 100, 5, 0, 50), Some(100));
        assert_eq!(cutoff(Bound::Exact, 100, 5, 150, 200), Some(100));
        assert_eq!(cutoff(Bound::Exact, 100, 5, 0, 200), None);
    }

    #[test]
    fn deeper_results_stay_until_they_are_old() {
        let mut table = table();
        table.store(HASH, 8, 0, 10, Bound::Exact, Some(E4));
        table.store(SAME_SLOT, 3, 0, 20, Bound::Exact, Some(D4));
        assert!(table.get(HASH).is_some() && table.get(SAME_SLOT).is_none());
        // an equally deep one replaces it
        table.store(SAME_SLOT, 8, 0, 20, Bound::Exact, Some(D4));
        assert!(table.get(HASH).is_none() && table.get(SAME_SLOT).is_some());
        // and in a new search, so does a shallow one
        table.start_search();
        table.store(HASH, 1, 0, 10, Bound::Exact, Some(E4));
        assert!(table.get(HASH).is_some());
    }

    #[test]
    fn best_move_survives_a_result_without_one() {
        let mut table = table();
        table.store(HASH, 3, 0, 10, Bound::Exact, Some(E4));
        table.store(HASH, 4, 0, -50, Bound::Upper, None);
        let entry = table.get(HASH).unwrap();
        assert_eq!((entry.depth, entry.best_move()), (4, Some(E4)));
        // but not from another position in the same slot
        table.store(SAME_SLOT, 5, 0, 0, Bound::Upper, None);
        assert_eq!(table.get(SAME_SLOT).unwrap().best_move(), None);
    }

    #[test]
    fn mate_scores_count_from_the_position_itself() {
        // at ply 4 a mate at ply 7 was found, so it's 3 plies away
        let mut table = table();
        table.store(HASH, 5, 4, -mated_at(7), Bound::Exact, None);
        let entry = table.get(HASH).unwrap();
        // the same position at ply 2 therefore mates at ply 5: our 3rd move
        let score = entry.cutoff(5, 2, -INFINITY, 0).unwrap();
        assert_eq!(score, -mated_at(5));
        assert_eq!(mate_distance(score), Some(3));
        // and the same for the side being mated
        table.store(HASH, 5, 3, mated_at(7), Bound::Exact, None);
        let entry = table.get(HASH).unwrap();
        assert_eq!(entry.cutoff(5, 1, 0, INFINITY), Some(mated_at(5)));
    }

    #[test]
    fn permille_counts_only_the_current_search() {
        let mut table = table();
        for hash in 0..500 {
            table.store(hash, 1, 0, 0, Bound::Exact, None);
        }
        assert_eq!(table.permille_used(), 500);
        table.start_search();
        assert_eq!(table.permille_used(), 0);
    }
}
