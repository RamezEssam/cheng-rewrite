//! Endings that are harder to win than the material suggests.

use crate::bitboard::Bitboard;
use crate::position::Position;
use crate::types::{Color, File, PieceType, Rank, Square};

const LIGHT_SQUARES: u64 = 0x55AA_55AA_55AA_55AA;

/// Corrects `score`, which is from White's side, for known drawish endings.
pub(super) fn adjust(position: &Position, score: i32) -> i32 {
    let strong = if score > 0 {
        Color::White
    } else {
        Color::Black
    };
    if has_wrong_bishop(position, strong) {
        0
    } else if has_opposite_bishops(position) {
        score / 2
    } else {
        score
    }
}

/// Only bishops and pawns on one edge file, where no bishop can control the
/// promotion square and the lone enemy king is already next to it.
///
/// The king just steps back and forth between the corner and the squares around
/// it. No search is deep enough to see that this never ends.
fn has_wrong_bishop(position: &Position, strong: Color) -> bool {
    let count = |kind| position.pieces(strong, kind).count();
    let (bishops, pawns) = (count(PieceType::Bishop), count(PieceType::Pawn));
    if bishops == 0
        || pawns == 0
        || position.color(strong).count() != 1 + bishops + pawns
        || position.color(!strong).count() != 1
    {
        return false;
    }
    let pawns = position.pieces(strong, PieceType::Pawn);
    let on_one_file = |file| (pawns & !Bitboard::from_file(file)).is_empty();
    let file = if on_one_file(File::A) {
        File::A
    } else if on_one_file(File::H) {
        File::H
    } else {
        return false;
    };
    let rank = match strong {
        Color::White => Rank::R8,
        Color::Black => Rank::R1,
    };
    let corner = Square::new(file, rank);
    let king = position.king(!strong);
    let is_near = king.file().index().abs_diff(corner.file().index()) <= 1
        && king.rank().index().abs_diff(corner.rank().index()) <= 1;
    let controls_corner = |square: Square| is_light(square) == is_light(corner);
    is_near
        && !position
            .pieces(strong, PieceType::Bishop)
            .into_iter()
            .any(controls_corner)
}

/// One bishop each, on different colors, and nothing else but pawns. Neither
/// bishop can ever fight the other, so the defender can often just block.
fn has_opposite_bishops(position: &Position) -> bool {
    let only_bishop = |color| {
        let bishops = position.pieces(color, PieceType::Bishop);
        let pawns = position.pieces(color, PieceType::Pawn).count();
        let is_alone = bishops.count() == 1 && position.color(color).count() == 2 + pawns;
        bishops.lsb().filter(|_| is_alone)
    };
    match (only_bishop(Color::White), only_bishop(Color::Black)) {
        (Some(white), Some(black)) => is_light(white) != is_light(black),
        _ => false,
    }
}

const fn is_light(square: Square) -> bool {
    LIGHT_SQUARES >> square.index() & 1 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a score of +800 for White, or -800 for Black, turns into.
    fn adjusted(fen: &str, strong: Color) -> i32 {
        let position = Position::from_fen(fen).unwrap_or_else(|error| panic!("{fen}: {error}"));
        match strong {
            Color::White => adjust(&position, 800),
            Color::Black => -adjust(&position, -800),
        }
    }

    #[test]
    fn square_colors() {
        for (square, expected) in [
            (Square::A1, false),
            (Square::H1, true),
            (Square::A8, true),
            (Square::H8, false),
            (Square::E4, true),
            (Square::D4, false),
        ] {
            assert_eq!(is_light(square), expected, "{square}");
        }
    }

    #[test]
    fn wrong_bishop_is_a_draw() {
        for (fen, strong) in [
            // from a game against Stockfish, where this was scored +8
            ("8/6kP/8/5B1K/8/8/8/8 b - - 0 1", Color::White),
            // the same on the a-file, whose corner is light
            ("k7/8/8/PK6/8/8/3B4/8 w - - 0 1", Color::White),
            // more pawns on the same file and a second useless bishop don't help
            ("7k/7P/7P/5B1K/8/3B4/8/8 w - - 0 1", Color::White),
            // and for Black
            ("8/8/8/8/5b1k/8/6Kp/8 w - - 0 1", Color::Black),
        ] {
            assert_eq!(adjusted(fen, strong), 0, "{fen}");
        }
    }

    #[test]
    fn winning_endings_are_left_alone() {
        for fen in [
            // the right bishop
            "6k1/8/7P/4B2K/8/8/8/8 w - - 0 1",
            // one bishop of each color
            "7k/7P/7P/5B1K/8/8/8/2B5 w - - 0 1",
            // the king is too far away to stop the pawn
            "8/7P/8/5B1K/8/k7/8/8 b - - 0 1",
            // a pawn on another file
            "6k1/7P/8/5B1K/8/4P3/8/8 b - - 0 1",
            // a knight to help
            "6k1/8/7P/5B1K/8/4N3/8/8 w - - 0 1",
            // Black has something to lose a move with
            "6k1/p7/7P/5B1K/8/8/8/8 w - - 0 1",
            // no bishop, or no pawn
            "6k1/8/7P/7K/8/8/8/8 w - - 0 1",
            "6k1/8/8/5B1K/8/8/8/8 w - - 0 1",
        ] {
            assert_eq!(adjusted(fen, Color::White), 800, "{fen}");
        }
    }

    #[test]
    fn opposite_bishops_count_half() {
        // light against dark, for either side
        let fen = "5b1k/7P/4P3/8/4BK2/8/8/8 w - - 0 1";
        assert_eq!(adjusted(fen, Color::White), 400);
        assert_eq!(adjusted(fen, Color::Black), 400);
        for fen in [
            // bishops on the same color
            "4b2k/7P/4P3/8/4BK2/8/8/8 w - - 0 1",
            // other pieces are still on the board
            "5b1k/4r2P/4P3/8/4BK2/8/8/3R4 w - - 0 1",
            // two bishops against one
            "5b1k/7P/4P3/8/4BK2/8/8/2B5 w - - 0 1",
        ] {
            assert_eq!(adjusted(fen, Color::White), 800, "{fen}");
        }
    }
}
