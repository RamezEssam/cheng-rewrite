//! Evaluation terms that depend on how the pieces stand together.
//!
//! Each function scores one side only. The weights come from the old engine.

use super::Score;
use crate::attacks::{bishop_attacks, king_attacks, queen_attacks};
use crate::bitboard::Bitboard;
use crate::position::Position;
use crate::types::{Color, File, PieceType, Square};

const DOUBLED_PAWN: Score = Score::new(-10, -20);
const ISOLATED_PAWN: Score = Score::new(-5, -10);
/// By rank, seen from the pawn's own side.
const PASSED_PAWN: [i32; 8] = [0, 10, 30, 50, 75, 100, 150, 0];
/// Only enemy pawns on the file. Good for a rook, bad for a king.
const HALF_OPEN_FILE: Score = Score::new(10, 10);
/// No pawns on the file at all.
const OPEN_FILE: Score = Score::new(25, 25);
/// Per square a piece can reach beyond a typical number.
const BISHOP_MOBILITY: Score = Score::new(5, 5);
const QUEEN_MOBILITY: Score = Score::new(1, 2);
const TYPICAL_BISHOP_REACH: i32 = 4;
const TYPICAL_QUEEN_REACH: i32 = 9;

/// Per own piece next to the king.
const KING_SHIELD: Score = Score::new(5, 5);

/// The squares ahead of a pawn on its own file and the ones beside it.
static FRONT: [[Bitboard; 64]; Color::COUNT] =
    [front_table(Color::White), front_table(Color::Black)];

const fn front_table(color: Color) -> [Bitboard; 64] {
    let mut table = [Bitboard::EMPTY; 64];
    let mut i = 0;
    while i < 64 {
        let mut row = Bitboard::EMPTY;
        row.set(Square::ALL[i]);
        row = row.union(row.east()).union(row.west());
        while !row.is_empty() {
            row = match color {
                Color::White => row.north(),
                Color::Black => row.south(),
            };
            table[i] = table[i].union(row);
        }
        i += 1;
    }
    table
}

/// Doubled, isolated and passed pawns.
pub(super) fn pawns(position: &Position, us: Color) -> Score {
    let own = position.pieces(us, PieceType::Pawn);
    let enemy = position.pieces(!us, PieceType::Pawn);
    let mut score = Score::ZERO;
    for square in own {
        let file = Bitboard::from_file(square.file());
        let front = FRONT[us.index()][square.index()];
        if !(own & file & front).is_empty() {
            score += DOUBLED_PAWN;
        }
        if (own & (file.east() | file.west())).is_empty() {
            score += ISOLATED_PAWN;
        }
        if (enemy & front).is_empty() {
            let rank = match us {
                Color::White => square.rank(),
                Color::Black => square.flip().rank(),
            };
            let bonus = PASSED_PAWN[rank.index()];
            score += Score::new(bonus, bonus);
        }
    }
    score
}

/// Rooks on open and half-open files.
pub(super) fn rooks(position: &Position, us: Color) -> Score {
    let mut score = Score::ZERO;
    for square in position.pieces(us, PieceType::Rook) {
        score += file_openness(position, us, square.file());
    }
    score
}

/// How far the bishops and queens can reach.
pub(super) fn mobility(position: &Position, us: Color) -> Score {
    let occupied = position.occupied();
    let mut score = Score::ZERO;
    for square in position.pieces(us, PieceType::Bishop) {
        let reach = bishop_attacks(square, occupied).count().cast_signed();
        score += BISHOP_MOBILITY * (reach - TYPICAL_BISHOP_REACH);
    }
    for square in position.pieces(us, PieceType::Queen) {
        let reach = queen_attacks(square, occupied).count().cast_signed();
        score += QUEEN_MOBILITY * (reach - TYPICAL_QUEEN_REACH);
    }
    score
}

/// Own pieces around the king, minus a penalty for standing on an open file.
pub(super) fn king_safety(position: &Position, us: Color) -> Score {
    let king = position.king(us);
    let shield = king_attacks(king) & position.color(us);
    KING_SHIELD * shield.count().cast_signed() - file_openness(position, us, king.file())
}

fn file_openness(position: &Position, us: Color, file: File) -> Score {
    let file = Bitboard::from_file(file);
    let has_pawn = |color| !(position.pieces(color, PieceType::Pawn) & file).is_empty();
    match (has_pawn(us), has_pawn(!us)) {
        (true, _) => Score::ZERO,
        (false, true) => HALF_OPEN_FILE,
        (false, false) => OPEN_FILE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Term = fn(&Position, Color) -> Score;

    /// One term for both colors, White first.
    fn both(term: Term, fen: &str) -> (Score, Score) {
        let position = Position::from_fen(fen).unwrap_or_else(|error| panic!("{fen}: {error}"));
        (term(&position, Color::White), term(&position, Color::Black))
    }

    fn passed(bonus: i32) -> Score {
        Score::new(bonus, bonus)
    }

    #[test]
    fn front_covers_three_files_ahead() {
        let squares = |color: Color, square: Square| -> Vec<String> {
            let front = FRONT[color.index()][square.index()];
            front.into_iter().map(|s| s.to_string()).collect()
        };
        assert_eq!(
            squares(Color::White, Square::E6),
            ["d7", "e7", "f7", "d8", "e8", "f8"]
        );
        assert_eq!(squares(Color::Black, Square::A3), ["a1", "b1", "a2", "b2"]);
        assert_eq!(squares(Color::White, Square::D8).len(), 0);
    }

    #[test]
    fn start_position_has_no_pawn_or_rook_terms() {
        let zero = (Score::ZERO, Score::ZERO);
        assert_eq!(both(pawns, Position::START_FEN), zero);
        assert_eq!(both(rooks, Position::START_FEN), zero);
    }

    #[test]
    fn doubled_and_isolated_pawns() {
        // the e7 pawn stops the white pawns from being passed
        let (white, black) = both(pawns, "4k3/4p3/8/8/4P3/4P3/8/4K3 w - - 0 1");
        assert_eq!(white, DOUBLED_PAWN + ISOLATED_PAWN * 2);
        assert_eq!(black, ISOLATED_PAWN);
        // tripled pawns count twice
        let (white, _) = both(pawns, "4k3/4p3/8/4P3/4P3/4P3/8/4K3 w - - 0 1");
        assert_eq!(white, DOUBLED_PAWN * 2 + ISOLATED_PAWN * 3);
        // a neighbour on any rank is enough
        let (white, _) = both(pawns, "4k3/3pp3/8/4P3/8/8/3P4/4K3 w - - 0 1");
        assert_eq!(white, Score::ZERO);
    }

    #[test]
    fn isolated_pawns_do_not_wrap_around_the_board() {
        let (white, _) = both(pawns, "4k3/p6p/8/8/8/8/P6P/4K3 w - - 0 1");
        assert_eq!(white, ISOLATED_PAWN * 2);
    }

    #[test]
    fn passed_pawns() {
        // d7 is ahead on a neighbouring file, so e4 is not passed
        let (white, black) = both(pawns, "4k3/3p4/8/8/4P3/8/8/4K3 w - - 0 1");
        assert_eq!((white, black), (ISOLATED_PAWN, ISOLATED_PAWN));
        // side by side, both are passed: 4th rank for White, 5th for Black
        let (white, black) = both(pawns, "4k3/8/8/8/3pP3/8/8/4K3 w - - 0 1");
        assert_eq!(white, ISOLATED_PAWN + passed(50));
        assert_eq!(black, ISOLATED_PAWN + passed(75));
        // one step from promoting, for both
        let (white, black) = both(pawns, "4k3/P7/8/8/8/8/7p/4K3 w - - 0 1");
        assert_eq!(white, ISOLATED_PAWN + passed(150));
        assert_eq!(black, white);
    }

    #[test]
    fn rooks_on_files() {
        // White: open a-file. Black: h-file with only a white pawn
        let fen = "4k2r/8/8/8/8/8/7P/R3K3 w - - 0 1";
        assert_eq!(both(rooks, fen), (OPEN_FILE, HALF_OPEN_FILE));
        // an own pawn closes the file, even with the rook in front of it
        let fen = "4k3/8/8/8/R7/8/P7/4K3 w - - 0 1";
        assert_eq!(both(rooks, fen), (Score::ZERO, Score::ZERO));
        // two rooks add up
        let fen = "4k3/8/8/8/8/8/8/R3K2R w - - 0 1";
        assert_eq!(both(rooks, fen).0, OPEN_FILE * 2);
    }

    #[test]
    fn mobility_rewards_free_pieces() {
        // d4 bishop: 13 squares. a1 bishop shut in by its own pawn: 1 square
        let free = both(mobility, "4k3/8/8/8/3B4/8/8/4K3 w - - 0 1").0;
        let shut_in = both(mobility, "4k3/8/8/8/8/8/1P6/B3K3 w - - 0 1").0;
        assert_eq!(free, BISHOP_MOBILITY * 9);
        assert_eq!(shut_in, BISHOP_MOBILITY * -3);
        // d4 queen on an open board: 27 squares
        let queen = both(mobility, "8/4k3/8/8/3Q4/8/8/7K b - - 0 1").0;
        assert_eq!(queen, QUEEN_MOBILITY * 18);
        // knights and rooks have no mobility term
        let others = both(mobility, "4k3/8/8/8/3N4/8/8/R3K3 w - - 0 1").0;
        assert_eq!(others, Score::ZERO);
    }

    #[test]
    fn king_shield_and_open_files() {
        // three pawns in front, closed file
        let sheltered = both(king_safety, "4k3/8/8/8/8/8/5PPP/6K1 w - - 0 1").0;
        assert_eq!(sheltered, KING_SHIELD * 3);
        // an open file is a penalty for a king
        let exposed = both(king_safety, "4k3/8/8/8/8/8/5P1P/6K1 w - - 0 1").0;
        assert_eq!(exposed, KING_SHIELD * 2 - OPEN_FILE);
        // enemy pieces next to the king don't shield it
        let enemy = both(king_safety, "4k3/8/8/8/8/8/6p1/6K1 w - - 0 1").0;
        assert_eq!(enemy, -HALF_OPEN_FILE);
    }
}
