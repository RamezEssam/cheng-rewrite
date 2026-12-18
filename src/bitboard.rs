use std::fmt;
use std::iter::FusedIterator;
use std::ops::{
    BitAnd, BitAndAssign, BitOr, BitOrAssign, BitXor, BitXorAssign, Not, Shl, ShlAssign, Shr,
    ShrAssign,
};

use crate::types::{File, Rank, Square};

/// A set of squares, one bit per square (bit 0 = a1, bit 63 = h8).
#[derive(Copy, Clone, PartialEq, Eq, Default)]
pub struct Bitboard(u64);

impl Bitboard {
    /// No squares.
    pub const EMPTY: Self = Self(0);

    #[must_use]
    pub(crate) const fn raw(self) -> u64 {
        self.0
    }

    /// Whether `square` is in the set.
    #[must_use]
    pub const fn contains(self, square: Square) -> bool {
        self.0 & (1 << square.index()) != 0
    }

    /// Adds `square`. Does nothing if it is already in the set.
    pub const fn set(&mut self, square: Square) {
        self.0 |= 1 << square.index();
    }

    /// Removes `square`. Does nothing if it is not in the set.
    pub const fn clear(&mut self, square: Square) {
        self.0 &= !(1 << square.index());
    }

    /// Number of squares in the set.
    #[must_use]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// The lowest square in the set (a1 first, h8 last), or `None` if it is empty.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "trailing_zeros is at most 64"
    )]
    pub const fn lsb(self) -> Option<Square> {
        // An empty board has 64 trailing zeros, which `from_index` rejects.
        Square::from_index(self.0.trailing_zeros() as u8)
    }

    /// Whether the set has no squares.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// File and rank masks.
impl Bitboard {
    /// All eight squares of `file`.
    #[must_use]
    pub const fn from_file(file: File) -> Self {
        Self(0x0101_0101_0101_0101 << file.index())
    }

    /// All eight squares of `rank`.
    #[must_use]
    pub const fn from_rank(rank: Rank) -> Self {
        Self(0xFF << (8 * rank.index()))
    }
}

/// One-step shifts, named from White's side (north is towards rank 8).
/// Squares that would leave the board are dropped, never wrapped around.
impl Bitboard {
    const NOT_FILE_A: Self = Self::from_file(File::A).complement();
    const NOT_FILE_H: Self = Self::from_file(File::H).complement();

    #[must_use]
    pub const fn north(self) -> Self {
        self.shift_left(8)
    }

    #[must_use]
    pub const fn south(self) -> Self {
        self.shift_right(8)
    }

    #[must_use]
    pub const fn east(self) -> Self {
        self.intersection(Self::NOT_FILE_H).shift_left(1)
    }

    #[must_use]
    pub const fn west(self) -> Self {
        self.intersection(Self::NOT_FILE_A).shift_right(1)
    }

    #[must_use]
    pub const fn north_east(self) -> Self {
        self.north().east()
    }

    #[must_use]
    pub const fn north_west(self) -> Self {
        self.north().west()
    }

    #[must_use]
    pub const fn south_east(self) -> Self {
        self.south().east()
    }

    #[must_use]
    pub const fn south_west(self) -> Self {
        self.south().west()
    }
}

// Trait methods can't be `const` on stable Rust, so the logic lives in these
// `const fn`s and the operator traits below call them.
impl Bitboard {
    /// Squares in both sets. `const` form of `a & b`.
    #[must_use]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Squares in either set. `const` form of `a | b`.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Squares in exactly one of the sets. `const` form of `a ^ b`.
    #[must_use]
    pub const fn symmetric_difference(self, other: Self) -> Self {
        Self(self.0 ^ other.0)
    }

    /// Squares not in the set. `const` form of `!a`.
    #[must_use]
    pub const fn complement(self) -> Self {
        Self(!self.0)
    }

    /// Raw shift towards h8. `const` form of `a << n`.
    ///
    /// Does not stop at the board edge: h1 shifted by 1 lands on a2.
    /// As with `u64`, `n` must be less than 64.
    #[must_use]
    pub const fn shift_left(self, n: u32) -> Self {
        Self(self.0 << n)
    }

    /// Raw shift towards a1. `const` form of `a >> n`.
    ///
    /// Does not stop at the board edge: a2 shifted by 1 lands on h1.
    /// As with `u64`, `n` must be less than 64.
    #[must_use]
    pub const fn shift_right(self, n: u32) -> Self {
        Self(self.0 >> n)
    }

    /// Every subset of this set, from the empty set up to the full set.
    #[must_use]
    pub const fn subsets(self) -> Subsets {
        Subsets {
            mask: self,
            next: Some(Self::EMPTY),
        }
    }
}

impl BitAnd for Bitboard {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self {
        self.intersection(rhs)
    }
}

impl BitAndAssign for Bitboard {
    fn bitand_assign(&mut self, rhs: Self) {
        *self = *self & rhs;
    }
}

impl BitOr for Bitboard {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl BitOrAssign for Bitboard {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = *self | rhs;
    }
}

impl BitXor for Bitboard {
    type Output = Self;

    fn bitxor(self, rhs: Self) -> Self {
        self.symmetric_difference(rhs)
    }
}

impl BitXorAssign for Bitboard {
    fn bitxor_assign(&mut self, rhs: Self) {
        *self = *self ^ rhs;
    }
}

impl Not for Bitboard {
    type Output = Self;

    fn not(self) -> Self {
        self.complement()
    }
}

impl Shl<u32> for Bitboard {
    type Output = Self;

    fn shl(self, n: u32) -> Self {
        self.shift_left(n)
    }
}

impl ShlAssign<u32> for Bitboard {
    fn shl_assign(&mut self, n: u32) {
        *self = *self << n;
    }
}

impl Shr<u32> for Bitboard {
    type Output = Self;

    fn shr(self, n: u32) -> Self {
        self.shift_right(n)
    }
}

impl ShrAssign<u32> for Bitboard {
    fn shr_assign(&mut self, n: u32) {
        *self = *self >> n;
    }
}

/// Iterator over the squares of a [`Bitboard`], from a1 up to h8.
#[derive(Debug, Clone)]
pub struct Squares(Bitboard);

impl Iterator for Squares {
    type Item = Square;

    fn next(&mut self) -> Option<Square> {
        let square = self.0.lsb()?;
        self.0.clear(square);
        Some(square)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.0.count() as usize;
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for Squares {}
impl FusedIterator for Squares {}

impl IntoIterator for Bitboard {
    type Item = Square;
    type IntoIter = Squares;

    fn into_iter(self) -> Squares {
        Squares(self)
    }
}

impl fmt::Debug for Bitboard {
    /// Prints an 8x8 grid from White's side, `1` for squares in the set.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Bitboard({:#018x})", self.0)?;
        for rank in Rank::ALL.into_iter().rev() {
            write!(f, "{} ", rank.to_char())?;
            for file in File::ALL {
                let bit = if self.contains(Square::new(file, rank)) {
                    '1'
                } else {
                    '.'
                };
                write!(f, " {bit}")?;
            }
            writeln!(f)?;
        }
        write!(f, "   a b c d e f g h")
    }
}

/// Iterator over the subsets of a [`Bitboard`]. See [`Bitboard::subsets`].
#[derive(Debug, Clone)]
pub struct Subsets {
    mask: Bitboard,
    next: Option<Bitboard>,
}

impl Iterator for Subsets {
    type Item = Bitboard;

    fn next(&mut self) -> Option<Bitboard> {
        let current = self.next?;
        let following = Bitboard(current.0.wrapping_sub(self.mask.0) & self.mask.0);
        // Wrapping back to the empty set means every subset has been seen.
        self.next = (!following.is_empty()).then_some(following);
        Some(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLES: [u64; 6] = [
        0,
        u64::MAX,
        1,
        1 << 63,
        0x00FF_0000_0000_FF00,
        0x0123_4567_89AB_CDEF,
    ];

    #[test]
    fn binary_operators_match_u64() {
        for a in SAMPLES {
            for b in SAMPLES {
                assert_eq!((Bitboard(a) & Bitboard(b)).0, a & b);
                assert_eq!((Bitboard(a) | Bitboard(b)).0, a | b);
                assert_eq!((Bitboard(a) ^ Bitboard(b)).0, a ^ b);
            }
        }
    }

    #[test]
    fn not_matches_u64() {
        for a in SAMPLES {
            assert_eq!((!Bitboard(a)).0, !a);
        }
    }

    #[test]
    fn shifts_match_u64_for_every_distance() {
        for a in SAMPLES {
            for n in 0..64 {
                assert_eq!((Bitboard(a) << n).0, a << n, "{a:#x} << {n}");
                assert_eq!((Bitboard(a) >> n).0, a >> n, "{a:#x} >> {n}");
            }
        }
    }

    #[test]
    fn assign_forms_match_u64() {
        for a in SAMPLES {
            for b in SAMPLES {
                let mut bb = Bitboard(a);
                bb &= Bitboard(b);
                assert_eq!(bb.0, a & b);

                let mut bb = Bitboard(a);
                bb |= Bitboard(b);
                assert_eq!(bb.0, a | b);

                let mut bb = Bitboard(a);
                bb ^= Bitboard(b);
                assert_eq!(bb.0, a ^ b);
            }

            let mut bb = Bitboard(a);
            bb <<= 9;
            assert_eq!(bb.0, a << 9);

            let mut bb = Bitboard(a);
            bb >>= 7;
            assert_eq!(bb.0, a >> 7);
        }
    }

    #[test]
    fn const_forms_work_in_const_context() {
        const A: Bitboard = Bitboard(0b1100);
        const B: Bitboard = Bitboard(0b1010);
        const AND: Bitboard = A.intersection(B);
        const OR: Bitboard = A.union(B);
        const XOR: Bitboard = A.symmetric_difference(B);
        const NOT: Bitboard = A.complement();
        const LEFT: Bitboard = A.shift_left(8);
        const RIGHT: Bitboard = A.shift_right(2);
        assert_eq!(AND.0, 0b1000);
        assert_eq!(OR.0, 0b1110);
        assert_eq!(XOR.0, 0b0110);
        assert_eq!(NOT.0, !0b1100);
        assert_eq!(LEFT.0, 0b1100 << 8);
        assert_eq!(RIGHT.0, 0b11);
    }

    // ---------- square methods ----------

    #[test]
    fn set_contains_clear_for_every_square() {
        for square in Square::ALL {
            let mut bb = Bitboard::default();
            bb.set(square);
            assert_eq!(bb, Bitboard(1 << square.index()));
            for other in Square::ALL {
                assert_eq!(bb.contains(other), other == square, "{square} / {other}");
            }
            bb.clear(square);
            assert!(bb.is_empty());
        }
    }

    #[test]
    fn set_and_clear_leave_other_squares_alone() {
        let mut bb = Bitboard::default();
        bb.set(Square::A1);
        bb.set(Square::H8);
        bb.clear(Square::A1);
        assert!(!bb.contains(Square::A1));
        assert!(bb.contains(Square::H8));
    }

    #[test]
    fn set_and_clear_twice_change_nothing() {
        // guards against implementing either with XOR
        let mut bb = Bitboard::default();
        bb.set(Square::E4);
        bb.set(Square::E4);
        assert!(bb.contains(Square::E4));
        bb.clear(Square::E4);
        bb.clear(Square::E4);
        assert!(!bb.contains(Square::E4));
    }

    #[test]
    fn count_examples() {
        assert_eq!(Bitboard(0).count(), 0);
        assert_eq!(Bitboard(u64::MAX).count(), 64);
        assert_eq!(Bitboard(0xFF00).count(), 8);
    }

    #[test]
    fn lsb_is_none_only_when_empty() {
        assert_eq!(Bitboard(0).lsb(), None);
        for square in Square::ALL {
            assert_eq!(Bitboard(1 << square.index()).lsb(), Some(square));
        }
    }

    #[test]
    fn lsb_picks_the_lowest_square() {
        // every square from `square` up to h8
        for square in Square::ALL {
            let bb = Bitboard(u64::MAX << square.index());
            assert_eq!(bb.lsb(), Some(square));
        }
    }

    #[test]
    fn is_empty_matches_zero() {
        for a in SAMPLES {
            assert_eq!(Bitboard(a).is_empty(), a == 0);
        }
    }

    #[test]
    fn square_methods_work_in_const_context() {
        const BB: Bitboard = {
            let mut bb = Bitboard(0);
            bb.set(Square::E4);
            bb.set(Square::D5);
            bb.clear(Square::E4);
            bb
        };
        const LSB: Option<Square> = BB.lsb();
        const COUNT: u32 = BB.count();
        assert_eq!(LSB, Some(Square::D5));
        assert_eq!(COUNT, 1);
    }

    // ---------- Debug ----------

    #[test]
    fn debug_prints_a_grid_with_rank_8_on_top() {
        // asymmetric on purpose, so a flipped or mirrored grid fails
        let mut bb = Bitboard::default();
        bb.set(Square::A1);
        bb.set(Square::B1);
        bb.set(Square::E4);
        bb.set(Square::H8);
        let expected = "\
Bitboard(0x8000000010000003)
8  . . . . . . . 1
7  . . . . . . . .
6  . . . . . . . .
5  . . . . . . . .
4  . . . . 1 . . .
3  . . . . . . . .
2  . . . . . . . .
1  1 1 . . . . . .
   a b c d e f g h";
        assert_eq!(format!("{bb:?}"), expected);
    }

    // ---------- file and rank masks ----------

    #[test]
    fn masks_contain_exactly_their_file_or_rank() {
        for square in Square::ALL {
            for file in File::ALL {
                let expected = square.file() == file;
                assert_eq!(Bitboard::from_file(file).contains(square), expected);
            }
            for rank in Rank::ALL {
                let expected = square.rank() == rank;
                assert_eq!(Bitboard::from_rank(rank).contains(square), expected);
            }
        }
    }

    // ---------- masked shifts ----------

    type Shift = fn(Bitboard) -> Bitboard;

    /// Each shift with its (file, rank) step.
    const SHIFTS: [(Shift, i8, i8); 8] = [
        (Bitboard::north, 0, 1),
        (Bitboard::south, 0, -1),
        (Bitboard::east, 1, 0),
        (Bitboard::west, -1, 0),
        (Bitboard::north_east, 1, 1),
        (Bitboard::north_west, -1, 1),
        (Bitboard::south_east, 1, -1),
        (Bitboard::south_west, -1, -1),
    ];

    #[test]
    fn shifts_match_square_offset() {
        // `offset` returns None off the board, so this also covers wraparound
        for (shift, df, dr) in SHIFTS {
            for square in Square::ALL {
                let mut start = Bitboard::default();
                start.set(square);
                let mut expected = Bitboard::default();
                if let Some(target) = square.offset(df, dr) {
                    expected.set(target);
                }
                assert_eq!(shift(start), expected, "{square} by ({df}, {dr})");
            }
        }
    }

    #[test]
    fn shifts_move_every_square_of_a_set() {
        for (shift, df, dr) in SHIFTS {
            for a in SAMPLES {
                let mut expected = Bitboard::default();
                for target in Bitboard(a).into_iter().filter_map(|s| s.offset(df, dr)) {
                    expected.set(target);
                }
                assert_eq!(shift(Bitboard(a)), expected, "{a:#x} by ({df}, {dr})");
            }
        }
    }

    #[test]
    fn masks_and_shifts_work_in_const_context() {
        const RANK_3: Bitboard = Bitboard::from_rank(Rank::R2).north();
        const FILE_D: Bitboard = Bitboard::from_file(File::E).west();
        assert_eq!(RANK_3, Bitboard::from_rank(Rank::R3));
        assert_eq!(FILE_D, Bitboard::from_file(File::D));
    }

    // ---------- iterator ----------

    #[test]
    fn iterates_from_lowest_to_highest_square() {
        let mut bb = Bitboard::default();
        for square in [Square::H8, Square::A1, Square::E4, Square::D4] {
            bb.set(square);
        }
        let squares: Vec<Square> = bb.into_iter().collect();
        assert_eq!(squares, [Square::A1, Square::D4, Square::E4, Square::H8]);
    }

    #[test]
    fn iterates_empty_and_full_boards() {
        assert_eq!(Bitboard(0).into_iter().next(), None);
        assert!(Bitboard(u64::MAX).into_iter().eq(Square::ALL));
    }

    #[test]
    fn iterating_leaves_the_original_unchanged() {
        let bb = Bitboard::from_file(File::C);
        let mut visited = Bitboard::default();
        for square in bb {
            visited.set(square);
        }
        assert_eq!(visited, bb);
        assert_eq!(bb.count(), 8);
    }

    #[test]
    fn iterator_len_counts_down() {
        let mut squares = Bitboard::from_rank(Rank::R1).into_iter();
        for remaining in (0..8).rev() {
            assert!(squares.next().is_some());
            assert_eq!(squares.len(), remaining);
        }
        assert_eq!(squares.next(), None);
        assert_eq!(squares.next(), None);
    }

    // ---------- subsets ----------

    #[test]
    fn subsets_of_a_small_mask_in_order() {
        let subsets: Vec<u64> = Bitboard(0b101).subsets().map(|bb| bb.0).collect();
        assert_eq!(subsets, [0b000, 0b001, 0b100, 0b101]);
    }

    #[test]
    fn subsets_of_the_empty_set() {
        let mut subsets = Bitboard::EMPTY.subsets();
        assert_eq!(subsets.next(), Some(Bitboard::EMPTY));
        assert_eq!(subsets.next(), None);
        assert_eq!(subsets.next(), None);
    }

    #[test]
    fn subsets_are_complete() {
        // 2^n results that are all inside the mask and all different
        // must be every subset there is
        let masks = [
            Bitboard(1 << 63),               // only the highest bit
            Bitboard(1 | 1 << 63),           // both ends
            Bitboard(0x8100_0000_0000_0081), // corners
            Bitboard::from_file(File::A),    // gaps between all bits
            Bitboard::from_rank(Rank::R8),   // no gaps
            Bitboard(0x0001_0101_0101_017E), // rook mask of a1, 12 squares
        ];
        for mask in masks {
            let mut count = 0;
            let mut previous = None;
            for subset in mask.subsets() {
                assert_eq!(subset & mask, subset, "outside the mask");
                assert!(previous < Some(subset.0), "not increasing");
                previous = Some(subset.0);
                count += 1;
            }
            assert_eq!(count, 1 << mask.count(), "{mask:?}");
            assert_eq!(previous, Some(mask.0), "the full set comes last");
        }
    }

    #[test]
    fn subsets_of_a_full_board_do_not_overflow() {
        let first: Vec<u64> = (!Bitboard::EMPTY)
            .subsets()
            .take(4)
            .map(|bb| bb.0)
            .collect();
        assert_eq!(first, [0, 1, 2, 3]);
    }
}
