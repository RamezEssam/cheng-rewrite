//! The `PeSTO` piece values and piece-square tables, by Ronald Friederich.
//!
//! All numbers are in centipawns (a pawn is worth about 100) and seen from
//! White's side. Each table starts at a1, so the first row is rank 1.

use super::Score;
use crate::types::{Color, Piece, PieceType, Square};

/// Base values from pawn to king. Both sides always have one king, so it needs
/// no value.
const MIDDLEGAME_VALUE: [i32; PieceType::COUNT] = [82, 337, 365, 477, 1025, 0];
const ENDGAME_VALUE: [i32; PieceType::COUNT] = [94, 281, 297, 512, 936, 0];

#[rustfmt::skip]
const MIDDLEGAME_BONUS: [[i32; 64]; PieceType::COUNT] = [
    // pawn
    [
           0,    0,    0,    0,    0,    0,    0,    0,
         -35,   -1,  -20,  -23,  -15,   24,   38,  -22,
         -26,   -4,   -4,  -10,    3,    3,   33,  -12,
         -27,   -2,   -5,   12,   17,    6,   10,  -25,
         -14,   13,    6,   21,   23,   12,   17,  -23,
          -6,    7,   26,   31,   65,   56,   25,  -20,
          98,  134,   61,   95,   68,  126,   34,  -11,
           0,    0,    0,    0,    0,    0,    0,    0,
    ],
    // knight
    [
        -105,  -21,  -58,  -33,  -17,  -28,  -19,  -23,
         -29,  -53,  -12,   -3,   -1,   18,  -14,  -19,
         -23,   -9,   12,   10,   19,   17,   25,  -16,
         -13,    4,   16,   13,   28,   19,   21,   -8,
          -9,   17,   19,   53,   37,   69,   18,   22,
         -47,   60,   37,   65,   84,  129,   73,   44,
         -73,  -41,   72,   36,   23,   62,    7,  -17,
        -167,  -89,  -34,  -49,   61,  -97,  -15, -107,
    ],
    // bishop
    [
         -33,   -3,  -14,  -21,  -13,  -12,  -39,  -21,
           4,   15,   16,    0,    7,   21,   33,    1,
           0,   15,   15,   15,   14,   27,   18,   10,
          -6,   13,   13,   26,   34,   12,   10,    4,
          -4,    5,   19,   50,   37,   37,    7,   -2,
         -16,   37,   43,   40,   35,   50,   37,   -2,
         -26,   16,  -18,  -13,   30,   59,   18,  -47,
         -29,    4,  -82,  -37,  -25,  -42,    7,   -8,
    ],
    // rook
    [
         -19,  -13,    1,   17,   16,    7,  -37,  -26,
         -44,  -16,  -20,   -9,   -1,   11,   -6,  -71,
         -45,  -25,  -16,  -17,    3,    0,   -5,  -33,
         -36,  -26,  -12,   -1,    9,   -7,    6,  -23,
         -24,  -11,    7,   26,   24,   35,   -8,  -20,
          -5,   19,   26,   36,   17,   45,   61,   16,
          27,   32,   58,   62,   80,   67,   26,   44,
          32,   42,   32,   51,   63,    9,   31,   43,
    ],
    // queen
    [
          -1,  -18,   -9,   10,  -15,  -25,  -31,  -50,
         -35,   -8,   11,    2,    8,   15,   -3,    1,
         -14,    2,  -11,   -2,   -5,    2,   14,    5,
          -9,  -26,   -9,  -10,   -2,   -4,    3,   -3,
         -27,  -27,  -16,  -16,   -1,   17,   -2,    1,
         -13,  -17,    7,    8,   29,   56,   47,   57,
         -24,  -39,   -5,    1,  -16,   57,   28,   54,
         -28,    0,   29,   12,   59,   44,   43,   45,
    ],
    // king
    [
         -15,   36,   12,  -54,    8,  -28,   24,   14,
           1,    7,   -8,  -64,  -43,  -16,    9,    8,
         -14,  -14,  -22,  -46,  -44,  -30,  -15,  -27,
         -49,   -1,  -27,  -39,  -46,  -44,  -33,  -51,
         -17,  -20,  -12,  -27,  -30,  -25,  -14,  -36,
          -9,   24,    2,  -16,  -20,    6,   22,  -22,
          29,   -1,  -20,   -7,   -8,   -4,  -38,  -29,
         -65,   23,   16,  -15,  -56,  -34,    2,   13,
    ],
];

#[rustfmt::skip]
const ENDGAME_BONUS: [[i32; 64]; PieceType::COUNT] = [
    // pawn
    [
           0,    0,    0,    0,    0,    0,    0,    0,
          13,    8,    8,   10,   13,    0,    2,   -7,
           4,    7,   -6,    1,    0,   -5,   -1,   -8,
          13,    9,   -3,   -7,   -7,   -8,    3,   -1,
          32,   24,   13,    5,   -2,    4,   17,   17,
          94,  100,   85,   67,   56,   53,   82,   84,
         178,  173,  158,  134,  147,  132,  165,  187,
           0,    0,    0,    0,    0,    0,    0,    0,
    ],
    // knight
    [
         -29,  -51,  -23,  -15,  -22,  -18,  -50,  -64,
         -42,  -20,  -10,   -5,   -2,  -20,  -23,  -44,
         -23,   -3,   -1,   15,   10,   -3,  -20,  -22,
         -18,   -6,   16,   25,   16,   17,    4,  -18,
         -17,    3,   22,   22,   22,   11,    8,  -18,
         -24,  -20,   10,    9,   -1,   -9,  -19,  -41,
         -25,   -8,  -25,   -2,   -9,  -25,  -24,  -52,
         -58,  -38,  -13,  -28,  -31,  -27,  -63,  -99,
    ],
    // bishop
    [
         -23,   -9,  -23,   -5,   -9,  -16,   -5,  -17,
         -14,  -18,   -7,   -1,    4,   -9,  -15,  -27,
         -12,   -3,    8,   10,   13,    3,   -7,  -15,
          -6,    3,   13,   19,    7,   10,   -3,   -9,
          -3,    9,   12,    9,   14,   10,    3,    2,
           2,   -8,    0,   -1,   -2,    6,    0,    4,
          -8,   -4,    7,  -12,   -3,  -13,   -4,  -14,
         -14,  -21,  -11,   -8,   -7,   -9,  -17,  -24,
    ],
    // rook
    [
          -9,    2,    3,   -1,   -5,  -13,    4,  -20,
          -6,   -6,    0,    2,   -9,   -9,  -11,   -3,
          -4,    0,   -5,   -1,   -7,  -12,   -8,  -16,
           3,    5,    8,    4,   -5,   -6,   -8,  -11,
           4,    3,   13,    1,    2,    1,   -1,    2,
           7,    7,    7,    5,    4,   -3,   -5,   -3,
          11,   13,   13,   11,   -3,    3,    8,    3,
          13,   10,   18,   15,   12,   12,    8,    5,
    ],
    // queen
    [
         -33,  -28,  -22,  -43,   -5,  -32,  -20,  -41,
         -22,  -23,  -30,  -16,  -16,  -23,  -36,  -32,
         -16,  -27,   15,    6,    9,   17,   10,    5,
         -18,   28,   19,   47,   31,   34,   39,   23,
           3,   22,   24,   45,   57,   40,   57,   36,
         -20,    6,    9,   49,   47,   35,   19,    9,
         -17,   20,   32,   41,   58,   25,   30,    0,
          -9,   22,   22,   27,   27,   19,   10,   20,
    ],
    // king
    [
         -53,  -34,  -21,  -11,  -28,  -14,  -24,  -43,
         -27,  -11,    4,   13,   14,    4,   -5,  -17,
         -19,   -3,   11,   21,   23,   16,    7,   -9,
         -18,   -4,   21,   24,   27,   23,    9,  -11,
          -8,   22,   24,   27,   26,   33,   26,    3,
          10,   17,   23,   15,   20,   45,   44,   13,
         -12,   17,   14,   17,   17,   38,   23,   11,
         -74,  -35,  -18,  -18,  -11,   15,    4,  -17,
    ],
];

/// Base value plus square bonus, for both phases at once.
static PIECE_SQUARE: [[Score; 64]; PieceType::COUNT] = {
    let mut table = [[Score::ZERO; 64]; PieceType::COUNT];
    let mut kind = 0;
    while kind < PieceType::COUNT {
        let mut square = 0;
        while square < 64 {
            table[kind][square] = Score::new(
                MIDDLEGAME_VALUE[kind] + MIDDLEGAME_BONUS[kind][square],
                ENDGAME_VALUE[kind] + ENDGAME_BONUS[kind][square],
            );
            square += 1;
        }
        kind += 1;
    }
    table
};

/// The most a piece of this kind is worth in any phase, ignoring its square.
pub(super) const fn highest_value(kind: PieceType) -> i32 {
    let (middlegame, endgame) = (MIDDLEGAME_VALUE[kind.index()], ENDGAME_VALUE[kind.index()]);
    if middlegame > endgame {
        middlegame
    } else {
        endgame
    }
}

/// What `piece` is worth to its own side on `square`.
pub(super) fn piece_square(piece: Piece, square: Square) -> Score {
    // The tables are White's, so Black looks them up on the mirrored square.
    let square = match piece.color() {
        Color::White => square,
        Color::Black => square.flip(),
    };
    PIECE_SQUARE[piece.kind().index()][square.index()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(piece: char, square: Square) -> Score {
        piece_square(Piece::from_char(piece).unwrap(), square)
    }

    #[test]
    fn values_come_from_the_right_place() {
        assert_eq!(score('P', Square::A7), Score::new(82 + 98, 94 + 178));
        assert_eq!(score('P', Square::E4), Score::new(82 + 17, 94 - 7));
        assert_eq!(score('N', Square::A8), Score::new(337 - 167, 281 - 58));
        assert_eq!(score('B', Square::G2), Score::new(365 + 33, 297 - 15));
        assert_eq!(score('R', Square::H8), Score::new(477 + 43, 512 + 5));
        assert_eq!(score('Q', Square::H1), Score::new(1025 - 50, 936 - 41));
        assert_eq!(score('K', Square::G1), Score::new(24, -24));
    }

    #[test]
    fn black_uses_the_mirrored_square() {
        for kind in PieceType::ALL {
            for square in Square::ALL {
                assert_eq!(
                    piece_square(Piece::new(Color::Black, kind), square),
                    piece_square(Piece::new(Color::White, kind), square.flip()),
                );
            }
        }
        assert_eq!(score('p', Square::A2), score('P', Square::A7));
    }
}
