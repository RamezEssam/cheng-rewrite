use std::fmt;

use super::Position;
use crate::types::{CastlingRights, Color, File, Piece, PieceType, Rank, Square};

/// Error returned when a string is not a valid FEN, or describes a position
/// that can't occur in a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenError {
    field: &'static str,
    text: String,
}

impl FenError {
    fn new(field: &'static str, text: &str) -> Self {
        Self {
            field,
            text: text.to_owned(),
        }
    }
}

impl fmt::Display for FenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid FEN: bad {} {:?}", self.field, self.text)
    }
}

impl std::error::Error for FenError {}

impl Position {
    /// The normal starting position.
    pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    /// Parses a FEN string. The two move counters may be left out.
    ///
    /// An en passant square is dropped if no pawn can capture there.
    ///
    /// # Errors
    ///
    /// If a field is missing or malformed, or the position can't occur in a game.
    pub fn from_fen(fen: &str) -> Result<Self, FenError> {
        let mut fields = fen.split_ascii_whitespace();
        let mut position = Self::empty();

        // A missing field becomes "", which every field below rejects.
        let board = fields.next().unwrap_or_default();
        position
            .parse_board(board)
            .ok_or_else(|| FenError::new("board", board))?;
        position
            .check_pieces()
            .map_err(|problem| FenError::new(problem, board))?;

        let side = fields.next().unwrap_or_default();
        match side {
            "w" => {}
            "b" => position.switch_side(),
            _ => return Err(FenError::new("side to move", side)),
        }
        if position.is_attacked(position.king(!position.side), position.side) {
            let problem = "side to move (it could capture the king)";
            return Err(FenError::new(problem, side));
        }

        let castling = fields.next().unwrap_or_default();
        let rights = castling
            .parse()
            .ok()
            .filter(|&rights| position.castling_is_possible(rights))
            .ok_or_else(|| FenError::new("castling rights", castling))?;
        position.set_castling(rights);

        let en_passant = fields.next().unwrap_or_default();
        if en_passant != "-" {
            let square = en_passant
                .parse()
                .ok()
                .filter(|&square| position.was_just_passed(square))
                .ok_or_else(|| FenError::new("en passant square", en_passant))?;
            if position.can_capture_en_passant(square) {
                position.set_en_passant(Some(square));
            }
        }

        let halfmove = fields.next().unwrap_or("0");
        position.halfmove = halfmove
            .parse()
            .map_err(|_| FenError::new("halfmove clock", halfmove))?;

        let fullmove = fields.next().unwrap_or("1");
        position.fullmove = fullmove
            .parse()
            .map_err(|_| FenError::new("move number", fullmove))?;

        if let Some(extra) = fields.next() {
            return Err(FenError::new("extra text", extra));
        }

        position.update_checkers();
        Ok(position)
    }

    /// Places the pieces from the first FEN field, or returns `None` if it is malformed.
    fn parse_board(&mut self, text: &str) -> Option<()> {
        let rows: Vec<&str> = text.split('/').collect();
        if rows.len() != 8 {
            return None;
        }
        // FEN starts with rank 8
        for (row, rank) in rows.into_iter().zip(Rank::ALL.into_iter().rev()) {
            let mut files = File::ALL.into_iter();
            for c in row.chars() {
                if let Some(piece) = Piece::from_char(c) {
                    self.put_piece(piece, Square::new(files.next()?, rank));
                } else {
                    let empty = c.to_digit(10).filter(|&n| n > 0)?;
                    for _ in 0..empty {
                        files.next()?;
                    }
                }
            }
            if files.next().is_some() {
                return None; // the row is too short
            }
        }
        Some(())
    }

    /// Checks the pieces on the board. The error names what is wrong.
    fn check_pieces(&self) -> Result<(), &'static str> {
        for color in Color::ALL {
            let count = |kind| self.pieces(color, kind).count();
            if count(PieceType::King) != 1 {
                return Err("number of kings");
            }
            // Every piece beyond the starting set was a pawn once. Besides being
            // a rule, this keeps the number of moves within `MoveList::CAPACITY`.
            let promoted = count(PieceType::Knight).saturating_sub(2)
                + count(PieceType::Bishop).saturating_sub(2)
                + count(PieceType::Rook).saturating_sub(2)
                + count(PieceType::Queen).saturating_sub(1);
            if count(PieceType::Pawn) + promoted > 8 {
                return Err("number of pieces");
            }
            let on_last_rank = |square: Square| matches!(square.rank(), Rank::R1 | Rank::R8);
            if self
                .pieces(color, PieceType::Pawn)
                .into_iter()
                .any(on_last_rank)
            {
                return Err("pawn on the first or last rank");
            }
        }
        Ok(())
    }

    /// Whether the king and rook are at home for every right in `rights`.
    fn castling_is_possible(&self, rights: CastlingRights) -> bool {
        Color::ALL.into_iter().all(|color| {
            let rank = match color {
                Color::White => Rank::R1,
                Color::Black => Rank::R8,
            };
            let at_home = |kind, file| {
                self.piece_on(Square::new(file, rank)) == Some(Piece::new(color, kind))
            };
            let king = at_home(PieceType::King, File::E);
            let possible = |right, rook_file| {
                !rights.has(right) || (king && at_home(PieceType::Rook, rook_file))
            };
            possible(CastlingRights::kingside(color), File::H)
                && possible(CastlingRights::queenside(color), File::A)
        })
    }

    /// Whether the opponent's last move can have been a double push over `square`.
    fn was_just_passed(&self, square: Square) -> bool {
        // the direction the opponent's pawn moved in
        let (rank, forward) = match self.side {
            Color::White => (Rank::R6, -1),
            Color::Black => (Rank::R3, 1),
        };
        let is_empty = |square| self.piece_on(square).is_none();
        let pawn = Piece::new(!self.side, PieceType::Pawn);
        square.rank() == rank
            && is_empty(square)
            && square.offset(0, -forward).is_some_and(is_empty)
            && square.offset(0, forward).and_then(|s| self.piece_on(s)) == Some(pawn)
    }

    /// The position as a FEN string, with all six fields.
    #[must_use]
    pub fn to_fen(&self) -> String {
        let mut rows = Vec::new();
        for rank in Rank::ALL.into_iter().rev() {
            let mut row = String::new();
            let mut empty = 0;
            for file in File::ALL {
                if let Some(piece) = self.piece_on(Square::new(file, rank)) {
                    if empty > 0 {
                        row += &empty.to_string();
                        empty = 0;
                    }
                    row.push(piece.to_char());
                } else {
                    empty += 1;
                }
            }
            if empty > 0 {
                row += &empty.to_string();
            }
            rows.push(row);
        }

        let side = match self.side {
            Color::White => 'w',
            Color::Black => 'b',
        };
        let en_passant = self
            .en_passant
            .map_or_else(|| "-".to_owned(), |square| square.to_string());
        format!(
            "{} {side} {} {en_passant} {} {}",
            rows.join("/"),
            self.castling,
            self.halfmove,
            self.fullmove
        )
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::position::tests::assert_consistent;

    /// Valid FENs that come back unchanged from `to_fen`. Mostly the well-known
    /// perft positions.
    pub const VALID_FENS: [&str; 10] = [
        Position::START_FEN,
        "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
        "r2q1rk1/pP1p2pp/Q4n2/bbp1p3/Np6/1B3NBn/pPPP1PPP/R3K2R b KQ - 0 1",
        "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
        "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        // en passant that really can be captured, for both colors
        "rnbqkbnr/ppp1pppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 3",
        "rnbqkbnr/pppp1ppp/8/3Pp3/8/8/PPP1PPPP/RNBQKBNR w KQkq e6 0 3",
        // odd counters and partial castling rights
        "4k2r/8/8/8/8/8/8/R3K3 b Qk - 37 119",
    ];

    fn parse(fen: &str) -> Position {
        Position::from_fen(fen).unwrap_or_else(|error| panic!("{fen}: {error}"))
    }

    #[test]
    fn start_position() {
        let position = parse(Position::START_FEN);
        assert_eq!(position.occupied().count(), 32);
        assert_eq!(position.piece_on(Square::E1), Piece::from_char('K'));
        assert_eq!(position.piece_on(Square::D8), Piece::from_char('q'));
        assert_eq!(position.piece_on(Square::A2), Piece::from_char('P'));
        assert_eq!(position.piece_on(Square::E4), None);
        assert_eq!(position.side_to_move(), Color::White);
        assert_eq!(position.castling(), CastlingRights::ALL);
        assert_eq!(position.en_passant(), None);
        assert_eq!((position.halfmove(), position.fullmove()), (0, 1));
        assert!(!position.in_check());
    }

    #[test]
    fn every_field_is_read() {
        let position = parse("rnbqk2r/ppp1pppp/8/8/3pP3/8/PPPP1PPP/R3KBNR b Qk e3 12 34");
        assert_eq!(position.side_to_move(), Color::Black);
        assert_eq!(
            position.castling(),
            CastlingRights::WHITE_QUEENSIDE | CastlingRights::BLACK_KINGSIDE
        );
        assert_eq!(position.en_passant(), Some(Square::E3));
        assert_eq!((position.halfmove(), position.fullmove()), (12, 34));
    }

    #[test]
    fn parsed_positions_are_consistent() {
        for fen in VALID_FENS {
            assert_consistent(&parse(fen));
        }
    }

    #[test]
    fn to_fen_round_trip() {
        for fen in VALID_FENS {
            let position = parse(fen);
            assert_eq!(position.to_fen(), fen);
            assert_eq!(parse(&position.to_fen()), position);
        }
    }

    #[test]
    fn counters_and_spacing_are_flexible() {
        let short = Position::START_FEN.trim_end_matches(" 0 1");
        assert_eq!(parse(short).to_fen(), Position::START_FEN);
        let only_halfmove = parse("4k3/8/8/8/8/8/8/4K3 w - - 7");
        assert_eq!((only_halfmove.halfmove, only_halfmove.fullmove), (7, 1));
        let spaced = "  4k3/8/8/8/8/8/8/4K3   w -  - 0 1 ";
        assert_eq!(parse(spaced).to_fen(), "4k3/8/8/8/8/8/8/4K3 w - - 0 1");
    }

    #[test]
    fn useless_en_passant_square_is_dropped() {
        // after 1. e4 no black pawn can capture on e3
        let with = parse("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1");
        let without = parse("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
        assert_eq!(with.en_passant(), None);
        assert_eq!(with.hash(), without.hash());
        // a pawn on the far edge must not count as a neighbour
        let edge = parse("4k3/8/8/8/P6p/8/8/4K3 b - a3 0 1");
        assert_eq!(edge.en_passant(), None);
    }

    #[test]
    fn everything_but_the_counters_changes_the_hash() {
        let base = parse("r3k2r/8/8/8/3pP3/8/8/R3K2R b KQkq e3 0 1");
        for other in [
            "r3k2r/8/8/8/3pP3/8/8/R3K2R b KQkq - 0 1",  // en passant
            "r3k2r/8/8/8/3pP3/8/8/R3K2R b KQk e3 0 1",  // castling
            "r3k2r/8/8/8/3pP3/8/8/R3K2R w KQkq - 0 1",  // side
            "r3k2r/8/8/8/3pP3/8/8/R3K1R1 b Qkq e3 0 1", // a piece
        ] {
            assert_ne!(parse(other).hash(), base.hash(), "{other}");
        }
        let later = parse("r3k2r/8/8/8/3pP3/8/8/R3K2R b KQkq e3 9 40");
        assert_eq!(later.hash(), base.hash());
    }

    /// Each bad FEN with a part of the expected error message.
    fn assert_rejected(cases: &[(&str, &str)]) {
        for (fen, expected) in cases {
            let error = Position::from_fen(fen).expect_err(fen).to_string();
            assert!(error.contains(expected), "{fen:?} gave: {error}");
        }
    }

    #[test]
    fn rejects_malformed_text() {
        assert_rejected(&[
            ("", "bad board \"\""),
            ("hello", "bad board"),
            ("4k3/8/8/8/8/8/4K3 w - - 0 1", "bad board"), // 7 rows
            ("4k3/8/8/8/8/8/8/8/4K3 w - - 0 1", "bad board"), // 9 rows
            ("4k3/8/8/8/8/8/8/4K2 w - - 0 1", "bad board"), // short row
            ("4k3/8/8/8/8/8/8/4K4 w - - 0 1", "bad board"), // long row
            ("4k3/8/8/8/8/8/8/4K3R w - - 0 1", "bad board"), // a piece too many
            ("4k3/9/8/8/8/8/8/4K3 w - - 0 1", "bad board"),
            ("4k3/08/8/8/8/8/8/4K3 w - - 0 1", "bad board"),
            ("4k3/7x/8/8/8/8/8/4K3 w - - 0 1", "bad board"),
            ("4k3/8/8/8/8/8/8/4K3", "bad side to move \"\""),
            ("4k3/8/8/8/8/8/8/4K3 W - - 0 1", "bad side to move"),
            ("4k3/8/8/8/8/8/8/4K3 w", "bad castling rights \"\""),
            ("4k3/8/8/8/8/8/8/4K3 w KK - 0 1", "bad castling rights"),
            ("4k3/8/8/8/8/8/8/4K3 w -", "bad en passant square \"\""),
            ("4k3/8/8/8/8/8/8/4K3 w - e9 0 1", "bad en passant square"),
            ("4k3/8/8/8/8/8/8/4K3 w - - -1 1", "bad halfmove clock"),
            ("4k3/8/8/8/8/8/8/4K3 w - - 0 x", "bad move number"),
            ("4k3/8/8/8/8/8/8/4K3 w - - 0 1 moves", "bad extra text"),
        ]);
    }

    #[test]
    fn rejects_impossible_pieces() {
        assert_rejected(&[
            ("8/8/8/8/8/8/8/8 w - - 0 1", "number of kings"),
            ("8/8/8/8/8/8/8/4K3 w - - 0 1", "number of kings"),
            ("4k3/8/8/8/8/8/8/K3K3 w - - 0 1", "number of kings"),
            ("4k3/8/8/8/8/P7/PPPPPPPP/4K3 w - - 0 1", "number of pieces"),
            ("4k3/8/8/8/8/8/PPPPPPPP/QQ2K3 w - - 0 1", "number of pieces"),
            ("4k3/8/8/8/8/8/8/P3K3 w - - 0 1", "pawn on the first"),
            ("p3k3/8/8/8/8/8/8/4K3 w - - 0 1", "pawn on the first"),
        ]);
        // nine queens are fine once the pawns are gone
        parse("k7/8/8/8/8/8/QQ6/QQQQQQQK b - - 0 1");
        assert_rejected(&[("k7/8/8/8/8/8/QQQ5/QQQQQQQK b - - 0 1", "number of pieces")]);
    }

    #[test]
    fn rejects_a_capturable_king() {
        assert_rejected(&[
            ("4k3/8/8/8/8/8/8/K3R3 w - - 0 1", "could capture the king"),
            ("4k3/4K3/8/8/8/8/8/8 w - - 0 1", "could capture the king"),
        ]);
        // the same rook with Black to move is an ordinary check
        assert!(parse("4k3/8/8/8/8/8/8/K3R3 b - - 0 1").in_check());
    }

    #[test]
    fn rejects_impossible_castling() {
        assert_rejected(&[
            ("4k3/8/8/8/8/8/8/4K3 w K - 0 1", "castling rights"), // no rook
            ("4k3/8/8/8/8/8/8/4K2R w Q - 0 1", "castling rights"), // wrong rook
            ("4k3/8/8/8/8/8/8/3K3R w K - 0 1", "castling rights"), // king moved
            ("4k3/8/8/8/8/8/8/4K2r w K - 0 1", "castling rights"), // enemy rook
            ("r3k3/8/8/8/8/8/8/4K3 w k - 0 1", "castling rights"),
        ]);
    }

    #[test]
    fn rejects_impossible_en_passant() {
        assert_rejected(&[
            // wrong rank for the side to move
            ("4k3/8/8/8/3pP3/8/8/4K3 w - e3 0 1", "en passant"),
            ("4k3/8/8/8/3pP3/8/8/4K3 b - e6 0 1", "en passant"),
            // no pawn in front of it
            ("4k3/8/8/8/3p4/8/8/4K3 b - e3 0 1", "en passant"),
            // the pawn's starting square is still occupied
            ("4k3/8/8/8/3pP3/8/4P3/4K3 b - e3 0 1", "en passant"),
            // the square itself is occupied
            ("4k3/8/8/8/3pP3/4N3/8/4K3 b - e3 0 1", "en passant"),
        ]);
    }
}
