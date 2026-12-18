use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum File {
    A = 0,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Rank {
    R1 = 0,
    R2,
    R3,
    R4,
    R5,
    R6,
    R7,
    R8,
}

impl File {
    pub const ALL: [Self; 8] = [
        Self::A,
        Self::B,
        Self::C,
        Self::D,
        Self::E,
        Self::F,
        Self::G,
        Self::H,
    ];
    pub const COUNT: usize = Self::ALL.len();

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn from_char(c: char) -> Option<Self> {
        match c {
            'a'..='h' => Some(Self::ALL[(c as u8 - b'a') as usize]),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_char(self) -> char {
        (b'a' + self as u8) as char
    }

    #[must_use]
    pub const fn offset(self, df: i8) -> Option<Self> {
        match (self as u8).checked_add_signed(df) {
            Some(t) if t < 8 => Some(Self::ALL[t as usize]),
            _ => None,
        }
    }
}

impl Rank {
    pub const ALL: [Self; 8] = [
        Self::R1,
        Self::R2,
        Self::R3,
        Self::R4,
        Self::R5,
        Self::R6,
        Self::R7,
        Self::R8,
    ];
    pub const COUNT: usize = Self::ALL.len();

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn from_char(c: char) -> Option<Self> {
        match c {
            '1'..='8' => Some(Self::ALL[(c as u8 - b'1') as usize]),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_char(self) -> char {
        (b'1' + self as u8) as char
    }

    #[must_use]
    pub const fn offset(self, dr: i8) -> Option<Self> {
        match (self as u8).checked_add_signed(dr) {
            Some(t) if t < 8 => Some(Self::ALL[t as usize]),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Square(u8); // a1 = 0, b1 = 1, ..., h8 = 63

macro_rules! define_squares {
    // the list is empty: stop
    ($idx:expr;) => {};
    // define the first name with index $idx, then recurse on the rest with $idx + 1
    ($idx:expr; $name:ident $(, $rest:ident)*) => {
        pub const $name: Self = Self($idx);
        define_squares!($idx + 1; $($rest),*);
    };
}

impl Square {
    define_squares!(0;
        A1, B1, C1, D1, E1, F1, G1, H1,
        A2, B2, C2, D2, E2, F2, G2, H2,
        A3, B3, C3, D3, E3, F3, G3, H3,
        A4, B4, C4, D4, E4, F4, G4, H4,
        A5, B5, C5, D5, E5, F5, G5, H5,
        A6, B6, C6, D6, E6, F6, G6, H6,
        A7, B7, C7, D7, E7, F7, G7, H7,
        A8, B8, C8, D8, E8, F8, G8, H8
    );

    pub const ALL: [Self; 64] = {
        let mut all = [Self(0); 64];
        let mut i: u8 = 0;
        while i < 64 {
            all[i as usize] = Self(i);
            i += 1;
        }
        all
    };

    #[must_use]
    pub const fn new(file: File, rank: Rank) -> Self {
        Self(rank as u8 * 8 + file as u8)
    }

    #[must_use]
    pub const fn from_index(i: u8) -> Option<Self> {
        if i < 64 { Some(Self(i)) } else { None }
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    #[must_use]
    pub const fn raw(self) -> u8 {
        self.0
    }

    #[must_use]
    pub const fn file(self) -> File {
        File::ALL[(self.0 & 7) as usize]
    }

    #[must_use]
    pub const fn rank(self) -> Rank {
        Rank::ALL[(self.0 >> 3) as usize]
    }

    #[must_use]
    pub const fn flip(self) -> Self {
        Self(self.0 ^ 0x38)
    }

    #[must_use]
    pub const fn offset(self, df: i8, dr: i8) -> Option<Self> {
        match (self.file().offset(df), self.rank().offset(dr)) {
            (Some(nf), Some(nr)) => Some(Self::new(nf, nr)),
            _ => None,
        }
    }
}

impl fmt::Display for Square {
    /// Prints the square in algebraic form, e.g. `e4`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.file().to_char(), self.rank().to_char())
    }
}

/// Error returned when a string is not a valid square such as `e4`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseSquareError {
    input: String,
}

impl fmt::Display for ParseSquareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid square {:?}: expected a file a-h followed by a rank 1-8",
            self.input
        )
    }
}

impl std::error::Error for ParseSquareError {}

impl FromStr for Square {
    type Err = ParseSquareError;

    /// Parses exactly two characters: a lowercase file then a rank, e.g. `"e4"`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let error = || ParseSquareError {
            input: s.to_owned(),
        };

        let mut chars = s.chars();
        let (Some(file), Some(rank), None) = (chars.next(), chars.next(), chars.next()) else {
            return Err(error());
        };

        match (File::from_char(file), Rank::from_char(rank)) {
            (Some(file), Some(rank)) => Ok(Self::new(file, rank)),
            _ => Err(error()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---------- File ----------

    #[test]
    fn file_index_matches_all_order() {
        for (i, file) in File::ALL.into_iter().enumerate() {
            assert_eq!(file.index(), i);
        }
        assert_eq!(File::COUNT, 8);
    }

    #[test]
    fn file_to_char_gives_a_through_h() {
        let chars: String = File::ALL.iter().map(|f| f.to_char()).collect();
        assert_eq!(chars, "abcdefgh");
    }

    #[test]
    fn file_from_char_maps_each_letter() {
        for (i, c) in "abcdefgh".chars().enumerate() {
            assert_eq!(File::from_char(c), Some(File::ALL[i]), "for {c:?}");
        }
        assert_eq!(File::from_char('a'), Some(File::A));
        assert_eq!(File::from_char('c'), Some(File::C));
        assert_eq!(File::from_char('d'), Some(File::D));
        assert_eq!(File::from_char('h'), Some(File::H));
    }

    #[test]
    fn file_char_round_trip() {
        for file in File::ALL {
            assert_eq!(File::from_char(file.to_char()), Some(file));
        }
    }

    #[test]
    fn file_from_char_rejects_invalid() {
        // neighbours of the valid range, uppercase, digits, junk
        for c in ['`', 'i', 'A', 'H', 'z', '1', '8', ' ', '-', '\0', 'é'] {
            assert_eq!(File::from_char(c), None, "accepted {c:?}");
        }
    }

    // ---------- Rank ----------

    #[test]
    fn rank_index_matches_all_order() {
        for (i, rank) in Rank::ALL.into_iter().enumerate() {
            assert_eq!(rank.index(), i);
        }
        assert_eq!(Rank::COUNT, 8);
    }

    #[test]
    fn rank_to_char_gives_1_through_8() {
        let chars: String = Rank::ALL.iter().map(|r| r.to_char()).collect();
        assert_eq!(chars, "12345678");
    }

    #[test]
    fn rank_from_char_maps_each_digit() {
        for (i, c) in "12345678".chars().enumerate() {
            assert_eq!(Rank::from_char(c), Some(Rank::ALL[i]), "for {c:?}");
        }
        assert_eq!(Rank::from_char('1'), Some(Rank::R1));
        assert_eq!(Rank::from_char('8'), Some(Rank::R8));
    }

    #[test]
    fn rank_char_round_trip() {
        for rank in Rank::ALL {
            assert_eq!(Rank::from_char(rank.to_char()), Some(rank));
        }
    }

    #[test]
    fn rank_from_char_rejects_invalid() {
        // neighbours of the valid range, letters, junk
        for c in ['0', '9', 'a', 'h', 'R', ' ', '-', '\0', '٣'] {
            assert_eq!(Rank::from_char(c), None, "accepted {c:?}");
        }
    }

    // ---------- const usability ----------

    #[test]
    fn file_and_rank_work_in_const_context() {
        const E: Option<File> = File::from_char('e');
        const SEVEN: Option<Rank> = Rank::from_char('7');
        const G_CHAR: char = File::G.to_char();
        const R3_CHAR: char = Rank::R3.to_char();
        const H_INDEX: usize = File::H.index();
        assert_eq!(E, Some(File::E));
        assert_eq!(SEVEN, Some(Rank::R7));
        assert_eq!(G_CHAR, 'g');
        assert_eq!(R3_CHAR, '3');
        assert_eq!(H_INDEX, 7);
    }

    // ---------- File / Rank offset ----------

    #[test]
    fn file_offset_moves_within_board() {
        assert_eq!(File::A.offset(0), Some(File::A));
        assert_eq!(File::A.offset(7), Some(File::H));
        assert_eq!(File::H.offset(-7), Some(File::A));
        assert_eq!(File::D.offset(1), Some(File::E));
        assert_eq!(File::D.offset(-2), Some(File::B));
    }

    #[test]
    fn file_offset_rejects_off_board() {
        assert_eq!(File::A.offset(-1), None);
        assert_eq!(File::H.offset(1), None);
        assert_eq!(File::A.offset(8), None);
        assert_eq!(File::H.offset(-8), None);
    }

    #[test]
    fn rank_offset_moves_within_board() {
        assert_eq!(Rank::R1.offset(0), Some(Rank::R1));
        assert_eq!(Rank::R1.offset(7), Some(Rank::R8));
        assert_eq!(Rank::R8.offset(-7), Some(Rank::R1));
        assert_eq!(Rank::R2.offset(2), Some(Rank::R4));
    }

    #[test]
    fn rank_offset_rejects_off_board() {
        assert_eq!(Rank::R1.offset(-1), None);
        assert_eq!(Rank::R8.offset(1), None);
        assert_eq!(Rank::R1.offset(8), None);
        assert_eq!(Rank::R8.offset(-8), None);
    }

    #[test]
    fn offset_matches_brute_force_for_all_deltas() {
        // every value of every delta in -10..=10, checked against plain integer math
        for file in File::ALL {
            for d in -10i8..=10 {
                let t = i32::try_from(file.index()).unwrap() + i32::from(d);
                let expected = usize::try_from(t)
                    .ok()
                    .filter(|&t| t < 8)
                    .map(|t| File::ALL[t]);
                assert_eq!(file.offset(d), expected, "{file:?} + {d}");
            }
        }
        for rank in Rank::ALL {
            for d in -10i8..=10 {
                let t = i32::try_from(rank.index()).unwrap() + i32::from(d);
                let expected = usize::try_from(t)
                    .ok()
                    .filter(|&t| t < 8)
                    .map(|t| Rank::ALL[t]);
                assert_eq!(rank.offset(d), expected, "{rank:?} + {d}");
            }
        }
    }

    #[test]
    fn offset_does_not_panic_on_extreme_deltas() {
        // i8::MAX / i8::MIN must give None, not overflow
        for file in File::ALL {
            assert_eq!(file.offset(i8::MAX), None);
            assert_eq!(file.offset(i8::MIN), None);
        }
        for rank in Rank::ALL {
            assert_eq!(rank.offset(i8::MAX), None);
            assert_eq!(rank.offset(i8::MIN), None);
        }
    }

    // ---------- Square ----------

    #[test]
    fn square_layout_is_little_endian_rank_file() {
        for rank in Rank::ALL {
            for file in File::ALL {
                let square = Square::new(file, rank);
                assert_eq!(square.index(), rank.index() * 8 + file.index());
                assert_eq!(square.file(), file);
                assert_eq!(square.rank(), rank);
            }
        }
    }

    #[test]
    fn square_corner_indices() {
        assert_eq!(Square::A1.index(), 0);
        assert_eq!(Square::H1.index(), 7);
        assert_eq!(Square::A2.index(), 8);
        assert_eq!(Square::E4.index(), 28);
        assert_eq!(Square::A8.index(), 56);
        assert_eq!(Square::H8.index(), 63);
    }

    #[test]
    fn square_from_index_accepts_0_to_63() {
        for i in 0..64u8 {
            let square = Square::from_index(i).unwrap();
            assert_eq!(square.index(), usize::from(i));
        }
    }

    #[test]
    fn square_from_index_rejects_out_of_range() {
        for i in [64u8, 65, 100, 255] {
            assert_eq!(Square::from_index(i), None, "accepted {i}");
        }
    }

    #[test]
    fn square_from_index_agrees_with_new() {
        for i in 0..64u8 {
            let square = Square::from_index(i).unwrap();
            assert_eq!(Square::new(square.file(), square.rank()), square);
        }
    }

    #[test]
    fn square_flip_mirrors_rank_and_keeps_file() {
        assert_eq!(Square::E2.flip(), Square::E7);
        assert_eq!(Square::A1.flip(), Square::A8);
        assert_eq!(Square::H8.flip(), Square::H1);
        assert_eq!(Square::D4.flip(), Square::D5);
        for i in 0..64u8 {
            let square = Square::from_index(i).unwrap();
            let flipped = square.flip();
            assert_eq!(flipped.file(), square.file());
            assert_eq!(flipped.rank().index(), 7 - square.rank().index());
            assert_eq!(flipped.flip(), square);
        }
    }

    #[test]
    fn square_offset_examples() {
        assert_eq!(Square::E4.offset(1, 2), Some(Square::F6)); // knight jump
        assert_eq!(Square::E4.offset(-1, -2), Some(Square::D2));
        assert_eq!(Square::E4.offset(0, 0), Some(Square::E4));
        assert_eq!(Square::A1.offset(7, 7), Some(Square::H8));
    }

    #[test]
    fn square_offset_does_not_wrap_around_files() {
        // the classic 0x88 / "h1 + 1 == a2" bug
        assert_eq!(Square::H1.offset(1, 0), None);
        assert_eq!(Square::A2.offset(-1, 0), None);
        assert_eq!(Square::H4.offset(1, 1), None);
        assert_eq!(Square::A4.offset(-2, 1), None);
    }

    #[test]
    fn square_offset_rejects_off_board_ranks() {
        assert_eq!(Square::A8.offset(0, 1), None);
        assert_eq!(Square::E1.offset(0, -1), None);
        assert_eq!(Square::G7.offset(1, 2), None);
    }

    #[test]
    fn square_knight_offsets_count_matches_known_values() {
        const KNIGHT: [(i8, i8); 8] = [
            (1, 2),
            (2, 1),
            (2, -1),
            (1, -2),
            (-1, -2),
            (-2, -1),
            (-2, 1),
            (-1, 2),
        ];
        let count = |square: Square| {
            KNIGHT
                .iter()
                .filter(|&&(df, dr)| square.offset(df, dr).is_some())
                .count()
        };
        assert_eq!(count(Square::A1), 2);
        assert_eq!(count(Square::B1), 3);
        assert_eq!(count(Square::B2), 4);
        assert_eq!(count(Square::E4), 8);
        assert_eq!(count(Square::H8), 2);
    }

    #[test]
    fn square_ordering_follows_index() {
        assert!(Square::A1 < Square::B1);
        assert!(Square::H1 < Square::A2);
        assert!(Square::G8 < Square::H8);
    }

    #[test]
    fn square_works_in_const_context() {
        const E4: Square = Square::new(File::E, Rank::R4);
        const FROM_INDEX: Option<Square> = Square::from_index(63);
        const FLIPPED: Square = E4.flip();
        const JUMP: Option<Square> = E4.offset(1, 2);
        const E4_FILE: File = E4.file();
        const E4_RANK: Rank = E4.rank();
        const E4_INDEX: usize = E4.index();
        assert_eq!(E4_INDEX, 28);
        assert_eq!(FROM_INDEX, Some(Square::H8));
        assert_eq!(FLIPPED, Square::E5);
        assert_eq!(JUMP, Some(Square::F6));
        assert_eq!(E4_FILE, File::E);
        assert_eq!(E4_RANK, Rank::R4);
    }

    // ---------- Square constants & ALL ----------

    /// Written out independently of the `define_squares!` call, in index order.
    #[rustfmt::skip]
    const NAMED: [Square; 64] = [
        Square::A1, Square::B1, Square::C1, Square::D1, Square::E1, Square::F1, Square::G1, Square::H1,
        Square::A2, Square::B2, Square::C2, Square::D2, Square::E2, Square::F2, Square::G2, Square::H2,
        Square::A3, Square::B3, Square::C3, Square::D3, Square::E3, Square::F3, Square::G3, Square::H3,
        Square::A4, Square::B4, Square::C4, Square::D4, Square::E4, Square::F4, Square::G4, Square::H4,
        Square::A5, Square::B5, Square::C5, Square::D5, Square::E5, Square::F5, Square::G5, Square::H5,
        Square::A6, Square::B6, Square::C6, Square::D6, Square::E6, Square::F6, Square::G6, Square::H6,
        Square::A7, Square::B7, Square::C7, Square::D7, Square::E7, Square::F7, Square::G7, Square::H7,
        Square::A8, Square::B8, Square::C8, Square::D8, Square::E8, Square::F8, Square::G8, Square::H8,
    ];

    #[test]
    fn named_constants_have_expected_index() {
        for (i, square) in NAMED.into_iter().enumerate() {
            assert_eq!(square.index(), i, "constant #{i} is {square:?}");
        }
    }

    #[test]
    fn named_constants_match_file_and_rank_in_their_name() {
        for (i, square) in NAMED.into_iter().enumerate() {
            let expected = Square::new(File::ALL[i % 8], Rank::ALL[i / 8]);
            assert_eq!(square, expected, "constant #{i}");
        }
        assert_eq!(Square::E4, Square::new(File::E, Rank::R4));
        assert_eq!(Square::C6, Square::new(File::C, Rank::R6));
        assert_eq!(Square::D6, Square::new(File::D, Rank::R6));
    }

    #[test]
    fn named_constants_are_all_distinct() {
        let mut seen = [false; 64];
        for square in NAMED {
            assert!(!seen[square.index()], "duplicate {square:?}");
            seen[square.index()] = true;
        }
    }

    #[test]
    fn named_corner_constants() {
        assert_eq!(Square::A1.index(), 0);
        assert_eq!(Square::H1.index(), 7);
        assert_eq!(Square::A8.index(), 56);
        assert_eq!(Square::H8.index(), 63);
    }

    #[test]
    fn all_is_every_square_in_index_order() {
        assert_eq!(Square::ALL.len(), 64);
        for (i, square) in Square::ALL.into_iter().enumerate() {
            assert_eq!(square.index(), i);
        }
        assert_eq!(Square::ALL, NAMED);
    }

    // ---------- Display / FromStr ----------

    #[test]
    fn display_examples() {
        assert_eq!(Square::A1.to_string(), "a1");
        assert_eq!(Square::H1.to_string(), "h1");
        assert_eq!(Square::E4.to_string(), "e4");
        assert_eq!(Square::A8.to_string(), "a8");
        assert_eq!(Square::H8.to_string(), "h8");
        assert_eq!(format!("{} to {}", Square::E2, Square::E4), "e2 to e4");
    }

    #[test]
    fn display_all_squares_in_order() {
        let mut expected = String::new();
        for rank in "12345678".chars() {
            for file in "abcdefgh".chars() {
                expected.push(file);
                expected.push(rank);
            }
        }
        let actual: String = Square::ALL.iter().map(ToString::to_string).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn parse_examples() {
        assert_eq!("a1".parse::<Square>(), Ok(Square::A1));
        assert_eq!("e4".parse::<Square>(), Ok(Square::E4));
        assert_eq!("h8".parse::<Square>(), Ok(Square::H8));
        assert_eq!("c6".parse::<Square>(), Ok(Square::C6));
        assert_eq!("d6".parse::<Square>(), Ok(Square::D6));
    }

    #[test]
    fn display_parse_round_trip_all_squares() {
        for square in Square::ALL {
            assert_eq!(square.to_string().parse::<Square>(), Ok(square));
        }
    }

    #[test]
    fn parse_rejects_invalid_input() {
        let bad = [
            "", "e", "e44", "e4e", // wrong length
            "i1", "a0", "a9", "z5", // off the board
            "E4", "A1", // uppercase file
            "4e", "11", "ee", // wrong order or kind
            " e4", "e4 ", "e 4", // whitespace is not trimmed
            "-", "é4", "e٣", // junk and non-ASCII
        ];
        for input in bad {
            assert!(input.parse::<Square>().is_err(), "accepted {input:?}");
        }
    }

    #[test]
    fn parse_error_message_names_the_input() {
        let error = "z9".parse::<Square>().unwrap_err();
        let message = error.to_string();
        assert!(message.contains("\"z9\""), "message was {message:?}");
    }

    #[test]
    fn parse_error_is_a_std_error() {
        fn takes_error(_: &dyn std::error::Error) {}
        let error = "x".parse::<Square>().unwrap_err();
        takes_error(&error);
        let boxed: Box<dyn std::error::Error> = Box::new(error);
        assert!(boxed.to_string().contains("\"x\""));
    }
}
