//! The transposition table: what the search already found out about positions
//! it meets again, often through a different order of moves.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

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
    best_move: Move,
    score: i16,
    depth: u8,
    age: u8,
    bound: Bound,
}

impl Entry {
    /// Packs everything into one number, which is never 0.
    fn pack(self) -> u64 {
        let [score_low, score_high] = self.score.to_le_bytes();
        let [move_low, move_high] = self.best_move.to_bits().to_le_bytes();
        let bound = match self.bound {
            Bound::Exact => 1,
            Bound::Lower => 2,
            Bound::Upper => 3,
        };
        u64::from_le_bytes([
            score_low, score_high, move_low, move_high, self.depth, self.age, bound, 0,
        ])
    }

    /// The reverse of [`Self::pack`], or `None` for an empty slot.
    fn unpack(data: u64) -> Option<Self> {
        let [
            score_low,
            score_high,
            move_low,
            move_high,
            depth,
            age,
            bound,
            _,
        ] = data.to_le_bytes();
        let bound = match bound {
            1 => Bound::Exact,
            2 => Bound::Lower,
            3 => Bound::Upper,
            _ => return None,
        };
        Some(Self {
            best_move: Move::from_bits(u16::from_le_bytes([move_low, move_high])),
            score: i16::from_le_bytes([score_low, score_high]),
            depth,
            age,
            bound,
        })
    }

    /// The best move found, if there was one.
    pub(super) fn best_move(self) -> Option<Move> {
        (self.best_move != Move::NULL).then_some(self.best_move)
    }

    /// The stored score, if it settles a search to `depth` with this window.
    ///
    /// A score strictly between `alpha` and `beta` is not used: that is the
    /// line the search will report, so it's worth walking through in full.
    pub(super) fn cutoff(self, depth: u16, ply: u16, alpha: i32, beta: i32) -> Option<i32> {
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

/// The place for one entry.
///
/// Two threads may write to the same slot at the same moment, so that each half
/// comes from a different one. That's why the first half isn't the plain hash:
/// it is combined with the data, and halves that don't belong together no longer
/// fit any position.
#[derive(Default)]
struct Slot {
    /// The hash of the position XOR `data`.
    check: AtomicU64,
    data: AtomicU64,
}

impl Slot {
    /// The hash and the entry, if there is one.
    fn load(&self) -> Option<(u64, Entry)> {
        let data = self.data.load(Ordering::Relaxed);
        let hash = self.check.load(Ordering::Relaxed) ^ data;
        Entry::unpack(data).map(|entry| (hash, entry))
    }

    fn store(&self, hash: u64, entry: Entry) {
        let data = entry.pack();
        self.check.store(hash ^ data, Ordering::Relaxed);
        self.data.store(data, Ordering::Relaxed);
    }
}

/// A fixed-size table that outlives a single search, so that each move of a
/// game starts with what the previous search found out.
///
/// Several threads can use it at the same time.
pub struct TranspositionTable {
    /// The length is a power of two.
    slots: Vec<Slot>,
    age: AtomicU8,
}

impl TranspositionTable {
    /// A table of at most `megabytes`, and at least one.
    #[must_use]
    pub fn new(megabytes: usize) -> Self {
        let bytes = megabytes.max(1).saturating_mul(1024 * 1024);
        let fitting = bytes / size_of::<Slot>();
        // round down to a power of two
        let len = 1 << fitting.ilog2();
        Self {
            slots: std::iter::repeat_with(Slot::default).take(len).collect(),
            age: AtomicU8::new(0),
        }
    }

    /// Forgets everything, for a new game.
    pub fn clear(&mut self) {
        self.slots.fill_with(Slot::default);
        self.age = AtomicU8::new(0);
    }

    /// How full the table is with results of the current search, in permille.
    #[must_use]
    pub fn permille_used(&self) -> usize {
        let age = self.age();
        let is_current = |slot: &&Slot| slot.load().is_some_and(|(_, entry)| entry.age == age);
        self.slots.iter().take(1000).filter(is_current).count()
    }

    /// Marks everything stored so far as old, so that it's replaced first.
    pub(super) fn start_search(&self) {
        // wraps around by itself
        self.age.fetch_add(1, Ordering::Relaxed);
    }

    fn age(&self) -> u8 {
        self.age.load(Ordering::Relaxed)
    }

    pub(super) fn get(&self, hash: u64) -> Option<Entry> {
        let (stored_hash, entry) = self.slot(hash).load()?;
        (stored_hash == hash).then_some(entry)
    }

    pub(super) fn store(
        &self,
        hash: u64,
        depth: u16,
        ply: u16,
        score: i32,
        bound: Bound,
        best_move: Option<Move>,
    ) {
        let slot = self.slot(hash);
        let old = slot.load();
        let age = self.age();
        // Deeper results took more work, so they stay, unless they are left
        // over from an earlier search.
        if old.is_some_and(|(_, old)| old.age == age && u16::from(old.depth) > depth) {
            return;
        }
        // without a new best move, the old one is still a good first guess
        let known = old.filter(|&(old_hash, _)| old_hash == hash);
        let best_move = best_move.or_else(|| known.and_then(|(_, old)| old.best_move()));
        let entry = Entry {
            best_move: best_move.unwrap_or(Move::NULL),
            score: to_table(score, ply),
            depth: u8::try_from(depth).unwrap_or(u8::MAX),
            age,
            bound,
        };
        slot.store(hash, entry);
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "only the low bits are kept anyway"
    )]
    fn slot(&self, hash: u64) -> &Slot {
        &self.slots[hash as usize & (self.slots.len() - 1)]
    }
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
        assert_eq!(size_of::<Slot>(), 16);
        for megabytes in [1, 3, 16, 64] {
            let table = TranspositionTable::new(megabytes);
            assert!(table.slots.len().is_power_of_two());
            let bytes = table.slots.len() * 16;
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
    fn packing_keeps_everything() {
        for bound in [Bound::Exact, Bound::Lower, Bound::Upper] {
            for score in [0, 1, -1, i16::MAX, i16::MIN] {
                for (best_move, depth, age) in [(Move::NULL, 0, 0), (E4, 128, 255), (D4, 1, 7)] {
                    let entry = Entry {
                        best_move,
                        score,
                        depth,
                        age,
                        bound,
                    };
                    assert_eq!(Entry::unpack(entry.pack()), Some(entry));
                }
            }
        }
        assert_eq!(Entry::unpack(0), None);
    }

    #[test]
    fn mixed_up_halves_are_not_used() {
        // what two threads can leave behind if they write at the same moment
        let (first, second) = (table(), table());
        first.store(HASH, 5, 0, 100, Bound::Exact, Some(E4));
        second.store(SAME_SLOT, 6, 0, -100, Bound::Exact, Some(D4));
        let mixed = first.slot(HASH);
        let data = second.slot(HASH).data.load(Ordering::Relaxed);
        mixed.data.store(data, Ordering::Relaxed);
        assert_eq!(first.get(HASH), None);
        assert_eq!(first.get(SAME_SLOT), None);
    }

    #[test]
    fn cutoff_needs_enough_depth_and_the_right_bound() {
        let cutoff = |bound, score, depth, alpha, beta| {
            let table = table();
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
        let table = table();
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
        let table = table();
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
        let table = table();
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
        let table = table();
        for hash in 0..500 {
            table.store(hash, 1, 0, 0, Bound::Exact, None);
        }
        assert_eq!(table.permille_used(), 500);
        table.start_search();
        assert_eq!(table.permille_used(), 0);
    }
}
