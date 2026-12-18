use super::leapers::KING_STEPS;
use crate::bitboard::Bitboard;
use crate::types::Square;

/// One bitboard for every pair of squares.
type PairTable = [[Bitboard; 64]; 64];

#[expect(clippy::large_stack_arrays, reason = "only runs at compile time")]
const fn between_table() -> PairTable {
    let mut table = [[Bitboard::EMPTY; 64]; 64];
    let mut a = 0;
    while a < 64 {
        let mut d = 0;
        while d < KING_STEPS.len() {
            let (df, dr) = KING_STEPS[d];
            let mut passed = Bitboard::EMPTY;
            let mut current = Square::ALL[a];
            while let Some(next) = current.offset(df, dr) {
                table[a][next.index()] = passed; // store first...
                passed.set(next); // ...then add this square
                current = next;
            }
            d += 1;
        }
        a += 1;
    }
    table
}

/// Every square from `square` to the board edge in one direction, without `square`.
const fn ray(square: Square, df: i8, dr: i8) -> Bitboard {
    let mut squares = Bitboard::EMPTY;
    let mut current = square;
    while let Some(next) = current.offset(df, dr) {
        squares.set(next);
        current = next;
    }
    squares
}

#[expect(clippy::large_stack_arrays, reason = "only runs at compile time")]
const fn line_table() -> PairTable {
    let mut table = [[Bitboard::EMPTY; 64]; 64];
    let mut a = 0;
    while a < 64 {
        let start = Square::ALL[a];
        let mut d = 0;
        while d < KING_STEPS.len() {
            let (df, dr) = KING_STEPS[d];
            let mut line = ray(start, df, dr).union(ray(start, -df, -dr));
            line.set(start);
            // every square on this ray shares the same line with `start`
            let mut current = start;
            while let Some(next) = current.offset(df, dr) {
                table[a][next.index()] = line;
                current = next;
            }
            d += 1;
        }
        a += 1;
    }
    table
}

static BETWEEN: PairTable = between_table();
static LINE: PairTable = line_table();

/// The squares strictly between `a` and `b`.
///
/// Empty if they are neighbours, or don't share a file, rank or diagonal.
#[must_use]
pub fn between(a: Square, b: Square) -> Bitboard {
    BETWEEN[a.index()][b.index()]
}

/// The whole line through `a` and `b`, edge to edge, including both.
///
/// Empty if they are the same square, or don't share a file, rank or diagonal.
#[must_use]
pub fn line(a: Square, b: Square) -> Bitboard {
    LINE[a.index()][b.index()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attacks::{bishop_attacks, rook_attacks};
    use crate::types::{File, Rank};

    fn board(squares: &[Square]) -> Bitboard {
        let mut bb = Bitboard::EMPTY;
        for &square in squares {
            bb.set(square);
        }
        bb
    }

    #[test]
    fn between_examples() {
        use Square as S;
        assert_eq!(between(S::B2, S::F6), board(&[S::C3, S::D4, S::E5]));
        assert_eq!(between(S::E1, S::E4), board(&[S::E2, S::E3]));
        assert_eq!(between(S::H4, S::E4), board(&[S::F4, S::G4]));
        assert_eq!(between(S::A8, S::D5), board(&[S::B7, S::C6]));
        // neighbours have nothing between them
        assert_eq!(between(S::A1, S::A2), Bitboard::EMPTY);
        assert_eq!(between(S::D4, S::E5), Bitboard::EMPTY);
    }

    #[test]
    fn line_examples() {
        use Square as S;
        let long_diagonal = board(&[S::A1, S::B2, S::C3, S::D4, S::E5, S::F6, S::G7, S::H8]);
        assert_eq!(line(S::B2, S::F6), long_diagonal);
        assert_eq!(line(S::A1, S::H8), long_diagonal);
        assert_eq!(line(S::B1, S::A2), board(&[S::A2, S::B1]));
        assert_eq!(line(S::E1, S::E4), Bitboard::from_file(File::E));
        // neighbours still have a full line
        assert_eq!(line(S::C4, S::D4), Bitboard::from_rank(Rank::R4));
    }

    #[test]
    fn unaligned_or_equal_squares_give_empty() {
        for (a, b) in [
            (Square::A1, Square::B3),
            (Square::E4, Square::H5),
            (Square::H1, Square::A2), // neighbours by index only
        ] {
            assert_eq!(between(a, b), Bitboard::EMPTY);
            assert_eq!(line(a, b), Bitboard::EMPTY);
        }
        for square in Square::ALL {
            assert_eq!(between(square, square), Bitboard::EMPTY);
            assert_eq!(line(square, square), Bitboard::EMPTY);
        }
    }

    #[test]
    fn every_pair_matches_the_slider_attacks() {
        let empty = Bitboard::EMPTY;
        for a in Square::ALL {
            for b in Square::ALL {
                let (only_a, only_b) = (board(&[a]), board(&[b]));
                let mut expected_between = empty;
                let mut expected_line = empty;
                for attacks in [rook_attacks, bishop_attacks] {
                    if attacks(a, empty).contains(b) {
                        // each slider stops at the other: only the gap overlaps
                        expected_between = attacks(a, only_b) & attacks(b, only_a);
                        expected_line = (attacks(a, empty) & attacks(b, empty)) | only_a | only_b;
                    }
                }
                assert_eq!(between(a, b), expected_between, "between {a} {b}");
                assert_eq!(line(a, b), expected_line, "line {a} {b}");
            }
        }
    }

    #[test]
    fn order_of_the_squares_does_not_matter() {
        for a in Square::ALL {
            for b in Square::ALL {
                assert_eq!(between(a, b), between(b, a), "between {a} {b}");
                assert_eq!(line(a, b), line(b, a), "line {a} {b}");
            }
        }
    }

    #[test]
    fn between_is_the_part_of_the_line_inside_the_ends() {
        for a in Square::ALL {
            for b in Square::ALL {
                let gap = between(a, b);
                assert_eq!(gap & line(a, b), gap);
                assert!(!gap.contains(a) && !gap.contains(b), "{a} {b}");
            }
        }
    }
}
