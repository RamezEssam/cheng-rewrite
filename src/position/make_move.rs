use super::Position;
use crate::chess_move::{Move, MoveFlag};
use crate::types::{Color, File, Piece, PieceType, Rank, Square};

impl Position {
    /// The position after `mv`. The original is left as it was, so there is
    /// nothing to undo.
    ///
    /// `mv` must be legal here. This is only checked in debug builds, and only
    /// in part.
    #[must_use]
    pub fn make_move(&self, mv: Move) -> Self {
        let mut next = self.clone();
        let us = self.side;
        let (from, to, flag) = (mv.from(), mv.to(), mv.flag());

        let is_pawn = self.by_type[PieceType::Pawn.index()].contains(from);
        next.halfmove = if is_pawn || mv.is_capture() {
            0
        } else {
            self.halfmove.saturating_add(1)
        };
        if us == Color::Black {
            next.fullmove = self.fullmove.saturating_add(1);
        }

        debug_assert!(self.color(us).contains(from), "{mv:?}: not our piece");
        if let Some(square) = mv.captured_square() {
            let captured = next.remove_piece(square);
            debug_assert!(
                captured.is_some_and(|piece| piece.color() != us),
                "{mv:?}: no enemy piece on {square}"
            );
        }
        next.move_piece(from, to);
        if let Some(kind) = mv.promotion() {
            next.remove_piece(to);
            next.put_piece(Piece::new(us, kind), to);
        }

        // castling also moves the rook, along the king's rank
        let rook_files = match flag {
            MoveFlag::CastleKingside => Some((File::H, File::F)),
            MoveFlag::CastleQueenside => Some((File::A, File::D)),
            _ => None,
        };
        if let Some((rook_from, rook_to)) = rook_files {
            let rank = from.rank();
            next.move_piece(Square::new(rook_from, rank), Square::new(rook_to, rank));
        }

        next.set_castling(self.castling.after_move(from, to));
        next.set_en_passant(None);
        next.switch_side();

        // after the switch, so this asks about the opponent's pawns
        if flag == MoveFlag::DoublePush {
            let rank = match us {
                Color::White => Rank::R3,
                Color::Black => Rank::R6,
            };
            let passed = Square::new(from.file(), rank);
            if next.can_capture_en_passant(passed) {
                next.set_en_passant(Some(passed));
            }
        }

        next.update_checkers();
        next
    }

    /// The position after passing the turn, for null-move pruning.
    ///
    /// Must not be called while in check. The halfmove clock restarts, so that
    /// a search never finds repetitions across a move that can't be played.
    #[must_use]
    pub fn make_null_move(&self) -> Self {
        debug_assert!(!self.in_check(), "null move while in check");
        let mut next = self.clone();
        next.halfmove = 0;
        if self.side == Color::Black {
            next.fullmove = self.fullmove.saturating_add(1);
        }
        next.set_en_passant(None);
        next.switch_side();
        next.update_checkers();
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position::tests::assert_consistent;

    fn parse(fen: &str) -> Position {
        Position::from_fen(fen).unwrap_or_else(|error| panic!("{fen}: {error}"))
    }

    /// Plays one move and compares everything with the expected FEN: pieces,
    /// counters, rights, hash and checkers.
    #[track_caller]
    fn check(before: &str, from: Square, to: Square, flag: MoveFlag, after: &str) {
        let position = parse(before);
        let next = position.make_move(Move::new(from, to, flag));
        assert_eq!(next, parse(after));
        assert_eq!(next.to_fen(), after);
        assert_consistent(&next);
        assert_eq!(position.to_fen(), before, "the original changed");
    }

    #[test]
    fn quiet_moves_and_counters() {
        check(
            Position::START_FEN,
            Square::G1,
            Square::F3,
            MoveFlag::Quiet,
            "rnbqkbnr/pppppppp/8/8/8/5N2/PPPPPPPP/RNBQKB1R b KQkq - 1 1",
        );
        // a black move raises the move number
        check(
            "4k3/8/8/8/8/8/8/4K3 b - - 7 20",
            Square::E8,
            Square::D7,
            MoveFlag::Quiet,
            "8/3k4/8/8/8/8/8/4K3 w - - 8 21",
        );
        // a pawn move resets the halfmove clock
        check(
            "4k3/8/8/8/8/8/4P3/4K3 w - - 7 20",
            Square::E2,
            Square::E3,
            MoveFlag::Quiet,
            "4k3/8/8/8/8/4P3/8/4K3 b - - 0 20",
        );
    }

    #[test]
    fn captures() {
        check(
            "4k3/8/8/3p4/8/4N3/8/4K3 w - - 7 20",
            Square::E3,
            Square::D5,
            MoveFlag::Capture,
            "4k3/8/8/3N4/8/8/8/4K3 b - - 0 20",
        );
    }

    #[test]
    fn double_push_sets_en_passant_only_if_useful() {
        check(
            Position::START_FEN,
            Square::E2,
            Square::E4,
            MoveFlag::DoublePush,
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
        );
        check(
            "4k3/8/8/8/3p4/8/4P3/4K3 w - - 5 1",
            Square::E2,
            Square::E4,
            MoveFlag::DoublePush,
            "4k3/8/8/8/3pP3/8/8/4K3 b - e3 0 1",
        );
        check(
            "4k3/4p3/8/3P4/8/8/8/4K3 b - - 0 4",
            Square::E7,
            Square::E5,
            MoveFlag::DoublePush,
            "4k3/8/8/3Pp3/8/8/8/4K3 w - e6 0 5",
        );
    }

    #[test]
    fn en_passant_captures_and_expires() {
        check(
            "4k3/8/8/3Pp3/8/8/8/4K3 w - e6 0 5",
            Square::D5,
            Square::E6,
            MoveFlag::EnPassant,
            "4k3/8/4P3/8/8/8/8/4K3 b - - 0 5",
        );
        check(
            "4k3/8/8/8/3pP3/8/8/4K3 b - e3 0 1",
            Square::D4,
            Square::E3,
            MoveFlag::EnPassant,
            "4k3/8/8/8/8/4p3/8/4K3 w - - 0 2",
        );
        // not captured at once, so the chance is gone
        check(
            "4k3/8/8/8/3pP3/8/8/4K3 b - e3 0 1",
            Square::E8,
            Square::D8,
            MoveFlag::Quiet,
            "3k4/8/8/8/3pP3/8/8/4K3 w - - 1 2",
        );
    }

    #[test]
    fn castling_moves_the_rook_and_clears_rights() {
        let white = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 3 9";
        let black = "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 3 9";
        check(
            white,
            Square::E1,
            Square::G1,
            MoveFlag::CastleKingside,
            "r3k2r/8/8/8/8/8/8/R4RK1 b kq - 4 9",
        );
        check(
            white,
            Square::E1,
            Square::C1,
            MoveFlag::CastleQueenside,
            "r3k2r/8/8/8/8/8/8/2KR3R b kq - 4 9",
        );
        check(
            black,
            Square::E8,
            Square::G8,
            MoveFlag::CastleKingside,
            "r4rk1/8/8/8/8/8/8/R3K2R w KQ - 4 10",
        );
        check(
            black,
            Square::E8,
            Square::C8,
            MoveFlag::CastleQueenside,
            "2kr3r/8/8/8/8/8/8/R3K2R w KQ - 4 10",
        );
    }

    #[test]
    fn rook_moves_and_rook_captures_clear_rights() {
        let before = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 3 9";
        check(
            before,
            Square::H1,
            Square::G1,
            MoveFlag::Quiet,
            "r3k2r/8/8/8/8/8/8/R3K1R1 b Qkq - 4 9",
        );
        // both rooks leave their home squares, and it gives check
        check(
            before,
            Square::A1,
            Square::A8,
            MoveFlag::Capture,
            "R3k2r/8/8/8/8/8/8/4K2R b Kk - 0 9",
        );
    }

    #[test]
    fn promotions() {
        check(
            "8/P6k/8/8/8/8/8/K7 w - - 4 60",
            Square::A7,
            Square::A8,
            MoveFlag::PromoteQueen,
            "Q7/7k/8/8/8/8/8/K7 b - - 0 60",
        );
        check(
            "K6k/8/8/8/8/8/1p6/R7 b - - 4 60",
            Square::B2,
            Square::A1,
            MoveFlag::CapturePromoteKnight,
            "K6k/8/8/8/8/8/8/n7 w - - 0 61",
        );
    }

    #[test]
    fn discovered_check_is_found() {
        // the bishop steps aside and the rook behind it gives check
        let position = parse("4k3/8/8/8/4B3/8/8/K3R3 w - - 0 1");
        let next = position.make_move(Move::new(Square::E4, Square::D5, MoveFlag::Quiet));
        assert!(next.in_check());
        assert!(next.checkers().contains(Square::E1));
    }

    #[test]
    fn null_move_only_passes_the_turn() {
        let position = parse("4k3/8/8/3Pp3/8/8/8/4K3 w - e6 3 5");
        let next = position.make_null_move();
        assert_eq!(next.to_fen(), "4k3/8/8/3Pp3/8/8/8/4K3 b - - 0 5");
        assert_consistent(&next);
        assert_eq!(next.make_null_move().fullmove(), 6);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "no enemy piece on e4")]
    fn capturing_nothing_is_caught() {
        let mv = Move::new(Square::E2, Square::E4, MoveFlag::Capture);
        let _ = parse(Position::START_FEN).make_move(mv);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "not our piece")]
    fn moving_an_enemy_piece_is_caught() {
        let mv = Move::new(Square::E7, Square::E5, MoveFlag::DoublePush);
        let _ = parse(Position::START_FEN).make_move(mv);
    }
}
