mod fen;
mod history;
mod make_move;

pub use fen::FenError;
pub use history::History;

use std::fmt;

use crate::attacks::{bishop_attacks, king_attacks, knight_attacks, pawn_attacks, rook_attacks};
use crate::bitboard::Bitboard;
use crate::eval::{self, Score};
use crate::types::{CastlingRights, Color, File, Piece, PieceType, Rank, Square};
use crate::zobrist;

/// A chess position: the pieces plus everything else that affects legal moves.
#[derive(Clone, PartialEq, Eq)]
pub struct Position {
    by_type: [Bitboard; PieceType::COUNT],
    by_color: [Bitboard; Color::COUNT],
    mailbox: [Option<Piece>; 64],
    side: Color,
    castling: CastlingRights,
    en_passant: Option<Square>,
    halfmove: u16,
    fullmove: u16,
    hash: u64,
    /// The sum of all piece values and square bonuses, White's minus Black's.
    placement: Score,
    /// The sum of all phase weights: high with many pieces, 0 without any.
    phase: i32,
    /// Enemy pieces giving check. Set by `update_checkers`, not by the helpers.
    checkers: Bitboard,
}

/// Building and changing a position.
///
/// These are the only functions that write to the fields the hash covers. Each
/// one keeps the bitboards, the mailbox, the hash and the score in step.
impl Position {
    /// No pieces, White to move, no castling rights.
    fn empty() -> Self {
        Self {
            by_type: [Bitboard::EMPTY; PieceType::COUNT],
            by_color: [Bitboard::EMPTY; Color::COUNT],
            mailbox: [None; 64],
            side: Color::White,
            castling: CastlingRights::NONE,
            en_passant: None,
            halfmove: 0,
            fullmove: 1,
            hash: zobrist::castling(CastlingRights::NONE),
            placement: Score::ZERO,
            phase: 0,
            checkers: Bitboard::EMPTY,
        }
    }

    /// Puts `piece` on `square`, which must be empty.
    fn put_piece(&mut self, piece: Piece, square: Square) {
        debug_assert!(self.piece_on(square).is_none(), "{square} is occupied");
        self.by_type[piece.kind().index()].set(square);
        self.by_color[piece.color().index()].set(square);
        self.mailbox[square.index()] = Some(piece);
        self.hash ^= zobrist::piece(piece, square);
        self.placement += eval::piece_placement(piece, square);
        self.phase += eval::phase_weight(piece.kind());
    }

    /// Takes the piece off `square` and returns it, or `None` if there was none.
    fn remove_piece(&mut self, square: Square) -> Option<Piece> {
        let piece = self.mailbox[square.index()].take()?;
        self.by_type[piece.kind().index()].clear(square);
        self.by_color[piece.color().index()].clear(square);
        self.hash ^= zobrist::piece(piece, square);
        self.placement -= eval::piece_placement(piece, square);
        self.phase -= eval::phase_weight(piece.kind());
        Some(piece)
    }

    /// Moves the piece on `from` to `to`, which must be empty: remove a captured
    /// piece first.
    fn move_piece(&mut self, from: Square, to: Square) {
        let piece = self.remove_piece(from);
        debug_assert!(piece.is_some(), "no piece on {from}");
        if let Some(piece) = piece {
            self.put_piece(piece, to);
        }
    }

    fn set_castling(&mut self, rights: CastlingRights) {
        self.hash ^= zobrist::castling(self.castling) ^ zobrist::castling(rights);
        self.castling = rights;
    }

    fn set_en_passant(&mut self, square: Option<Square>) {
        if let Some(old) = self.en_passant {
            self.hash ^= zobrist::en_passant(old.file());
        }
        if let Some(new) = square {
            self.hash ^= zobrist::en_passant(new.file());
        }
        self.en_passant = square;
    }

    fn switch_side(&mut self) {
        self.side = !self.side;
        self.hash ^= zobrist::BLACK_TO_MOVE;
    }

    /// Works out `checkers` again. Call it once all other changes are done.
    fn update_checkers(&mut self) {
        let king = self.king(self.side);
        self.checkers = self.attackers_to(king, self.occupied()) & self.color(!self.side);
    }

    /// Whether the side to move has a pawn that attacks `square`.
    ///
    /// An en passant square only counts if this is true. Otherwise the same
    /// position would get two different hashes, and repetitions would be missed.
    fn can_capture_en_passant(&self, square: Square) -> bool {
        // looked up from the target square, so the color is reversed
        let from = pawn_attacks(square, !self.side);
        !(from & self.pieces(self.side, PieceType::Pawn)).is_empty()
    }
}

/// Reading a position.
impl Position {
    /// The piece on `square`, if any.
    #[must_use]
    pub const fn piece_on(&self, square: Square) -> Option<Piece> {
        self.mailbox[square.index()]
    }

    /// All pieces of one color and kind, e.g. the black knights.
    #[must_use]
    pub fn pieces(&self, color: Color, kind: PieceType) -> Bitboard {
        self.color(color) & self.by_type[kind.index()]
    }

    /// All pieces of one color.
    #[must_use]
    pub const fn color(&self, color: Color) -> Bitboard {
        self.by_color[color.index()]
    }

    /// Every square with a piece on it.
    #[must_use]
    pub fn occupied(&self) -> Bitboard {
        self.color(Color::White) | self.color(Color::Black)
    }

    #[must_use]
    pub const fn side_to_move(&self) -> Color {
        self.side
    }

    #[must_use]
    pub const fn castling(&self) -> CastlingRights {
        self.castling
    }

    /// The square a pawn would land on by capturing en passant, if any.
    #[must_use]
    pub const fn en_passant(&self) -> Option<Square> {
        self.en_passant
    }

    /// Half-moves since the last capture or pawn move, for the 50-move rule.
    #[must_use]
    pub const fn halfmove(&self) -> u16 {
        self.halfmove
    }

    /// The move number, starting at 1 and going up after each Black move.
    #[must_use]
    pub const fn fullmove(&self) -> u16 {
        self.fullmove
    }

    /// The Zobrist hash. The move counters are not part of it.
    #[must_use]
    pub const fn hash(&self) -> u64 {
        self.hash
    }

    /// Material and piece placement, White's minus Black's.
    #[must_use]
    pub(crate) const fn placement(&self) -> Score {
        self.placement
    }

    /// The sum of the phase weights of all pieces.
    #[must_use]
    pub(crate) const fn phase(&self) -> i32 {
        self.phase
    }

    /// The enemy pieces giving check to the side to move.
    #[must_use]
    pub const fn checkers(&self) -> Bitboard {
        self.checkers
    }

    #[must_use]
    pub const fn in_check(&self) -> bool {
        !self.checkers.is_empty()
    }

    /// The square of one side's king.
    ///
    /// # Panics
    ///
    /// Never for a position from `from_fen`, which makes sure both kings exist.
    #[must_use]
    pub fn king(&self, color: Color) -> Square {
        let king = self.pieces(color, PieceType::King).lsb();
        king.expect("both sides have a king")
    }

    /// The pieces of both colors that attack `square`.
    ///
    /// `occupied` is a parameter so that callers can ask what would happen if a
    /// piece were missing, such as the king stepping out of the way.
    #[must_use]
    pub fn attackers_to(&self, square: Square, occupied: Bitboard) -> Bitboard {
        let kind = |kind: PieceType| self.by_type[kind.index()];
        let queens = kind(PieceType::Queen);

        // Looked up from the target: if a knight on `square` would attack a
        // knight, that knight attacks `square`. For pawns the color flips.
        (knight_attacks(square) & kind(PieceType::Knight))
            | (king_attacks(square) & kind(PieceType::King))
            | (pawn_attacks(square, Color::Black) & self.pieces(Color::White, PieceType::Pawn))
            | (pawn_attacks(square, Color::White) & self.pieces(Color::Black, PieceType::Pawn))
            | (bishop_attacks(square, occupied) & (kind(PieceType::Bishop) | queens))
            | (rook_attacks(square, occupied) & (kind(PieceType::Rook) | queens))
    }

    /// Whether any piece of color `by` attacks `square`.
    #[must_use]
    pub fn is_attacked(&self, square: Square, by: Color) -> bool {
        !(self.attackers_to(square, self.occupied()) & self.color(by)).is_empty()
    }
}

impl fmt::Display for Position {
    /// The board from White's side, then the FEN and the hash.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for rank in Rank::ALL.into_iter().rev() {
            write!(f, "{} ", rank.to_char())?;
            for file in File::ALL {
                let piece = self.piece_on(Square::new(file, rank));
                write!(f, " {}", piece.map_or('.', Piece::to_char))?;
            }
            writeln!(f)?;
        }
        writeln!(f, "   a b c d e f g h\n")?;
        writeln!(f, "FEN:  {}", self.to_fen())?;
        write!(f, "Hash: {:#018x}", self.hash)
    }
}

impl fmt::Debug for Position {
    /// Just the FEN, which keeps failed tests readable.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Position({:?})", self.to_fen())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE_KNIGHT: Piece = Piece::new(Color::White, PieceType::Knight);
    const BLACK_QUEEN: Piece = Piece::new(Color::Black, PieceType::Queen);

    /// Rebuilds everything else from the mailbox and compares it.
    pub(super) fn assert_consistent(position: &Position) {
        let mut by_type = [Bitboard::EMPTY; PieceType::COUNT];
        let mut by_color = [Bitboard::EMPTY; Color::COUNT];
        let mut hash = zobrist::castling(position.castling);
        let mut placement = Score::ZERO;
        let mut phase = 0;
        for square in Square::ALL {
            if let Some(piece) = position.mailbox[square.index()] {
                by_type[piece.kind().index()].set(square);
                by_color[piece.color().index()].set(square);
                hash ^= zobrist::piece(piece, square);
                placement += eval::piece_placement(piece, square);
                phase += eval::phase_weight(piece.kind());
            }
        }
        if let Some(square) = position.en_passant {
            hash ^= zobrist::en_passant(square.file());
        }
        if position.side == Color::Black {
            hash ^= zobrist::BLACK_TO_MOVE;
        }
        assert_eq!(position.by_type, by_type);
        assert_eq!(position.by_color, by_color);
        assert_eq!(position.hash, hash);
        assert_eq!(position.placement, placement);
        assert_eq!(position.phase, phase);
    }

    #[test]
    fn empty_position() {
        let position = Position::empty();
        assert!(position.occupied().is_empty());
        assert!(Square::ALL.iter().all(|&s| position.piece_on(s).is_none()));
        assert_eq!(position.side_to_move(), Color::White);
        assert_eq!(position.castling(), CastlingRights::NONE);
        assert_eq!(position.en_passant(), None);
        assert_eq!((position.halfmove(), position.fullmove()), (0, 1));
        assert_consistent(&position);
    }

    #[test]
    fn put_and_read_pieces() {
        let mut position = Position::empty();
        position.put_piece(WHITE_KNIGHT, Square::F3);
        position.put_piece(BLACK_QUEEN, Square::D8);

        assert_eq!(position.piece_on(Square::F3), Some(WHITE_KNIGHT));
        assert_eq!(position.piece_on(Square::D8), Some(BLACK_QUEEN));
        assert_eq!(position.piece_on(Square::E4), None);

        let knights = position.pieces(Color::White, PieceType::Knight);
        assert_eq!(knights.into_iter().collect::<Vec<_>>(), [Square::F3]);
        // right kind with the wrong color, and the other way round
        assert!(position.pieces(Color::Black, PieceType::Knight).is_empty());
        assert!(position.pieces(Color::White, PieceType::Queen).is_empty());

        assert_eq!(position.color(Color::White), knights);
        assert_eq!(position.occupied().count(), 2);
        assert_consistent(&position);
    }

    #[test]
    fn remove_returns_the_piece_and_restores_everything() {
        let mut position = Position::empty();
        position.put_piece(WHITE_KNIGHT, Square::F3);
        let before = position.hash();

        position.put_piece(BLACK_QUEEN, Square::D8);
        assert_ne!(position.hash(), before);
        assert_eq!(position.remove_piece(Square::D8), Some(BLACK_QUEEN));
        assert_eq!(position.hash(), before);
        assert_eq!(position.piece_on(Square::D8), None);
        assert_consistent(&position);
    }

    #[test]
    fn removing_from_an_empty_square_changes_nothing() {
        let mut position = Position::empty();
        position.put_piece(WHITE_KNIGHT, Square::F3);
        let before = position.hash();
        assert_eq!(position.remove_piece(Square::E4), None);
        assert_eq!(position.hash(), before);
        assert_consistent(&position);
    }

    #[test]
    fn same_position_by_another_route_has_the_same_hash() {
        let mut moved = Position::empty();
        moved.put_piece(WHITE_KNIGHT, Square::G1);
        moved.move_piece(Square::G1, Square::F3);

        let mut direct = Position::empty();
        direct.put_piece(WHITE_KNIGHT, Square::F3);

        assert_eq!(moved.hash(), direct.hash());
        assert_eq!(moved.piece_on(Square::G1), None);
        assert_eq!(moved.piece_on(Square::F3), Some(WHITE_KNIGHT));
        assert_consistent(&moved);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "f3 is occupied")]
    fn putting_a_piece_on_another_is_caught() {
        let mut position = Position::empty();
        position.put_piece(WHITE_KNIGHT, Square::F3);
        position.put_piece(BLACK_QUEEN, Square::F3);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "no piece on e2")]
    fn moving_from_an_empty_square_is_caught() {
        Position::empty().move_piece(Square::E2, Square::E4);
    }

    #[test]
    fn setters_change_the_hash_and_can_be_undone() {
        let mut position = Position::empty();
        let start = position.hash();

        position.set_castling(CastlingRights::ALL);
        assert_eq!(position.castling(), CastlingRights::ALL);
        assert_consistent(&position);
        let with_castling = position.hash();
        assert_ne!(with_castling, start);

        position.set_en_passant(Some(Square::E3));
        assert_eq!(position.en_passant(), Some(Square::E3));
        assert_consistent(&position);
        // replacing one square with another must take the old key out
        position.set_en_passant(Some(Square::C6));
        assert_consistent(&position);
        position.set_en_passant(None);
        assert_eq!(position.hash(), with_castling);

        position.switch_side();
        assert_eq!(position.side_to_move(), Color::Black);
        assert_ne!(position.hash(), with_castling);
        assert_consistent(&position);
        position.switch_side();
        assert_eq!(position.side_to_move(), Color::White);

        position.set_castling(CastlingRights::NONE);
        assert_eq!(position.hash(), start);
    }

    #[test]
    fn long_random_sequence_stays_consistent() {
        let mut position = Position::empty();
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut random = |limit: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from((state >> 32) % limit).unwrap()
        };
        for _ in 0..2_000 {
            let (from, to) = (Square::ALL[random(64)], Square::ALL[random(64)]);
            let piece = Piece::new(Color::ALL[random(2)], PieceType::ALL[random(6)]);
            if position.piece_on(from).is_none() {
                position.put_piece(piece, from);
            } else if from == to {
                position.remove_piece(from);
            } else {
                // a capture, or a plain move if `to` is empty
                position.remove_piece(to);
                position.move_piece(from, to);
            }
            position.switch_side();
            assert_consistent(&position);
        }
    }

    // ---------- attacks and checks ----------

    fn fen(text: &str) -> Position {
        Position::from_fen(text).unwrap()
    }

    fn squares(bb: Bitboard) -> Vec<Square> {
        bb.into_iter().collect()
    }

    #[test]
    fn attackers_to_matches_each_piece_looking_forward() {
        for text in fen::tests::VALID_FENS {
            let position = fen(text);
            let occupied = position.occupied();
            for target in Square::ALL {
                let mut expected = Bitboard::EMPTY;
                for from in occupied {
                    let piece = position.piece_on(from).unwrap();
                    let attacks = match piece.kind() {
                        PieceType::Pawn => pawn_attacks(from, piece.color()),
                        PieceType::Knight => knight_attacks(from),
                        PieceType::Bishop => bishop_attacks(from, occupied),
                        PieceType::Rook => rook_attacks(from, occupied),
                        PieceType::Queen => {
                            bishop_attacks(from, occupied) | rook_attacks(from, occupied)
                        }
                        PieceType::King => king_attacks(from),
                    };
                    if attacks.contains(target) {
                        expected.set(from);
                    }
                }
                let attackers = position.attackers_to(target, occupied);
                assert_eq!(attackers, expected, "{text}: {target}");
                for color in Color::ALL {
                    assert_eq!(
                        position.is_attacked(target, color),
                        !(expected & position.color(color)).is_empty()
                    );
                }
            }
        }
    }

    #[test]
    fn checkers_by_every_kind_of_piece() {
        use Square as S;
        let cases: [(&str, &[Square]); 9] = [
            (Position::START_FEN, &[]),
            ("4k3/8/8/8/8/3n4/8/4K3 w - - 0 1", &[S::D3]),
            ("4k3/8/8/8/7b/8/8/4K3 w - - 0 1", &[S::H4]),
            ("4k3/8/8/8/8/8/8/r3K3 w - - 0 1", &[S::A1]),
            ("4k3/8/8/4q3/8/8/8/4K3 w - - 0 1", &[S::E5]),
            ("4k3/8/8/8/8/8/3p4/4K3 w - - 0 1", &[S::D2]),
            // a white pawn checking black
            ("4k3/5P2/8/8/8/8/8/4K3 b - - 0 1", &[S::F7]),
            // double check
            ("4k3/8/8/8/4r3/3n4/8/4K3 w - - 0 1", &[S::D3, S::E4]),
            // blocked: the rook's line is closed by a pawn
            ("4k3/8/8/8/4r3/8/4P3/4K3 w - - 0 1", &[]),
        ];
        for (text, expected) in cases {
            let position = fen(text);
            assert_eq!(squares(position.checkers()), expected, "{text}");
            assert_eq!(position.in_check(), !expected.is_empty(), "{text}");
        }
    }

    #[test]
    fn king_finds_both_kings() {
        let position = fen("4k3/8/8/8/8/8/8/K7 w - - 0 1");
        assert_eq!(position.king(Color::White), Square::A1);
        assert_eq!(position.king(Color::Black), Square::E8);
    }

    // ---------- printing ----------

    #[test]
    fn display_shows_the_board_and_fen() {
        let text = fen("4k3/8/8/8/8/8/PP6/RN2K3 w Q - 0 1").to_string();
        let expected = "\
8  . . . . k . . .
7  . . . . . . . .
6  . . . . . . . .
5  . . . . . . . .
4  . . . . . . . .
3  . . . . . . . .
2  P P . . . . . .
1  R N . . K . . .
   a b c d e f g h

FEN:  4k3/8/8/8/8/8/PP6/RN2K3 w Q - 0 1
Hash: 0x";
        assert!(text.starts_with(expected), "{text}");
    }

    #[test]
    fn debug_is_the_fen() {
        let text = format!("{:?}", fen(Position::START_FEN));
        assert_eq!(text, format!("Position({:?})", Position::START_FEN));
    }
}
