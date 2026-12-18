use crate::{
    bitboard::Bitboard,
    types::{Color, Square},
};

const WHITE_PAWN_STEPS: [(i8, i8); 2] = [(-1, 1), (1, 1)];

const BLACK_PAWN_STEPS: [(i8, i8); 2] = [(-1, -1), (1, -1)];

const KNIGHT_STEPS: [(i8, i8); 8] = [
    (1, 2),
    (2, 1),
    (2, -1),
    (1, -2),
    (-1, -2),
    (-2, -1),
    (-2, 1),
    (-1, 2),
];

pub(crate) const KING_STEPS: [(i8, i8); 8] = [
    (-1, 1),
    (0, 1),
    (1, 1),
    (-1, 0),
    (1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

const fn leaper_table(steps: &[(i8, i8)]) -> [Bitboard; 64] {
    let mut table = [Bitboard::EMPTY; 64];
    let mut i = 0;
    while i < 64 {
        let mut s = 0;
        while s < steps.len() {
            let (df, dr) = steps[s];
            if let Some(target) = Square::ALL[i].offset(df, dr) {
                table[i].set(target);
            }
            s += 1;
        }
        i += 1;
    }
    table
}

static KNIGHT: [Bitboard; 64] = leaper_table(&KNIGHT_STEPS);

static KING: [Bitboard; 64] = leaper_table(&KING_STEPS);

static PAWN: [[Bitboard; 64]; Color::COUNT] = [
    leaper_table(&WHITE_PAWN_STEPS),
    leaper_table(&BLACK_PAWN_STEPS),
];

#[must_use]
pub fn knight_attacks(square: Square) -> Bitboard {
    KNIGHT[square.index()]
}

#[must_use]
pub fn king_attacks(square: Square) -> Bitboard {
    KING[square.index()]
}

#[must_use]
pub fn pawn_attacks(square: Square, color: Color) -> Bitboard {
    PAWN[color.index()][square.index()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Rank;

    fn board(squares: &[Square]) -> Bitboard {
        let mut bb = Bitboard::EMPTY;
        for &square in squares {
            bb.set(square);
        }
        bb
    }

    fn total(table: &[Bitboard; 64]) -> u32 {
        table.iter().map(|bb| bb.count()).sum()
    }

    #[test]
    fn totals_over_all_squares() {
        assert_eq!(total(&KNIGHT), 336);
        assert_eq!(total(&KING), 420);
        // 7 starting ranks, 14 captures each
        assert_eq!(total(&PAWN[Color::White.index()]), 98);
        assert_eq!(total(&PAWN[Color::Black.index()]), 98);
    }

    #[test]
    fn knight_examples() {
        use Square as S;
        assert_eq!(knight_attacks(S::A1), board(&[S::B3, S::C2]));
        assert_eq!(knight_attacks(S::H8), board(&[S::G6, S::F7]));
        assert_eq!(
            knight_attacks(S::E4),
            board(&[S::D6, S::F6, S::C5, S::G5, S::C3, S::G3, S::D2, S::F2])
        );
    }

    #[test]
    fn knight_matches_distance_rule() {
        // a knight moves 1 along one axis and 2 along the other
        for from in Square::ALL {
            for to in Square::ALL {
                let df = from.file().index().abs_diff(to.file().index());
                let dr = from.rank().index().abs_diff(to.rank().index());
                let expected = matches!((df, dr), (1, 2) | (2, 1));
                assert_eq!(knight_attacks(from).contains(to), expected, "{from}{to}");
            }
        }
    }

    #[test]
    fn king_examples() {
        use Square as S;
        assert_eq!(king_attacks(S::A1), board(&[S::A2, S::B1, S::B2]));
        assert_eq!(
            king_attacks(S::E4),
            board(&[S::D5, S::E5, S::F5, S::D4, S::F4, S::D3, S::E3, S::F3])
        );
    }

    #[test]
    fn king_matches_bitboard_shifts() {
        for square in Square::ALL {
            let bb = board(&[square]);
            let row = bb | bb.east() | bb.west();
            let expected = (row | row.north() | row.south()) ^ bb;
            assert_eq!(king_attacks(square), expected, "{square}");
        }
    }

    #[test]
    fn pawn_examples() {
        use Square as S;
        assert_eq!(pawn_attacks(S::E4, Color::White), board(&[S::D5, S::F5]));
        assert_eq!(pawn_attacks(S::E4, Color::Black), board(&[S::D3, S::F3]));
        // edge files have one capture and never wrap around
        assert_eq!(pawn_attacks(S::A2, Color::White), board(&[S::B3]));
        assert_eq!(pawn_attacks(S::H7, Color::Black), board(&[S::G6]));
    }

    #[test]
    fn pawn_matches_bitboard_shifts() {
        for square in Square::ALL {
            let bb = board(&[square]);
            assert_eq!(
                pawn_attacks(square, Color::White),
                bb.north_east() | bb.north_west(),
                "white {square}"
            );
            assert_eq!(
                pawn_attacks(square, Color::Black),
                bb.south_east() | bb.south_west(),
                "black {square}"
            );
        }
    }

    #[test]
    fn pawns_on_their_last_rank_attack_nothing() {
        for square in Bitboard::from_rank(Rank::R8) {
            assert!(pawn_attacks(square, Color::White).is_empty());
        }
        for square in Bitboard::from_rank(Rank::R1) {
            assert!(pawn_attacks(square, Color::Black).is_empty());
        }
    }

    #[test]
    fn reverse_lookup_works() {
        // "does X on a attack b?" can be answered by looking from b
        for a in Square::ALL {
            for b in Square::ALL {
                assert_eq!(knight_attacks(a).contains(b), knight_attacks(b).contains(a));
                assert_eq!(king_attacks(a).contains(b), king_attacks(b).contains(a));
                // pawns have a direction, so the color flips
                assert_eq!(
                    pawn_attacks(a, Color::White).contains(b),
                    pawn_attacks(b, Color::Black).contains(a)
                );
            }
        }
    }
}
