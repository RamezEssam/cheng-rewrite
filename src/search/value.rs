//! The numbers a search returns: centipawns, or the distance to a mate.

use super::MAX_PLY;

/// Larger than any real score.
pub(super) const INFINITY: i32 = 32_001;

/// Checkmate on the board right now. Mates further away score a little less,
/// so the search prefers the shortest one.
const MATE: i32 = 32_000;

pub(super) const DRAW: i32 = 0;

/// The score for being checkmated `ply` half-moves from the root.
pub(super) fn mated_at(ply: u16) -> i32 {
    -MATE + i32::from(ply)
}

/// Mate scores count from the root, but the same position can be reached at
/// different plies. So the table stores them counted from the position itself.
pub(super) fn to_table(score: i32, ply: u16) -> i16 {
    let ply = i32::from(ply);
    let score = match mate_distance(score) {
        None => score,
        Some(_) if score > 0 => score + ply,
        Some(_) => score - ply,
    };
    i16::try_from(score).expect("scores are within +-MATE")
}

/// The reverse of [`to_table`], for a position found at `ply`.
pub(super) fn from_table(score: i16, ply: u16) -> i32 {
    let (score, ply) = (i32::from(score), i32::from(ply));
    match mate_distance(score) {
        None => score,
        Some(_) if score > 0 => score - ply,
        Some(_) => score + ply,
    }
}

/// If `score` is a forced mate, the number of full moves until it: positive
/// when giving mate, negative when being mated.
#[must_use]
pub fn mate_distance(score: i32) -> Option<i32> {
    let plies = MATE - score.abs();
    if plies > i32::from(MAX_PLY) {
        None
    } else if score > 0 {
        Some((plies + 1) / 2)
    } else {
        Some(-plies / 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mate_distances() {
        // we mate with our 1st, 2nd and 3rd move
        assert_eq!(mate_distance(-mated_at(1)), Some(1));
        assert_eq!(mate_distance(-mated_at(3)), Some(2));
        assert_eq!(mate_distance(-mated_at(5)), Some(3));
        // the opponent mates with their 1st and 2nd move
        assert_eq!(mate_distance(mated_at(2)), Some(-1));
        assert_eq!(mate_distance(mated_at(4)), Some(-2));
    }

    #[test]
    fn ordinary_scores_are_not_mates() {
        for score in [0, 1, -1, 950, -950, 15_000, -15_000] {
            assert_eq!(mate_distance(score), None);
        }
    }

    #[test]
    fn table_scores_round_trip() {
        for ply in [0, 1, 17, MAX_PLY] {
            for score in [0, 250, -250, mated_at(ply), -mated_at(ply)] {
                assert_eq!(from_table(to_table(score, ply), ply), score);
            }
        }
    }

    #[test]
    fn shorter_mates_score_higher() {
        assert!(-mated_at(1) > -mated_at(3));
        // and when being mated, later is better
        assert!(mated_at(4) > mated_at(2));
    }
}
