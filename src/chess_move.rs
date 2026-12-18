use std::fmt;
use std::ops::{Deref, DerefMut};

use crate::types::{PieceType, Square};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MoveFlag {
    Quiet = 0b0000,
    DoublePush = 0b0001,
    CastleKingside = 0b0010,
    CastleQueenside = 0b0011,
    Capture = 0b0100,
    EnPassant = 0b0101,
    // 0b0110 and 0b0111 are unused
    PromoteKnight = 0b1000,
    PromoteBishop = 0b1001,
    PromoteRook = 0b1010,
    PromoteQueen = 0b1011,
    CapturePromoteKnight = 0b1100,
    CapturePromoteBishop = 0b1101,
    CapturePromoteRook = 0b1110,
    CapturePromoteQueen = 0b1111,
}

/// bit:  15 14 13 12 | 11 10 9 8 7 6 | 5 4 3 2 1 0
///          flag     |      to       |    from

#[derive(Copy, Clone, PartialEq, Eq, Default)]
pub struct Move(u16);

impl Move {
    /// "No move": a1a1, which is never legal. Same value as `Move::default()`.
    pub const NULL: Self = Self(0);

    #[must_use]
    pub const fn new(from: Square, to: Square, flag: MoveFlag) -> Self {
        Self(from.raw() as u16 | (to.raw() as u16) << 6 | (flag as u16) << 12)
    }

    /// The 16 bits as a number, for the transposition table.
    pub(crate) const fn to_bits(self) -> u16 {
        self.0
    }

    /// The reverse of [`Self::to_bits`]. The bits must come from a real move.
    pub(crate) const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    #[must_use]
    pub const fn from(self) -> Square {
        Square::ALL[(self.0 & 0x3F) as usize]
    }

    #[must_use]
    pub const fn to(self) -> Square {
        Square::ALL[((self.0 >> 6) & 0x3F) as usize]
    }

    #[must_use]
    pub const fn flag(self) -> MoveFlag {
        match self.0 >> 12 {
            0b0000 => MoveFlag::Quiet,
            0b0001 => MoveFlag::DoublePush,
            0b0010 => MoveFlag::CastleKingside,
            0b0011 => MoveFlag::CastleQueenside,
            0b0100 => MoveFlag::Capture,
            0b0101 => MoveFlag::EnPassant,
            0b1000 => MoveFlag::PromoteKnight,
            0b1001 => MoveFlag::PromoteBishop,
            0b1010 => MoveFlag::PromoteRook,
            0b1011 => MoveFlag::PromoteQueen,
            0b1100 => MoveFlag::CapturePromoteKnight,
            0b1101 => MoveFlag::CapturePromoteBishop,
            0b1110 => MoveFlag::CapturePromoteRook,
            0b1111 => MoveFlag::CapturePromoteQueen,
            _ => unreachable!(),
        }
    }

    #[must_use]
    pub const fn is_capture(self) -> bool {
        self.0 & (0b0100 << 12) != 0
    }

    #[must_use]
    pub const fn promotion(self) -> Option<PieceType> {
        if self.0 & (0b1000 << 12) == 0 {
            return None;
        }
        Some(match (self.0 >> 12) & 0b11 {
            0 => PieceType::Knight,
            1 => PieceType::Bishop,
            2 => PieceType::Rook,
            3 => PieceType::Queen,
            _ => unreachable!(),
        })
    }

    /// Whether this is a capture or a promotion, so that it changes the material.
    #[must_use]
    pub const fn is_tactical(self) -> bool {
        self.is_capture() || self.promotion().is_some()
    }

    /// The square of the captured piece, or `None` if this isn't a capture.
    ///
    /// This is `to()` except for en passant, where the pawn is beside `from()`.
    #[must_use]
    pub const fn captured_square(self) -> Option<Square> {
        match self.flag() {
            MoveFlag::EnPassant => Some(Square::new(self.to().file(), self.from().rank())),
            _ if self.is_capture() => Some(self.to()),
            _ => None,
        }
    }
}

impl fmt::Display for Move {
    /// UCI form: `e2e4`, `e7e8q` for promotions, `0000` for [`Move::NULL`].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::NULL {
            return f.write_str("0000");
        }
        write!(f, "{}{}", self.from(), self.to())?;
        if let Some(kind) = self.promotion() {
            write!(f, "{}", kind.to_char())?;
        }
        Ok(())
    }
}

impl fmt::Debug for Move {
    /// The UCI form plus the flag, e.g. `e2e4 DoublePush`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::NULL {
            return f.write_str("NULL");
        }
        write!(f, "{self} {:?}", self.flag())
    }
}

/// A list of moves stored inline, so filling one never allocates.
///
/// It dereferences to a slice of the pushed moves, which provides `len`,
/// `is_empty`, `iter`, indexing, `swap`, `contains` and so on.
pub struct MoveList {
    moves: [Move; Self::CAPACITY],
    len: usize,
}

impl MoveList {
    /// Enough for any legal position: the known maximum is 218 moves.
    pub const CAPACITY: usize = 256;

    #[must_use]
    pub const fn new() -> Self {
        Self {
            moves: [Move::NULL; Self::CAPACITY],
            len: 0,
        }
    }

    /// Adds a move to the end.
    ///
    /// # Panics
    ///
    /// If the list already holds [`Self::CAPACITY`] moves.
    pub const fn push(&mut self, mv: Move) {
        self.moves[self.len] = mv;
        self.len += 1;
    }
}

impl Default for MoveList {
    fn default() -> Self {
        Self::new()
    }
}

impl Deref for MoveList {
    type Target = [Move];

    fn deref(&self) -> &[Move] {
        &self.moves[..self.len]
    }
}

impl DerefMut for MoveList {
    fn deref_mut(&mut self) -> &mut [Move] {
        &mut self.moves[..self.len]
    }
}

impl<'a> IntoIterator for &'a MoveList {
    type Item = &'a Move;
    type IntoIter = std::slice::Iter<'a, Move>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl fmt::Debug for MoveList {
    /// Only the pushed moves, not the unused slots.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every flag with its expected 4-bit code, capture bit and promotion piece.
    const FLAGS: [(MoveFlag, u16, bool, Option<PieceType>); 14] = [
        (MoveFlag::Quiet, 0, false, None),
        (MoveFlag::DoublePush, 1, false, None),
        (MoveFlag::CastleKingside, 2, false, None),
        (MoveFlag::CastleQueenside, 3, false, None),
        (MoveFlag::Capture, 4, true, None),
        (MoveFlag::EnPassant, 5, true, None),
        (MoveFlag::PromoteKnight, 8, false, Some(PieceType::Knight)),
        (MoveFlag::PromoteBishop, 9, false, Some(PieceType::Bishop)),
        (MoveFlag::PromoteRook, 10, false, Some(PieceType::Rook)),
        (MoveFlag::PromoteQueen, 11, false, Some(PieceType::Queen)),
        (
            MoveFlag::CapturePromoteKnight,
            12,
            true,
            Some(PieceType::Knight),
        ),
        (
            MoveFlag::CapturePromoteBishop,
            13,
            true,
            Some(PieceType::Bishop),
        ),
        (
            MoveFlag::CapturePromoteRook,
            14,
            true,
            Some(PieceType::Rook),
        ),
        (
            MoveFlag::CapturePromoteQueen,
            15,
            true,
            Some(PieceType::Queen),
        ),
    ];

    #[test]
    fn move_is_two_bytes() {
        assert_eq!(size_of::<Move>(), 2);
    }

    #[test]
    fn bit_layout() {
        // from = a1 (0), to = h8 (63): only the six `to` bits are set
        assert_eq!(Move::new(Square::A1, Square::H8, MoveFlag::Quiet).0, 0x0FC0);
        // from = h8 (63), to = a1 (0): only the six `from` bits are set
        assert_eq!(Move::new(Square::H8, Square::A1, MoveFlag::Quiet).0, 0x003F);
        for (flag, code, _, _) in FLAGS {
            assert_eq!(Move::new(Square::A1, Square::A1, flag).0, code << 12);
        }
    }

    #[test]
    fn round_trip_every_square_pair_and_flag() {
        for (flag, ..) in FLAGS {
            for from in Square::ALL {
                for to in Square::ALL {
                    let mv = Move::new(from, to, flag);
                    assert_eq!((mv.from(), mv.to(), mv.flag()), (from, to, flag));
                }
            }
        }
    }

    #[test]
    fn capture_and_promotion_for_every_flag() {
        // h7-g8 has many square bits set, so a wrong shift would read them
        for (flag, _, capture, promotion) in FLAGS {
            let mv = Move::new(Square::H7, Square::G8, flag);
            assert_eq!(mv.is_capture(), capture, "{flag:?}");
            assert_eq!(mv.promotion(), promotion, "{flag:?}");
            assert_eq!(mv.is_tactical(), capture || promotion.is_some());
        }
    }

    #[test]
    fn captured_square_is_to_for_captures_and_none_otherwise() {
        for (flag, _, capture, _) in FLAGS {
            if flag == MoveFlag::EnPassant {
                continue; // covered below
            }
            let mv = Move::new(Square::H7, Square::G8, flag);
            let expected = capture.then_some(Square::G8);
            assert_eq!(mv.captured_square(), expected, "{flag:?}");
        }
    }

    #[test]
    fn en_passant_captures_the_pawn_beside_from() {
        let captured = |from, to| Move::new(from, to, MoveFlag::EnPassant).captured_square();
        // white, capturing to either side
        assert_eq!(captured(Square::E5, Square::D6), Some(Square::D5));
        assert_eq!(captured(Square::E5, Square::F6), Some(Square::F5));
        // black, capturing to either side
        assert_eq!(captured(Square::D4, Square::C3), Some(Square::C4));
        assert_eq!(captured(Square::D4, Square::E3), Some(Square::E4));
    }

    #[test]
    fn default_is_a1a1_quiet() {
        let mv = Move::default();
        assert_eq!(mv.from(), Square::A1);
        assert_eq!(mv.to(), Square::A1);
        assert_eq!(mv.flag(), MoveFlag::Quiet);
    }

    #[test]
    fn equality_compares_squares_and_flag() {
        let quiet = Move::new(Square::E2, Square::E4, MoveFlag::Quiet);
        assert_eq!(quiet, Move::new(Square::E2, Square::E4, MoveFlag::Quiet));
        assert_ne!(
            quiet,
            Move::new(Square::E2, Square::E4, MoveFlag::DoublePush)
        );
        assert_ne!(quiet, Move::new(Square::E4, Square::E2, MoveFlag::Quiet));
    }

    #[test]
    fn move_works_in_const_context() {
        const MV: Move = Move::new(Square::E5, Square::D6, MoveFlag::EnPassant);
        const CAPTURED: Option<Square> = MV.captured_square();
        const PROMOTION: Option<PieceType> = MV.promotion();
        assert_eq!(CAPTURED, Some(Square::D5));
        assert_eq!(PROMOTION, None);
    }

    // ---------- NULL ----------

    #[test]
    fn null_is_the_default_move() {
        assert_eq!(Move::NULL, Move::default());
        assert_eq!(Move::NULL.captured_square(), None);
        assert_eq!(Move::NULL.promotion(), None);
    }

    #[test]
    fn no_move_between_different_squares_is_null() {
        for (flag, ..) in FLAGS {
            for from in Square::ALL {
                for to in Square::ALL {
                    if from != to {
                        assert_ne!(Move::new(from, to, flag), Move::NULL);
                    }
                }
            }
        }
    }

    // ---------- Display / Debug ----------

    #[test]
    fn display_is_uci() {
        let text = |from, to, flag| Move::new(from, to, flag).to_string();
        assert_eq!(text(Square::E2, Square::E4, MoveFlag::DoublePush), "e2e4");
        assert_eq!(text(Square::E4, Square::D5, MoveFlag::Capture), "e4d5");
        assert_eq!(text(Square::E5, Square::D6, MoveFlag::EnPassant), "e5d6");
        assert_eq!(
            text(Square::E1, Square::G1, MoveFlag::CastleKingside),
            "e1g1"
        );
        assert_eq!(Move::NULL.to_string(), "0000");
    }

    #[test]
    fn display_promotions_are_lowercase_for_both_colors() {
        // the old engine printed white promotions as `e7e8Q`
        let white = Move::new(Square::E7, Square::E8, MoveFlag::PromoteQueen);
        let black = Move::new(Square::A2, Square::B1, MoveFlag::CapturePromoteKnight);
        assert_eq!(white.to_string(), "e7e8q");
        assert_eq!(black.to_string(), "a2b1n");
    }

    #[test]
    fn display_adds_a_letter_only_for_promotions() {
        for (flag, _, _, promotion) in FLAGS {
            let expected = match promotion {
                Some(kind) => format!("h7g8{}", kind.to_char()),
                None => "h7g8".to_string(),
            };
            assert_eq!(
                Move::new(Square::H7, Square::G8, flag).to_string(),
                expected
            );
        }
    }

    #[test]
    fn debug_shows_the_flag() {
        let push = Move::new(Square::E2, Square::E4, MoveFlag::DoublePush);
        let promotion = Move::new(Square::A7, Square::B8, MoveFlag::CapturePromoteRook);
        assert_eq!(format!("{push:?}"), "e2e4 DoublePush");
        assert_eq!(format!("{promotion:?}"), "a7b8r CapturePromoteRook");
        assert_eq!(format!("{:?}", Move::NULL), "NULL");
    }

    // ---------- MoveList ----------

    const E2E4: Move = Move::new(Square::E2, Square::E4, MoveFlag::DoublePush);
    const G1F3: Move = Move::new(Square::G1, Square::F3, MoveFlag::Quiet);
    const E4D5: Move = Move::new(Square::E4, Square::D5, MoveFlag::Capture);

    fn sample_list() -> MoveList {
        let mut list = MoveList::new();
        for mv in [E2E4, G1F3, E4D5] {
            list.push(mv);
        }
        list
    }

    #[test]
    fn new_and_default_lists_are_empty() {
        for list in [MoveList::new(), MoveList::default()] {
            assert!(list.is_empty());
            assert_eq!(list.len(), 0);
            assert_eq!(list.iter().next(), None);
        }
    }

    #[test]
    fn push_keeps_order() {
        let list = sample_list();
        assert_eq!(list.len(), 3);
        assert_eq!(*list, [E2E4, G1F3, E4D5]);
    }

    #[test]
    fn for_loop_visits_only_pushed_moves() {
        let mut visited = Vec::new();
        for &mv in &sample_list() {
            visited.push(mv);
        }
        assert_eq!(visited, [E2E4, G1F3, E4D5]);
    }

    #[test]
    fn index_and_swap() {
        let mut list = sample_list();
        assert_eq!(list[1], G1F3);
        list.swap(0, 2); // what move ordering will do
        assert_eq!(*list, [E4D5, G1F3, E2E4]);
        list[0] = Move::NULL;
        assert_eq!(list[0], Move::NULL);
        assert_eq!(list.len(), 3);
    }

    #[test]
    #[should_panic(expected = "index out of bounds")]
    fn unused_slots_cannot_be_read() {
        let list = sample_list();
        let _ = list[list.len()];
    }

    #[test]
    fn holds_exactly_capacity_moves() {
        let mut list = MoveList::new();
        for _ in 0..MoveList::CAPACITY {
            list.push(E2E4);
        }
        assert_eq!(list.len(), MoveList::CAPACITY);
        assert!(list.iter().all(|&mv| mv == E2E4));
    }

    #[test]
    #[should_panic(expected = "index out of bounds")]
    fn push_past_capacity_panics() {
        let mut list = MoveList::new();
        for _ in 0..=MoveList::CAPACITY {
            list.push(E2E4);
        }
    }

    #[test]
    fn list_debug_shows_only_pushed_moves() {
        assert_eq!(
            format!("{:?}", sample_list()),
            "[e2e4 DoublePush, g1f3 Quiet, e4d5 Capture]"
        );
    }
}
