use crate::bitboard::Bitboard;
use crate::types::Square;
use std::sync::LazyLock;

use super::magic::{BISHOP_MAGICS, ROOK_MAGICS};

const BISHOP_DIRECTIONS: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, -1), (-1, 1)];
const ROOK_DIRECTIONS: [(i8, i8); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];

fn walk_rays(square: Square, occupied: Bitboard, directions: &[(i8, i8)]) -> Bitboard {
    let mut attacks = Bitboard::EMPTY;
    for &(df, dr) in directions {
        let mut current = square;
        while let Some(next) = current.offset(df, dr) {
            attacks.set(next);
            if occupied.contains(next) {
                break;
            }
            current = next;
        }
    }
    attacks
}

fn slow_bishop_attacks(square: Square, occupied: Bitboard) -> Bitboard {
    walk_rays(square, occupied, &BISHOP_DIRECTIONS)
}

fn slow_rook_attacks(square: Square, occupied: Bitboard) -> Bitboard {
    walk_rays(square, occupied, &ROOK_DIRECTIONS)
}

/// Squares where a piece can shorten a ray from `square`.
fn blocker_mask(square: Square, directions: &[(i8, i8)]) -> Bitboard {
    let mut mask = Bitboard::EMPTY;
    for &(df, dr) in directions {
        let mut current = square;
        while let Some(next) = current.offset(df, dr) {
            if next.offset(df, dr).is_some() {
                mask.set(next);
            }
            current = next;
        }
    }
    mask
}

fn rook_mask(square: Square) -> Bitboard {
    blocker_mask(square, &ROOK_DIRECTIONS)
}

fn bishop_mask(square: Square) -> Bitboard {
    blocker_mask(square, &BISHOP_DIRECTIONS)
}

struct Magic {
    mask: Bitboard,
    multiplier: u64,
    shift: u32,
    offset: usize, // where this square's section starts
}

impl Magic {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the shift leaves at most 12 bits"
    )]
    fn index(&self, occupied: Bitboard) -> usize {
        let blockers = (occupied & self.mask).raw();
        self.offset + (blockers.wrapping_mul(self.multiplier) >> self.shift) as usize
    }
}

struct SliderTables {
    rook: [Magic; 64],
    bishop: [Magic; 64],
    attacks: Vec<Bitboard>,
}

/// Appends one section per square to `attacks` and fills it.
fn add_piece(
    attacks: &mut Vec<Bitboard>,
    magics: &[u64; 64],
    mask: fn(Square) -> Bitboard,
    slow_attacks: fn(Square, Bitboard) -> Bitboard,
) -> [Magic; 64] {
    Square::ALL.map(|square| {
        let mask = mask(square);
        let entry = Magic {
            mask,
            multiplier: magics[square.index()],
            shift: 64 - mask.count(),
            offset: attacks.len(),
        };
        attacks.resize(entry.offset + (1 << mask.count()), Bitboard::EMPTY);
        for occupied in mask.subsets() {
            let expected = slow_attacks(square, occupied);
            let slot = &mut attacks[entry.index(occupied)];
            assert!(
                slot.is_empty() || *slot == expected,
                "bad magic number for {square}"
            );
            *slot = expected;
        }
        entry
    })
}

impl SliderTables {
    fn new() -> Self {
        let mut attacks = Vec::new();
        let rook = add_piece(&mut attacks, &ROOK_MAGICS, rook_mask, slow_rook_attacks);
        let bishop = add_piece(
            &mut attacks,
            &BISHOP_MAGICS,
            bishop_mask,
            slow_bishop_attacks,
        );

        Self {
            rook,
            bishop,
            attacks,
        }
    }
}

static TABLES: LazyLock<SliderTables> = LazyLock::new(SliderTables::new);

#[must_use]
pub fn rook_attacks(square: Square, occupied: Bitboard) -> Bitboard {
    let tables = &*TABLES;
    tables.attacks[tables.rook[square.index()].index(occupied)]
}

#[must_use]
pub fn bishop_attacks(square: Square, occupied: Bitboard) -> Bitboard {
    let tables = &*TABLES;
    tables.attacks[tables.bishop[square.index()].index(occupied)]
}

#[must_use]
pub fn queen_attacks(square: Square, occupied: Bitboard) -> Bitboard {
    bishop_attacks(square, occupied) | rook_attacks(square, occupied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{File, Rank};

    type SlowAttacks = fn(Square, Bitboard) -> Bitboard;
    type Mask = fn(Square) -> Bitboard;

    fn board(squares: &[Square]) -> Bitboard {
        let mut bb = Bitboard::EMPTY;
        for &square in squares {
            bb.set(square);
        }
        bb
    }

    /// Pseudo-random boards (xorshift), the same on every run.
    fn random_boards(count: usize) -> Vec<Bitboard> {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut boards = Vec::new();
        for _ in 0..count {
            let mut bb = Bitboard::EMPTY;
            for square in Square::ALL {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                // about a quarter of the squares, so rays vary in length
                if state >> 62 == 0 {
                    bb.set(square);
                }
            }
            boards.push(bb);
        }
        boards
    }

    /// The squares strictly between two squares on one line, or `None` if
    /// they don't share a file, rank or diagonal.
    fn between(from: Square, to: Square) -> Option<Vec<Square>> {
        let coordinates = |square: Square| {
            let file = i32::try_from(square.file().index()).unwrap();
            let rank = i32::try_from(square.rank().index()).unwrap();
            (file, rank)
        };
        let ((f1, r1), (f2, r2)) = (coordinates(from), coordinates(to));
        let (df, dr) = (f2 - f1, r2 - r1);
        let aligned = df == 0 || dr == 0 || df.abs() == dr.abs();
        if from == to || !aligned {
            return None;
        }
        let steps = df.abs().max(dr.abs());
        let squares = (1..steps).map(|i| {
            let file = usize::try_from(f1 + df.signum() * i).unwrap();
            let rank = usize::try_from(r1 + dr.signum() * i).unwrap();
            Square::new(File::ALL[file], Rank::ALL[rank])
        });
        Some(squares.collect())
    }

    #[test]
    fn empty_board_totals() {
        let total = |attacks: SlowAttacks| -> u32 {
            let counts = Square::ALL.map(|s| attacks(s, Bitboard::EMPTY).count());
            counts.iter().sum()
        };
        assert_eq!(total(slow_rook_attacks), 896);
        assert_eq!(total(slow_bishop_attacks), 560);
    }

    #[test]
    fn rook_on_empty_board_attacks_its_file_and_rank() {
        for square in Square::ALL {
            let file = Bitboard::from_file(square.file());
            let rank = Bitboard::from_rank(square.rank());
            assert_eq!(slow_rook_attacks(square, Bitboard::EMPTY), file ^ rank);
        }
    }

    #[test]
    fn rook_stops_at_blockers_and_includes_them() {
        use Square as S;
        let occupied = board(&[S::D6, S::F4]);
        let expected = board(&[
            S::D5,
            S::D6, // up, blocked on d6
            S::E4,
            S::F4, // right, blocked on f4
            S::D3,
            S::D2,
            S::D1, // down
            S::C4,
            S::B4,
            S::A4, // left
        ]);
        assert_eq!(slow_rook_attacks(S::D4, occupied), expected);
    }

    #[test]
    fn bishop_stops_at_blockers_and_includes_them() {
        use Square as S;
        let occupied = board(&[S::F6, S::C3]);
        let expected = board(&[
            S::E5,
            S::F6, // up-right, blocked on f6
            S::C3, // down-left, blocked at once
            S::E3,
            S::F2,
            S::G1, // down-right
            S::C5,
            S::B6,
            S::A7, // up-left
        ]);
        assert_eq!(slow_bishop_attacks(S::D4, occupied), expected);
    }

    #[test]
    fn surrounded_sliders_attack_only_their_neighbours() {
        use Square as S;
        let full = !Bitboard::EMPTY;
        assert_eq!(
            slow_rook_attacks(S::D4, full),
            board(&[S::D5, S::E4, S::D3, S::C4])
        );
        assert_eq!(
            slow_bishop_attacks(S::D4, full),
            board(&[S::C5, S::E5, S::C3, S::E3])
        );
        assert_eq!(slow_rook_attacks(S::A1, full), board(&[S::A2, S::B1]));
        assert_eq!(slow_bishop_attacks(S::A1, full), board(&[S::B2]));
    }

    #[test]
    fn own_square_never_matters() {
        for occupied in random_boards(20) {
            for square in Square::ALL {
                let mut with = occupied;
                with.set(square);
                let mut without = occupied;
                without.clear(square);
                for attacks in [slow_rook_attacks, slow_bishop_attacks] {
                    assert!(!attacks(square, with).contains(square));
                    assert_eq!(attacks(square, with), attacks(square, without));
                }
            }
        }
    }

    #[test]
    fn matches_the_nothing_in_between_rule() {
        // a slider attacks a square on its line if everything between is empty
        for occupied in random_boards(50) {
            for from in Square::ALL {
                let rook = slow_rook_attacks(from, occupied);
                let bishop = slow_bishop_attacks(from, occupied);
                for to in Square::ALL {
                    let clear = between(from, to)
                        .is_some_and(|path| path.iter().all(|&s| !occupied.contains(s)));
                    let straight = from.file() == to.file() || from.rank() == to.rank();
                    assert_eq!(rook.contains(to), clear && straight, "rook {from}{to}");
                    assert_eq!(bishop.contains(to), clear && !straight, "bishop {from}{to}");
                }
            }
        }
    }

    // ---------- blocker masks ----------

    /// Mask sizes per square, a1 first.
    #[rustfmt::skip]
    const ROOK_MASK_BITS: [u32; 64] = [
        12, 11, 11, 11, 11, 11, 11, 12,
        11, 10, 10, 10, 10, 10, 10, 11,
        11, 10, 10, 10, 10, 10, 10, 11,
        11, 10, 10, 10, 10, 10, 10, 11,
        11, 10, 10, 10, 10, 10, 10, 11,
        11, 10, 10, 10, 10, 10, 10, 11,
        11, 10, 10, 10, 10, 10, 10, 11,
        12, 11, 11, 11, 11, 11, 11, 12,
    ];

    #[rustfmt::skip]
    const BISHOP_MASK_BITS: [u32; 64] = [
        6, 5, 5, 5, 5, 5, 5, 6,
        5, 5, 5, 5, 5, 5, 5, 5,
        5, 5, 7, 7, 7, 7, 5, 5,
        5, 5, 7, 9, 9, 7, 5, 5,
        5, 5, 7, 9, 9, 7, 5, 5,
        5, 5, 7, 7, 7, 7, 5, 5,
        5, 5, 5, 5, 5, 5, 5, 5,
        6, 5, 5, 5, 5, 5, 5, 6,
    ];

    #[test]
    fn mask_sizes() {
        assert_eq!(Square::ALL.map(|s| rook_mask(s).count()), ROOK_MASK_BITS);
        assert_eq!(
            Square::ALL.map(|s| bishop_mask(s).count()),
            BISHOP_MASK_BITS
        );
    }

    #[test]
    fn mask_examples() {
        use Square as S;
        // a rook on an edge keeps the edge squares along its own rays
        assert_eq!(
            rook_mask(S::A1),
            board(&[
                S::A2,
                S::A3,
                S::A4,
                S::A5,
                S::A6,
                S::A7,
                S::B1,
                S::C1,
                S::D1,
                S::E1,
                S::F1,
                S::G1,
            ])
        );
        assert_eq!(
            bishop_mask(S::D4),
            board(&[
                S::B2,
                S::C3,
                S::E5,
                S::F6,
                S::G7,
                S::B6,
                S::C5,
                S::E3,
                S::F2
            ])
        );
    }

    #[test]
    fn mask_is_exactly_the_squares_where_a_piece_matters() {
        let sliders: [(SlowAttacks, Mask); 2] = [
            (slow_rook_attacks, rook_mask),
            (slow_bishop_attacks, bishop_mask),
        ];
        for (attacks, mask) in sliders {
            for square in Square::ALL {
                let open = attacks(square, Bitboard::EMPTY);
                for blocker in Square::ALL {
                    let matters = attacks(square, board(&[blocker])) != open;
                    assert_eq!(
                        mask(square).contains(blocker),
                        matters,
                        "{square} {blocker}"
                    );
                }
            }
        }
    }

    #[test]
    fn pieces_outside_the_mask_never_change_the_attacks() {
        // the property the magic tables rely on
        for occupied in random_boards(100) {
            for square in Square::ALL {
                assert_eq!(
                    slow_rook_attacks(square, occupied),
                    slow_rook_attacks(square, occupied & rook_mask(square)),
                );
                assert_eq!(
                    slow_bishop_attacks(square, occupied),
                    slow_bishop_attacks(square, occupied & bishop_mask(square)),
                );
            }
        }
    }

    // ---------- magic tables ----------

    #[test]
    fn fast_attacks_match_slow_for_every_blocker_arrangement() {
        // Together with `pieces_outside_the_mask_never_change_the_attacks`,
        // this covers every possible board.
        for square in Square::ALL {
            for occupied in rook_mask(square).subsets() {
                assert_eq!(
                    rook_attacks(square, occupied),
                    slow_rook_attacks(square, occupied),
                    "rook {square}, {occupied:?}"
                );
            }
            for occupied in bishop_mask(square).subsets() {
                assert_eq!(
                    bishop_attacks(square, occupied),
                    slow_bishop_attacks(square, occupied),
                    "bishop {square}, {occupied:?}"
                );
            }
        }
    }

    #[test]
    fn fast_attacks_match_slow_on_whole_boards() {
        // these boards also have pieces outside the masks
        let mut boards = random_boards(200);
        boards.extend([Bitboard::EMPTY, !Bitboard::EMPTY]);
        for occupied in boards {
            for square in Square::ALL {
                let rook = slow_rook_attacks(square, occupied);
                let bishop = slow_bishop_attacks(square, occupied);
                assert_eq!(rook_attacks(square, occupied), rook);
                assert_eq!(bishop_attacks(square, occupied), bishop);
                assert_eq!(queen_attacks(square, occupied), rook | bishop);
            }
        }
    }

    #[test]
    fn table_sections_fill_the_table_without_overlap() {
        let mut next_offset = 0;
        for entry in TABLES.rook.iter().chain(&TABLES.bishop) {
            assert_eq!(entry.offset, next_offset);
            next_offset += 1 << entry.mask.count();
        }
        assert_eq!(next_offset, TABLES.attacks.len());
        assert_eq!(TABLES.attacks.len(), 102_400 + 5_248);
    }

    #[test]
    #[should_panic(expected = "bad magic number for a1")]
    fn a_bad_magic_number_is_caught() {
        // multiplying by 0 sends every arrangement to the same slot
        add_piece(&mut Vec::new(), &[0; 64], rook_mask, slow_rook_attacks);
    }
}
