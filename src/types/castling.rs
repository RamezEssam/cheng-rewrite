use std::fmt;
use std::ops::{BitOr, BitOrAssign};
use std::str::FromStr;

use crate::types::{Color, Square};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CastlingRights(u8);

impl CastlingRights {
    pub const NONE: Self = Self(0);
    pub const WHITE_KINGSIDE: Self = Self(0b0001);
    pub const WHITE_QUEENSIDE: Self = Self(0b0010);
    pub const BLACK_KINGSIDE: Self = Self(0b0100);
    pub const BLACK_QUEENSIDE: Self = Self(0b1000);
    pub const ALL: Self = Self(0b1111);

    #[must_use]
    pub const fn has(self, rights: Self) -> bool {
        self.0 & rights.0 == rights.0
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn remove(&mut self, rights: Self) {
        self.0 &= !rights.0;
    }
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    #[must_use]
    pub const fn kingside(color: Color) -> Self {
        match color {
            Color::White => Self::WHITE_KINGSIDE,
            Color::Black => Self::BLACK_KINGSIDE,
        }
    }

    #[must_use]
    pub const fn queenside(color: Color) -> Self {
        match color {
            Color::White => Self::WHITE_QUEENSIDE,
            Color::Black => Self::BLACK_QUEENSIDE,
        }
    }

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The rights left after a move from `from` to `to`.
    ///
    /// Moving the king, moving a rook off its home square, or capturing a rook on
    /// its home square removes the matching rights. `from` covers the first two,
    /// `to` covers the capture.
    #[must_use]
    pub const fn after_move(self, from: Square, to: Square) -> Self {
        Self(self.0 & UPDATE_MASK[from.index()] & UPDATE_MASK[to.index()])
    }

    /// FEN letters in the order they are printed.
    const FEN_LETTERS: [(Self, char); 4] = [
        (Self::WHITE_KINGSIDE, 'K'),
        (Self::WHITE_QUEENSIDE, 'Q'),
        (Self::BLACK_KINGSIDE, 'k'),
        (Self::BLACK_QUEENSIDE, 'q'),
    ];
}

/// For each square, the rights that survive a move from or to it.
/// Every square keeps all rights except the king and rook home squares.
const UPDATE_MASK: [u8; 64] = {
    const fn all_except(rights: CastlingRights) -> u8 {
        CastlingRights::ALL.0 & !rights.0
    }

    let white_both = CastlingRights::WHITE_KINGSIDE.union(CastlingRights::WHITE_QUEENSIDE);
    let black_both = CastlingRights::BLACK_KINGSIDE.union(CastlingRights::BLACK_QUEENSIDE);

    let mut masks = [CastlingRights::ALL.0; 64];
    masks[Square::A1.index()] = all_except(CastlingRights::WHITE_QUEENSIDE);
    masks[Square::E1.index()] = all_except(white_both);
    masks[Square::H1.index()] = all_except(CastlingRights::WHITE_KINGSIDE);
    masks[Square::A8.index()] = all_except(CastlingRights::BLACK_QUEENSIDE);
    masks[Square::E8.index()] = all_except(black_both);
    masks[Square::H8.index()] = all_except(CastlingRights::BLACK_KINGSIDE);
    masks
};

impl BitOr for CastlingRights {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl BitOrAssign for CastlingRights {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = self.union(rhs);
    }
}

impl fmt::Display for CastlingRights {
    /// FEN form: `KQkq` order for the rights that are set, or `-` for none.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            return f.write_str("-");
        }
        for (flag, letter) in Self::FEN_LETTERS {
            if self.has(flag) {
                write!(f, "{letter}")?;
            }
        }
        Ok(())
    }
}

/// Error returned when a string is not a valid FEN castling field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseCastlingError {
    input: String,
}

impl fmt::Display for ParseCastlingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid castling rights {:?}: expected \"-\" or the letters KQkq, each at most once",
            self.input
        )
    }
}

impl std::error::Error for ParseCastlingError {}

impl FromStr for CastlingRights {
    type Err = ParseCastlingError;

    /// Parses `-` or a non-empty set of `KQkq` letters in any order, each at most once.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let error = || ParseCastlingError {
            input: s.to_owned(),
        };

        if s == "-" {
            return Ok(Self::NONE);
        }
        if s.is_empty() {
            return Err(error());
        }

        let mut rights = Self::NONE;
        for c in s.chars() {
            let flag = Self::FEN_LETTERS
                .iter()
                .find(|&&(_, letter)| letter == c)
                .map(|&(flag, _)| flag)
                .ok_or_else(error)?;
            if rights.has(flag) {
                return Err(error()); // duplicate letter
            }
            rights |= flag;
        }
        Ok(rights)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitor_combines_flags() {
        let white = CastlingRights::WHITE_KINGSIDE | CastlingRights::WHITE_QUEENSIDE;
        assert!(white.has(CastlingRights::WHITE_KINGSIDE));
        assert!(white.has(CastlingRights::WHITE_QUEENSIDE));
        assert!(!white.has(CastlingRights::BLACK_KINGSIDE));
        assert_eq!(white | white, white); // OR-ing twice changes nothing
    }

    const FLAGS: [CastlingRights; 4] = [
        CastlingRights::WHITE_KINGSIDE,
        CastlingRights::WHITE_QUEENSIDE,
        CastlingRights::BLACK_KINGSIDE,
        CastlingRights::BLACK_QUEENSIDE,
    ];

    /// All 16 possible values, built from the private field (tests may use it).
    fn every_value() -> impl Iterator<Item = CastlingRights> {
        (0..16u8).map(CastlingRights)
    }

    // ---------- constants ----------

    #[test]
    fn flags_are_single_distinct_bits() {
        for (i, flag) in FLAGS.into_iter().enumerate() {
            assert_eq!(flag.0.count_ones(), 1, "{flag:?}");
            for other in &FLAGS[i + 1..] {
                assert_eq!(flag.0 & other.0, 0, "{flag:?} overlaps {other:?}");
            }
        }
    }

    #[test]
    fn all_is_the_union_of_the_four_flags() {
        let union = FLAGS
            .into_iter()
            .fold(CastlingRights::NONE, CastlingRights::union);
        assert_eq!(union, CastlingRights::ALL);
    }

    #[test]
    fn default_is_none() {
        assert_eq!(CastlingRights::default(), CastlingRights::NONE);
    }

    // ---------- has / is_empty ----------

    #[test]
    fn has_single_flags() {
        for flag in FLAGS {
            assert!(CastlingRights::ALL.has(flag));
            assert!(!CastlingRights::NONE.has(flag));
            assert!(flag.has(flag));
        }
        assert!(!CastlingRights::WHITE_KINGSIDE.has(CastlingRights::BLACK_KINGSIDE));
    }

    #[test]
    fn has_with_several_flags_needs_all_of_them() {
        let white = CastlingRights::WHITE_KINGSIDE | CastlingRights::WHITE_QUEENSIDE;
        assert!(CastlingRights::ALL.has(white));
        assert!(white.has(white));
        assert!(!CastlingRights::WHITE_KINGSIDE.has(white));
        assert!(!(CastlingRights::WHITE_KINGSIDE | CastlingRights::BLACK_KINGSIDE).has(white));
    }

    #[test]
    fn has_none_is_always_true() {
        // vacuous truth: every value contains "no rights"
        for rights in every_value() {
            assert!(rights.has(CastlingRights::NONE), "{rights:?}");
        }
    }

    #[test]
    fn is_empty_only_for_none() {
        for rights in every_value() {
            assert_eq!(
                rights.is_empty(),
                rights == CastlingRights::NONE,
                "{rights:?}"
            );
        }
    }

    // ---------- remove ----------

    #[test]
    fn remove_clears_only_the_given_flags() {
        let mut rights = CastlingRights::ALL;
        rights.remove(CastlingRights::WHITE_KINGSIDE);
        assert!(!rights.has(CastlingRights::WHITE_KINGSIDE));
        assert!(rights.has(CastlingRights::WHITE_QUEENSIDE));
        assert!(rights.has(CastlingRights::BLACK_KINGSIDE | CastlingRights::BLACK_QUEENSIDE));
    }

    #[test]
    fn remove_twice_does_not_add_the_right_back() {
        // guards against implementing remove with XOR
        let mut rights = CastlingRights::ALL;
        rights.remove(CastlingRights::BLACK_QUEENSIDE);
        rights.remove(CastlingRights::BLACK_QUEENSIDE);
        assert!(!rights.has(CastlingRights::BLACK_QUEENSIDE));

        let mut none = CastlingRights::NONE;
        none.remove(CastlingRights::ALL);
        assert_eq!(none, CastlingRights::NONE);
    }

    #[test]
    fn remove_several_flags_at_once() {
        let mut rights = CastlingRights::ALL;
        rights.remove(
            CastlingRights::kingside(Color::White) | CastlingRights::queenside(Color::White),
        );
        assert_eq!(
            rights,
            CastlingRights::BLACK_KINGSIDE | CastlingRights::BLACK_QUEENSIDE
        );
    }

    #[test]
    fn remove_never_sets_bits_above_the_four_flags() {
        for rights in every_value() {
            for removed in every_value() {
                let mut r = rights;
                r.remove(removed);
                assert!(r.index() < 16, "{rights:?} - {removed:?}");
                assert_eq!(r.0, rights.0 & !removed.0);
            }
        }
    }

    // ---------- index ----------

    #[test]
    fn index_covers_0_to_15_once() {
        let mut seen = [false; 16];
        for rights in every_value() {
            let i = rights.index();
            assert!(!seen[i], "duplicate index {i}");
            seen[i] = true;
        }
        assert!(seen.iter().all(|&s| s));
        assert_eq!(CastlingRights::NONE.index(), 0);
        assert_eq!(CastlingRights::ALL.index(), 15);
    }

    // ---------- kingside / queenside ----------

    #[test]
    fn kingside_and_queenside_pick_the_right_flag() {
        assert_eq!(
            CastlingRights::kingside(Color::White),
            CastlingRights::WHITE_KINGSIDE
        );
        assert_eq!(
            CastlingRights::kingside(Color::Black),
            CastlingRights::BLACK_KINGSIDE
        );
        assert_eq!(
            CastlingRights::queenside(Color::White),
            CastlingRights::WHITE_QUEENSIDE
        );
        assert_eq!(
            CastlingRights::queenside(Color::Black),
            CastlingRights::BLACK_QUEENSIDE
        );
    }

    #[test]
    fn both_sides_of_both_colors_make_all() {
        let mut rights = CastlingRights::NONE;
        for color in Color::ALL {
            rights |= CastlingRights::kingside(color);
            rights |= CastlingRights::queenside(color);
        }
        assert_eq!(rights, CastlingRights::ALL);
    }

    // ---------- union / BitOr / BitOrAssign ----------

    #[test]
    fn union_matches_bitor_for_every_pair() {
        for a in every_value() {
            for b in every_value() {
                assert_eq!(a.union(b), a | b);
                assert_eq!(a | b, b | a, "not commutative");
                assert_eq!((a | b).0, a.0 | b.0);
            }
        }
    }

    #[test]
    fn bitor_assign_adds_flags() {
        let mut rights = CastlingRights::NONE;
        rights |= CastlingRights::BLACK_KINGSIDE;
        assert_eq!(rights, CastlingRights::BLACK_KINGSIDE);
        rights |= CastlingRights::BLACK_KINGSIDE;
        assert_eq!(rights, CastlingRights::BLACK_KINGSIDE);
        rights |= CastlingRights::WHITE_QUEENSIDE;
        assert!(rights.has(CastlingRights::BLACK_KINGSIDE | CastlingRights::WHITE_QUEENSIDE));
    }

    #[test]
    fn union_with_none_and_all() {
        for rights in every_value() {
            assert_eq!(rights | CastlingRights::NONE, rights);
            assert_eq!(rights | CastlingRights::ALL, CastlingRights::ALL);
        }
    }

    // ---------- const usability ----------

    #[test]
    fn castling_rights_work_in_const_context() {
        const WHITE: CastlingRights =
            CastlingRights::WHITE_KINGSIDE.union(CastlingRights::WHITE_QUEENSIDE);
        const HAS: bool = WHITE.has(CastlingRights::WHITE_KINGSIDE);
        const EMPTY: bool = CastlingRights::NONE.is_empty();
        const INDEX: usize = CastlingRights::ALL.index();
        const BLACK_KING: CastlingRights = CastlingRights::kingside(Color::Black);
        const REMOVED: CastlingRights = {
            let mut r = CastlingRights::ALL;
            r.remove(CastlingRights::WHITE_KINGSIDE);
            r
        };
        assert_eq!(WHITE.0, 0b0011);
        assert_eq!([HAS, EMPTY], [true, true]);
        assert_eq!(INDEX, 15);
        assert_eq!(BLACK_KING, CastlingRights::BLACK_KINGSIDE);
        assert_eq!(REMOVED.0, 0b1110);
    }

    // ---------- after_move ----------

    const WHITE_BOTH: CastlingRights =
        CastlingRights::WHITE_KINGSIDE.union(CastlingRights::WHITE_QUEENSIDE);
    const BLACK_BOTH: CastlingRights =
        CastlingRights::BLACK_KINGSIDE.union(CastlingRights::BLACK_QUEENSIDE);

    fn without(rights: CastlingRights, removed: CastlingRights) -> CastlingRights {
        let mut r = rights;
        r.remove(removed);
        r
    }

    #[test]
    fn king_moves_clear_both_rights_of_that_color() {
        let all = CastlingRights::ALL;
        assert_eq!(all.after_move(Square::E1, Square::F1), BLACK_BOTH);
        assert_eq!(all.after_move(Square::E1, Square::G1), BLACK_BOTH); // castling
        assert_eq!(all.after_move(Square::E8, Square::D8), WHITE_BOTH);
        assert_eq!(all.after_move(Square::E8, Square::C8), WHITE_BOTH); // castling
    }

    #[test]
    fn rook_moves_clear_only_their_side() {
        let all = CastlingRights::ALL;
        assert_eq!(
            all.after_move(Square::H1, Square::H5),
            without(all, CastlingRights::WHITE_KINGSIDE)
        );
        assert_eq!(
            all.after_move(Square::A1, Square::A4),
            without(all, CastlingRights::WHITE_QUEENSIDE)
        );
        assert_eq!(
            all.after_move(Square::H8, Square::G8),
            without(all, CastlingRights::BLACK_KINGSIDE)
        );
        assert_eq!(
            all.after_move(Square::A8, Square::B8),
            without(all, CastlingRights::BLACK_QUEENSIDE)
        );
    }

    #[test]
    fn capturing_a_rook_on_its_home_square_clears_that_right() {
        let all = CastlingRights::ALL;
        // e.g. a bishop from b7 takes on a8, a knight from f2 takes on h1
        assert_eq!(
            all.after_move(Square::B7, Square::A8),
            without(all, CastlingRights::BLACK_QUEENSIDE)
        );
        assert_eq!(
            all.after_move(Square::G3, Square::H1),
            without(all, CastlingRights::WHITE_KINGSIDE)
        );
        assert_eq!(
            all.after_move(Square::C3, Square::A1),
            without(all, CastlingRights::WHITE_QUEENSIDE)
        );
        assert_eq!(
            all.after_move(Square::F6, Square::H8),
            without(all, CastlingRights::BLACK_KINGSIDE)
        );
    }

    #[test]
    fn rook_takes_rook_clears_both_sides() {
        // white rook a1 takes black rook a8
        assert_eq!(
            CastlingRights::ALL.after_move(Square::A1, Square::A8),
            CastlingRights::WHITE_KINGSIDE | CastlingRights::BLACK_KINGSIDE
        );
    }

    #[test]
    fn ordinary_moves_change_nothing() {
        let all = CastlingRights::ALL;
        assert_eq!(all.after_move(Square::G1, Square::F3), all);
        assert_eq!(all.after_move(Square::E2, Square::E4), all);
        assert_eq!(all.after_move(Square::D1, Square::H5), all);
        assert_eq!(all.after_move(Square::B1, Square::C3), all);
    }

    #[test]
    fn only_the_six_home_squares_affect_rights() {
        let special = [
            Square::A1,
            Square::E1,
            Square::H1,
            Square::A8,
            Square::E8,
            Square::H8,
        ];
        for square in Square::ALL {
            let changes = CastlingRights::ALL.after_move(square, square) != CastlingRights::ALL;
            assert_eq!(changes, special.contains(&square), "{square}");
        }
    }

    #[test]
    fn after_move_never_adds_rights() {
        for rights in every_value() {
            for from in Square::ALL {
                for to in [
                    Square::A1,
                    Square::E1,
                    Square::H1,
                    Square::A8,
                    Square::E8,
                    Square::H8,
                    Square::D4,
                ] {
                    let after = rights.after_move(from, to);
                    assert!(rights.has(after), "{rights:?} {from}-{to} gave {after:?}");
                    assert!(after.index() < 16);
                }
            }
        }
        assert_eq!(
            CastlingRights::NONE.after_move(Square::E1, Square::G1),
            CastlingRights::NONE
        );
    }

    #[test]
    fn rights_already_lost_stay_lost() {
        let only_black = BLACK_BOTH;
        assert_eq!(only_black.after_move(Square::E1, Square::E2), only_black);
        assert_eq!(
            only_black.after_move(Square::H8, Square::H7),
            CastlingRights::BLACK_QUEENSIDE
        );
    }

    // ---------- Display ----------

    #[test]
    fn display_examples() {
        assert_eq!(CastlingRights::ALL.to_string(), "KQkq");
        assert_eq!(CastlingRights::NONE.to_string(), "-");
        assert_eq!(CastlingRights::WHITE_KINGSIDE.to_string(), "K");
        assert_eq!(CastlingRights::WHITE_QUEENSIDE.to_string(), "Q");
        assert_eq!(CastlingRights::BLACK_KINGSIDE.to_string(), "k");
        assert_eq!(CastlingRights::BLACK_QUEENSIDE.to_string(), "q");
        assert_eq!(
            (CastlingRights::WHITE_KINGSIDE | CastlingRights::BLACK_QUEENSIDE).to_string(),
            "Kq"
        );
        assert_eq!(BLACK_BOTH.to_string(), "kq");
    }

    #[test]
    fn display_always_uses_kqkq_order() {
        let rights = CastlingRights::BLACK_QUEENSIDE
            | CastlingRights::WHITE_KINGSIDE
            | CastlingRights::BLACK_KINGSIDE;
        assert_eq!(rights.to_string(), "Kkq");
    }

    // ---------- FromStr ----------

    #[test]
    fn parse_examples() {
        assert_eq!("KQkq".parse(), Ok(CastlingRights::ALL));
        assert_eq!("-".parse(), Ok(CastlingRights::NONE));
        assert_eq!("K".parse(), Ok(CastlingRights::WHITE_KINGSIDE));
        assert_eq!("q".parse(), Ok(CastlingRights::BLACK_QUEENSIDE));
        assert_eq!(
            "Kq".parse(),
            Ok(CastlingRights::WHITE_KINGSIDE | CastlingRights::BLACK_QUEENSIDE)
        );
    }

    #[test]
    fn parse_accepts_any_letter_order() {
        assert_eq!("qkQK".parse(), Ok(CastlingRights::ALL));
        assert_eq!(
            "kK".parse(),
            Ok(CastlingRights::WHITE_KINGSIDE | CastlingRights::BLACK_KINGSIDE)
        );
        assert_eq!(
            "qkQK".parse::<CastlingRights>().unwrap().to_string(),
            "KQkq"
        );
    }

    #[test]
    fn display_parse_round_trip_all_values() {
        for rights in every_value() {
            assert_eq!(rights.to_string().parse(), Ok(rights), "{rights:?}");
        }
    }

    #[test]
    fn parse_rejects_invalid_input() {
        let bad = [
            "", // empty
            "KK", "kqq", "KQkqK", // duplicate letter
            "-K", "K-", "--", // dash mixed with letters
            "x", "KQkx", "1", // unknown character
            "HAha", "A", // Shredder-FEN (Chess960) not supported
            " KQkq", "KQkq ", "K Q",  // whitespace is not trimmed
            "KQKQ", // wrong case for black
        ];
        for input in bad {
            assert!(
                input.parse::<CastlingRights>().is_err(),
                "accepted {input:?}"
            );
        }
    }

    #[test]
    fn parse_error_message_names_the_input() {
        let message = "KK".parse::<CastlingRights>().unwrap_err().to_string();
        assert!(message.contains("\"KK\""), "message was {message:?}");
    }

    #[test]
    fn parse_error_is_a_std_error() {
        let boxed: Box<dyn std::error::Error> =
            Box::new("x".parse::<CastlingRights>().unwrap_err());
        assert!(boxed.to_string().contains("\"x\""));
    }

    #[test]
    fn after_move_works_in_const_context() {
        const AFTER: CastlingRights = CastlingRights::ALL.after_move(Square::E1, Square::G1);
        assert_eq!(AFTER, BLACK_BOTH);
    }
}
