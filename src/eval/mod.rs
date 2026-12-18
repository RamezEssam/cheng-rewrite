//! Static evaluation: how good a position looks without searching it.

mod drawish;
mod score;
mod tables;
mod terms;

pub use score::Score;

use crate::position::Position;
use crate::types::{Color, Piece, PieceType, Square};

/// How much each kind of piece counts towards the middlegame, pawn to king.
const PHASE_WEIGHT: [i32; PieceType::COUNT] = [0, 1, 1, 2, 4, 0];

/// The phase with all pieces on the board.
const MAX_PHASE: i32 = 24;

/// The score in centipawns for the side to move: positive means it is better.
#[must_use]
pub fn evaluate(position: &Position) -> i32 {
    let score =
        position.placement() + terms(position, Color::White) - terms(position, Color::Black);
    // promotions can push the phase over the maximum
    let white = score.blend(position.phase().min(MAX_PHASE), MAX_PHASE);
    let white = drawish::adjust_with_rooks(position, white);
    correct_drawish(position, for_side_to_move(position, white))
}

/// Corrects a score for the side to move, from any kind of evaluation, if the
/// ending is harder to win than it looks.
pub(crate) fn correct_drawish(position: &Position, score: i32) -> i32 {
    let white = drawish::adjust(position, for_side_to_move(position, score));
    for_side_to_move(position, white)
}

/// Turns a score from White's side into one for the side to move, or back.
fn for_side_to_move(position: &Position, score: i32) -> i32 {
    match position.side_to_move() {
        Color::White => score,
        Color::Black => -score,
    }
}

/// How well one side's pieces work together.
fn terms(position: &Position, us: Color) -> Score {
    terms::pawns(position, us)
        + terms::rooks(position, us)
        + terms::mobility(position, us)
        + terms::king_safety(position, us)
}

/// Roughly what capturing a piece of this kind gains, in centipawns.
#[must_use]
pub const fn piece_value(kind: PieceType) -> i32 {
    tables::highest_value(kind)
}

/// What `piece` on `square` adds to the score, from White's side. The position
/// keeps the sum over all pieces up to date.
pub(crate) fn piece_placement(piece: Piece, square: Square) -> Score {
    let value = tables::piece_square(piece, square);
    match piece.color() {
        Color::White => value,
        Color::Black => -value,
    }
}

/// How much one piece counts towards the middlegame. All pieces together give
/// `MAX_PHASE`, and only kings and pawns give 0.
pub(crate) const fn phase_weight(kind: PieceType) -> i32 {
    PHASE_WEIGHT[kind.index()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(fen: &str) -> Position {
        Position::from_fen(fen).unwrap_or_else(|error| panic!("{fen}: {error}"))
    }

    fn eval(fen: &str) -> i32 {
        evaluate(&parse(fen))
    }

    #[test]
    fn start_position_is_equal() {
        assert_eq!(eval(Position::START_FEN), 0);
    }

    #[test]
    fn phase_follows_the_pieces() {
        let phase = |position: &Position| position.phase();
        assert_eq!(phase(&parse(Position::START_FEN)), MAX_PHASE);
        // no queens
        let no_queens = "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNB1KBNR w KQkq - 0 1";
        assert_eq!(phase(&parse(no_queens)), 16);
        assert_eq!(phase(&parse("4k3/pppppppp/8/8/8/8/8/R3K3 w - - 0 1")), 2);
        assert_eq!(phase(&parse("4k3/pppppppp/8/8/8/8/8/4K3 w - - 0 1")), 0);
        // nine queens go past the maximum, which must not distort the score:
        // it is the plain middlegame score then
        let queens = parse("k7/8/8/8/8/8/QQ6/QQQQQQQK b - - 0 1");
        assert_eq!(phase(&queens), 36);
        let score = queens.placement() + terms(&queens, Color::White);
        let score = score - terms(&queens, Color::Black);
        assert_eq!(evaluate(&queens), -score.blend(MAX_PHASE, MAX_PHASE));
    }

    #[test]
    fn score_is_for_the_side_to_move() {
        // White is a rook up
        let white = eval("4k3/8/8/8/8/8/8/R3K3 w - - 0 1");
        let black = eval("4k3/8/8/8/8/8/8/R3K3 b - - 0 1");
        assert!(white > 400, "{white}");
        assert_eq!(black, -white);
    }

    #[test]
    fn endgame_score_by_hand() {
        let fen = "4k3/8/8/8/4P3/8/8/4K3 w - - 0 1";
        // phase 0, kings cancel out: one pawn on e4 in the endgame table
        let placement = parse(fen).placement().blend(0, MAX_PHASE);
        assert_eq!(placement, 94 - 7);
        // plus isolated (-10), passed on the 4th rank (+50), and the black king
        // on a half-open file (+10)
        assert_eq!(eval(fen), placement - 10 + 50 + 10);
        // the same pawn about to promote is worth far more
        assert!(eval("8/4P3/8/8/8/8/8/k3K3 w - - 0 1") > 200);
    }

    #[test]
    fn king_hides_early_and_comes_out_late() {
        let castled = "rnbq1rk1/pppppppp/8/8/8/8/PPPPPPPP/RNBQ1RK1 w - - 0 1";
        let walking = "rnbq1rk1/pppppppp/8/8/4K3/8/PPPPPPPP/RNBQ1R2 w - - 0 1";
        assert!(eval(castled) > eval(walking));

        let hiding = "k7/pppp4/8/8/8/8/PPPP4/6K1 w - - 0 1";
        let active = "k7/pppp4/8/8/4K3/8/PPPP4/8 w - - 0 1";
        assert!(eval(active) > eval(hiding));
    }
}
