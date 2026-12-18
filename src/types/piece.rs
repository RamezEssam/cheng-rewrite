use crate::types::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PieceType {
    Pawn = 0,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl PieceType {
    pub const ALL: [Self; 6] = [
        Self::Pawn,
        Self::Knight,
        Self::Bishop,
        Self::Rook,
        Self::Queen,
        Self::King,
    ];
    pub const COUNT: usize = Self::ALL.len();

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn from_char(c: char) -> Option<Self> {
        match c {
            'p' => Some(Self::Pawn),
            'n' => Some(Self::Knight),
            'b' => Some(Self::Bishop),
            'r' => Some(Self::Rook),
            'q' => Some(Self::Queen),
            'k' => Some(Self::King),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_char(self) -> char {
        match self {
            Self::Pawn => 'p',
            Self::Knight => 'n',
            Self::Bishop => 'b',
            Self::Rook => 'r',
            Self::Queen => 'q',
            Self::King => 'k',
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Piece {
    color: Color,
    kind: PieceType,
}

impl Piece {
    #[must_use]
    pub const fn new(color: Color, kind: PieceType) -> Self {
        Self { color, kind }
    }
    #[must_use]
    pub const fn color(self) -> Color {
        self.color
    }

    #[must_use]
    pub const fn kind(self) -> PieceType {
        self.kind
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.color.index() * PieceType::COUNT + self.kind.index()
    }

    #[must_use]
    pub const fn from_char(c: char) -> Option<Self> {
        let color = if c.is_ascii_uppercase() {
            Color::White
        } else {
            Color::Black
        };
        match PieceType::from_char(c.to_ascii_lowercase()) {
            Some(kind) => Some(Self::new(color, kind)),
            None => None,
        }
    }

    #[must_use]
    pub const fn to_char(self) -> char {
        match self.color {
            Color::White => self.kind.to_char().to_ascii_uppercase(),
            Color::Black => self.kind.to_char(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEN_PIECES: &str = "PNBRQKpnbrqk";

    #[test]
    fn piece_type_index_matches_all_order() {
        for (i, kind) in PieceType::ALL.into_iter().enumerate() {
            assert_eq!(kind.index(), i);
        }
        assert_eq!(PieceType::COUNT, 6);
    }

    #[test]
    fn piece_type_char_round_trip() {
        for kind in PieceType::ALL {
            assert_eq!(PieceType::from_char(kind.to_char()), Some(kind));
        }
    }

    #[test]
    fn piece_type_to_char_is_lowercase() {
        let chars: String = PieceType::ALL.iter().map(|k| k.to_char()).collect();
        assert_eq!(chars, "pnbrqk");
    }

    #[test]
    fn piece_type_from_char_rejects_uppercase_and_junk() {
        for c in ['P', 'N', 'B', 'R', 'Q', 'K', 'x', '1', ' ', '/', '\0', 'é'] {
            assert_eq!(PieceType::from_char(c), None, "accepted {c:?}");
        }
    }

    #[test]
    fn piece_accessors_return_constructor_arguments() {
        for color in Color::ALL {
            for kind in PieceType::ALL {
                let piece = Piece::new(color, kind);
                assert_eq!(piece.color(), color);
                assert_eq!(piece.kind(), kind);
            }
        }
    }

    #[test]
    fn piece_from_char_uses_fen_case_for_color() {
        assert_eq!(
            Piece::from_char('P'),
            Some(Piece::new(Color::White, PieceType::Pawn))
        );
        assert_eq!(
            Piece::from_char('k'),
            Some(Piece::new(Color::Black, PieceType::King))
        );
        assert_eq!(
            Piece::from_char('Q'),
            Some(Piece::new(Color::White, PieceType::Queen))
        );
        assert_eq!(
            Piece::from_char('n'),
            Some(Piece::new(Color::Black, PieceType::Knight))
        );
    }

    #[test]
    fn piece_char_round_trip_all_twelve() {
        for c in FEN_PIECES.chars() {
            let piece = Piece::from_char(c).unwrap_or_else(|| panic!("rejected {c:?}"));
            assert_eq!(piece.to_char(), c);
        }
    }

    #[test]
    fn piece_from_char_rejects_junk() {
        for c in ['x', 'X', '1', '8', ' ', '/', '-', '\0', 'é', 'Ж'] {
            assert_eq!(Piece::from_char(c), None, "accepted {c:?}");
        }
    }

    #[test]
    fn piece_index_follows_fen_order() {
        // index 0..12 lines up with "PNBRQKpnbrqk"
        for (i, c) in FEN_PIECES.chars().enumerate() {
            assert_eq!(Piece::from_char(c).unwrap().index(), i, "for {c:?}");
        }
    }

    #[test]
    fn piece_index_is_unique_and_dense() {
        let mut seen = [false; Color::COUNT * PieceType::COUNT];
        for color in Color::ALL {
            for kind in PieceType::ALL {
                let i = Piece::new(color, kind).index();
                assert!(!seen[i], "duplicate index {i}");
                seen[i] = true;
            }
        }
        assert!(seen.iter().all(|&s| s));
    }

    #[test]
    fn piece_functions_work_in_const_context() {
        const WHITE_ROOK: Option<Piece> = Piece::from_char('R');
        const ROOK_INDEX: usize = Piece::new(Color::White, PieceType::Rook).index();
        const BLACK_QUEEN_CHAR: char = Piece::new(Color::Black, PieceType::Queen).to_char();
        assert_eq!(WHITE_ROOK, Some(Piece::new(Color::White, PieceType::Rook)));
        assert_eq!(ROOK_INDEX, 3);
        assert_eq!(BLACK_QUEEN_CHAR, 'q');
    }
}
