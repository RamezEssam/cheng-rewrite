//! Legal move generation.
//!
//! Checks and pins are worked out once per position. After that, almost every
//! move is known to be legal without having to play it.

use crate::attacks::{
    between, bishop_attacks, king_attacks, knight_attacks, line, pawn_attacks, queen_attacks,
    rook_attacks,
};
use crate::bitboard::Bitboard;
use crate::chess_move::{Move, MoveFlag, MoveList};
use crate::position::Position;
use crate::types::{CastlingRights, Color, File, PieceType, Rank, Square};

/// Which moves to generate. `Tactical` and `Quiet` together make `All`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    All,
    /// Captures and all promotions, for quiescence search.
    Tactical,
    /// Everything else, castling included.
    Quiet,
}

impl MoveKind {
    const fn has_tactical(self) -> bool {
        matches!(self, Self::All | Self::Tactical)
    }

    const fn has_quiet(self) -> bool {
        matches!(self, Self::All | Self::Quiet)
    }
}

impl Position {
    /// Every legal move. Empty means checkmate or stalemate.
    #[must_use]
    pub fn legal_moves(&self) -> MoveList {
        self.generate(MoveKind::All)
    }

    /// The legal moves of one kind.
    #[must_use]
    pub fn generate(&self, kind: MoveKind) -> MoveList {
        let mut generator = Generator::new(self, kind);
        generator.king_moves();
        // in double check only the king can move
        if self.checkers().count() < 2 {
            generator.piece_moves();
            generator.pawn_moves();
            generator.en_passant();
        }
        if !self.in_check() {
            generator.castling();
        }
        generator.moves
    }
}

struct Generator<'a> {
    position: &'a Position,
    kind: MoveKind,
    us: Color,
    king: Square,
    occupied: Bitboard,
    enemies: Bitboard,
    /// Our pieces that shield the king from a slider.
    pinned: Bitboard,
    /// Where a piece other than the king has to land: anywhere, or when in
    /// check, on the checker or between it and the king.
    check_mask: Bitboard,
    moves: MoveList,
}

impl<'a> Generator<'a> {
    fn new(position: &'a Position, kind: MoveKind) -> Self {
        let us = position.side_to_move();
        let our_king = position.king(us);
        let check_mask = match position.checkers().lsb() {
            Some(checker) => between(our_king, checker) | position.checkers(),
            None => !Bitboard::EMPTY,
        };
        Self {
            position,
            kind,
            us,
            king: our_king,
            occupied: position.occupied(),
            enemies: position.color(!us),
            pinned: pinned_pieces(position, our_king),
            check_mask,
            moves: MoveList::new(),
        }
    }

    /// Keeps the squares that fit the requested kind of move. Own pieces are
    /// never included.
    fn filter_kind(&self, targets: Bitboard) -> Bitboard {
        match self.kind {
            MoveKind::All => targets & (self.enemies | !self.occupied),
            MoveKind::Tactical => targets & self.enemies,
            MoveKind::Quiet => targets & !self.occupied,
        }
    }

    /// Where the piece on `from` may go without exposing the king, or leaving
    /// it in check.
    fn legal_targets(&self, from: Square) -> Bitboard {
        if self.pinned.contains(from) {
            self.check_mask & line(self.king, from)
        } else {
            self.check_mask
        }
    }

    fn add(&mut self, from: Square, to: Square) {
        let flag = if self.enemies.contains(to) {
            MoveFlag::Capture
        } else {
            MoveFlag::Quiet
        };
        self.moves.push(Move::new(from, to, flag));
    }

    fn king_moves(&mut self) {
        // Without the king on the board, so that it can't "hide" from a slider
        // by stepping straight back.
        let mut occupied = self.occupied;
        occupied.clear(self.king);
        for to in self.filter_kind(king_attacks(self.king)) {
            if (self.position.attackers_to(to, occupied) & self.enemies).is_empty() {
                self.add(self.king, to);
            }
        }
    }

    /// Knights, bishops, rooks and queens.
    fn piece_moves(&mut self) {
        for kind in [
            PieceType::Knight,
            PieceType::Bishop,
            PieceType::Rook,
            PieceType::Queen,
        ] {
            for from in self.position.pieces(self.us, kind) {
                let attacks = match kind {
                    PieceType::Knight => knight_attacks(from),
                    PieceType::Bishop => bishop_attacks(from, self.occupied),
                    PieceType::Rook => rook_attacks(from, self.occupied),
                    _ => queen_attacks(from, self.occupied),
                };
                for to in self.filter_kind(attacks & self.legal_targets(from)) {
                    self.add(from, to);
                }
            }
        }
    }

    /// Pawn pushes and captures, promotions included, en passant not.
    fn pawn_moves(&mut self) {
        let (forward, start_rank) = match self.us {
            Color::White => (1, Rank::R2),
            Color::Black => (-1, Rank::R7),
        };
        for from in self.position.pieces(self.us, PieceType::Pawn) {
            let legal = self.legal_targets(from);

            for to in pawn_attacks(from, self.us) & self.enemies & legal {
                self.add_pawn_move(from, to);
            }

            let is_free = |square: &Square| !self.occupied.contains(*square);
            let Some(one) = from.offset(0, forward).filter(is_free) else {
                continue;
            };
            // a double push can block a check even if a single one doesn't
            let two = (from.rank() == start_rank && self.kind.has_quiet())
                .then(|| one.offset(0, forward))
                .flatten()
                .filter(is_free);

            if legal.contains(one) {
                self.add_pawn_move(from, one);
            }
            if let Some(two) = two.filter(|&square| legal.contains(square)) {
                self.moves.push(Move::new(from, two, MoveFlag::DoublePush));
            }
        }
    }

    /// Adds a single push or a capture, as four moves if it promotes.
    fn add_pawn_move(&mut self, from: Square, to: Square) {
        let is_capture = self.enemies.contains(to);
        let is_promotion = matches!(to.rank(), Rank::R1 | Rank::R8);
        let wanted = if is_capture || is_promotion {
            self.kind.has_tactical()
        } else {
            self.kind.has_quiet()
        };
        if !wanted {
            return;
        }
        if !is_promotion {
            self.add(from, to);
            return;
        }
        let flags = if is_capture {
            [
                MoveFlag::CapturePromoteQueen,
                MoveFlag::CapturePromoteKnight,
                MoveFlag::CapturePromoteRook,
                MoveFlag::CapturePromoteBishop,
            ]
        } else {
            [
                MoveFlag::PromoteQueen,
                MoveFlag::PromoteKnight,
                MoveFlag::PromoteRook,
                MoveFlag::PromoteBishop,
            ]
        };
        for flag in flags {
            self.moves.push(Move::new(from, to, flag));
        }
    }

    /// En passant takes two pawns off one rank at once, which the pin and check
    /// masks can't describe. It is rare, so each one is simply tried out.
    fn en_passant(&mut self) {
        let Some(to) = self.position.en_passant() else {
            return;
        };
        if !self.kind.has_tactical() {
            return;
        }
        let pawns = self.position.pieces(self.us, PieceType::Pawn);
        for from in pawn_attacks(to, !self.us) & pawns {
            let mv = Move::new(from, to, MoveFlag::EnPassant);
            let mut occupied = self.occupied;
            let mut enemies = self.enemies;
            occupied.clear(from);
            occupied.set(to);
            if let Some(captured) = mv.captured_square() {
                occupied.clear(captured);
                enemies.clear(captured);
            }
            let attackers = self.position.attackers_to(self.king, occupied) & enemies;
            if attackers.is_empty() {
                self.moves.push(mv);
            }
        }
    }

    /// Must not be called while in check.
    fn castling(&mut self) {
        if !self.kind.has_quiet() {
            return;
        }
        let rank = self.king.rank();
        let options = [
            (
                CastlingRights::kingside(self.us),
                MoveFlag::CastleKingside,
                File::H,
                File::G,
            ),
            (
                CastlingRights::queenside(self.us),
                MoveFlag::CastleQueenside,
                File::A,
                File::C,
            ),
        ];
        for (right, flag, rook_file, king_file) in options {
            if !self.position.castling().has(right) {
                continue;
            }
            let rook = Square::new(rook_file, rank);
            let to = Square::new(king_file, rank);
            // everything up to the rook has to be empty, but only the squares
            // the king crosses have to be safe: b1 may be attacked
            let is_free = (between(self.king, rook) & self.occupied).is_empty();
            let mut path = between(self.king, to);
            path.set(to);
            let is_safe = |square| !self.position.is_attacked(square, !self.us);
            if is_free && path.into_iter().all(is_safe) {
                self.moves.push(Move::new(self.king, to, flag));
            }
        }
    }
}

/// The pieces of the side to move that stand alone between their king and an
/// enemy slider.
fn pinned_pieces(position: &Position, king: Square) -> Bitboard {
    let us = position.side_to_move();
    let enemy = |kind| position.pieces(!us, kind);
    let queens = enemy(PieceType::Queen);
    let empty = Bitboard::EMPTY;
    let sliders = (rook_attacks(king, empty) & (enemy(PieceType::Rook) | queens))
        | (bishop_attacks(king, empty) & (enemy(PieceType::Bishop) | queens));

    let mut pinned = Bitboard::EMPTY;
    for slider in sliders {
        let blockers = between(king, slider) & position.occupied();
        if blockers.count() == 1 {
            pinned |= blockers & position.color(us);
        }
    }
    pinned
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const POSITIONS: [(&str, usize); 8] = [
        // the standard perft positions with their number of legal moves
        (Position::START_FEN, 20),
        (
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            48,
        ),
        ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 14),
        (
            "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
            6,
        ),
        (
            "r2q1rk1/pP1p2pp/Q4n2/bbp1p3/Np6/1B3NBn/pPPP1PPP/R3K2R b KQ - 0 1",
            6,
        ),
        (
            "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
            44,
        ),
        (
            "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
            46,
        ),
        // the most legal moves known in any position
        ("R6R/3Q4/1Q4Q1/4Q3/2Q4Q/Q4Q2/pp1Q4/kBNN1KB1 w - - 0 1", 218),
    ];

    fn parse(fen: &str) -> Position {
        Position::from_fen(fen).unwrap_or_else(|error| panic!("{fen}: {error}"))
    }

    /// The legal moves in UCI form, sorted.
    fn moves(fen: &str) -> Vec<String> {
        let mut moves: Vec<String> = parse(fen)
            .legal_moves()
            .iter()
            .map(ToString::to_string)
            .collect();
        moves.sort();
        moves
    }

    /// The legal moves of the piece on one square.
    fn moves_from(fen: &str, from: &str) -> Vec<String> {
        let mut moves = moves(fen);
        moves.retain(|mv| mv.starts_with(from));
        moves
    }

    #[test]
    fn number_of_legal_moves() {
        for (fen, expected) in POSITIONS {
            assert_eq!(parse(fen).legal_moves().len(), expected, "{fen}");
        }
    }

    #[test]
    fn random_games_stay_legal() {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        for (fen, _) in POSITIONS {
            for _ in 0..20 {
                let mut position = parse(fen);
                for _ in 0..100 {
                    let all = position.legal_moves();
                    let tactical = position.generate(MoveKind::Tactical);
                    let quiet = position.generate(MoveKind::Quiet);

                    // the two kinds split the full list, with no duplicates
                    let names = |list: &MoveList| -> HashSet<String> {
                        list.iter().map(|mv| format!("{mv:?}")).collect()
                    };
                    let both: HashSet<String> = &names(&tactical) | &names(&quiet);
                    assert_eq!(both, names(&all), "{position:?}");
                    assert_eq!(both.len(), all.len(), "{position:?}");
                    assert_eq!(tactical.len() + quiet.len(), all.len(), "{position:?}");
                    for mv in &tactical {
                        assert!(mv.is_capture() || mv.promotion().is_some(), "{mv:?}");
                    }

                    for &mv in &all {
                        let us = position.side_to_move();
                        let next = position.make_move(mv);
                        let king = next.king(us);
                        assert!(!next.is_attacked(king, !us), "{position:?} {mv:?}");
                    }

                    if all.is_empty() {
                        break;
                    }
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    let choice = usize::try_from(state >> 32).unwrap() % all.len();
                    position = position.make_move(all[choice]);
                }
            }
        }
    }

    #[test]
    fn pinned_pieces_stay_on_the_line() {
        // a pinned rook can move along the pin and capture the pinner
        assert_eq!(
            moves_from("3kr3/8/8/8/4R3/8/8/4K3 w - - 0 1", "e4"),
            ["e4e2", "e4e3", "e4e5", "e4e6", "e4e7", "e4e8"]
        );
        // a pinned knight can't move at all
        let knight = moves_from("3kr3/8/8/8/4N3/8/8/4K3 w - - 0 1", "e4");
        assert!(knight.is_empty(), "{knight:?}");
        // a pawn pinned on a diagonal may capture the pinner but not push
        assert_eq!(
            moves_from("4k3/8/8/8/8/6b1/5P2/4K3 w - - 0 1", "f2"),
            ["f2g3"]
        );
        // with two pieces in the way, neither is pinned
        assert_eq!(
            moves_from("3kr3/8/8/4N3/4N3/8/8/4K3 w - - 0 1", "e4").len(),
            8
        );
    }

    #[test]
    fn check_must_be_answered() {
        // capture the checking rook on e4, or move the king
        assert_eq!(
            moves("3k4/8/8/8/4r3/8/3P4/R3K2B w - - 0 1"),
            ["e1d1", "e1f1", "e1f2", "h1e4"]
        );
        // a double push can block where a single push can't
        assert_eq!(
            moves_from("3k4/8/8/8/K6r/8/3P4/8 w - - 0 1", "d2"),
            ["d2d4"]
        );
        // double check: only the king may move, though the queen attacks d3
        assert!(
            moves("3kr3/8/8/8/8/3n4/8/R2QK3 w - - 0 1")
                .iter()
                .all(|mv| mv.starts_with("e1"))
        );
    }

    #[test]
    fn king_cannot_step_back_along_the_checking_line() {
        assert_eq!(
            moves("k3r3/8/8/8/4K3/8/8/8 w - - 0 1"),
            ["e4d3", "e4d4", "e4d5", "e4f3", "e4f4", "e4f5"]
        );
    }

    #[test]
    fn promotions_give_four_moves() {
        assert_eq!(
            moves_from("1n5k/P7/8/8/8/8/8/K7 w - - 0 1", "a7"),
            [
                "a7a8b", "a7a8n", "a7a8q", "a7a8r", "a7b8b", "a7b8n", "a7b8q", "a7b8r"
            ]
        );
    }

    #[test]
    fn blocked_pawns_cannot_push() {
        let directly = moves_from("4k3/8/8/8/8/4n3/4P3/K7 w - - 0 1", "e2");
        assert!(directly.is_empty(), "{directly:?}");
        assert_eq!(
            moves_from("4k3/8/8/8/4n3/8/4P3/K7 w - - 0 1", "e2"),
            ["e2e3"]
        );
    }

    // The old engine got the next two wrong.

    #[test]
    fn en_passant_that_exposes_the_king_is_illegal() {
        // both pawns leave the fifth rank, opening it for the rook
        let rank = moves_from("4k3/8/8/KPp4r/8/8/8/8 w - c6 0 1", "b5");
        assert_eq!(rank, ["b5b6"]);
        // the captured pawn was shielding the king on a diagonal
        let diagonal = moves_from("4k1b1/8/8/3pP3/8/8/K7/8 w - d6 0 1", "e5");
        assert_eq!(diagonal, ["e5e6"]);
    }

    #[test]
    fn en_passant_may_capture_the_checking_pawn() {
        assert_eq!(
            moves_from("4k3/8/8/3pP3/4K3/8/8/8 w - d6 0 1", "e5"),
            ["e5d6"]
        );
    }

    #[test]
    fn castling_rules() {
        let can_castle = |fen: &str| -> Vec<String> {
            let moves = parse(fen).legal_moves();
            let castles = |mv: &&Move| {
                matches!(
                    mv.flag(),
                    MoveFlag::CastleKingside | MoveFlag::CastleQueenside
                )
            };
            moves
                .iter()
                .filter(castles)
                .map(ToString::to_string)
                .collect()
        };
        let none: [&str; 0] = [];
        let both = ["e1g1", "e1c1"];
        assert_eq!(can_castle("4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1"), both);
        assert_eq!(
            can_castle("r3k2r/8/8/8/8/8/8/4K3 b kq - 0 1"),
            ["e8g8", "e8c8"]
        );
        // no rights, in check, through an attacked square, into check
        assert_eq!(can_castle("4k3/8/8/8/8/8/8/R3K2R w - - 0 1"), none);
        assert_eq!(can_castle("4r3/1k6/8/8/8/8/8/R3K2R w KQ - 0 1"), none);
        assert_eq!(can_castle("5r2/1k6/8/8/8/8/8/R3K2R w KQ - 0 1"), ["e1c1"]);
        assert_eq!(can_castle("6r1/1k6/8/8/8/8/8/R3K2R w KQ - 0 1"), ["e1c1"]);
        // b1 may be attacked, but not occupied
        assert_eq!(can_castle("1r6/2k5/8/8/8/8/8/R3K2R w KQ - 0 1"), both);
        assert_eq!(can_castle("4k3/8/8/8/8/8/8/RN2K2R w KQ - 0 1"), ["e1g1"]);
    }

    #[test]
    fn checkmate_and_stalemate_have_no_moves() {
        let mate = parse("R5k1/5ppp/8/8/8/8/8/K7 b - - 0 1");
        assert!(mate.legal_moves().is_empty());
        assert!(mate.in_check());
        let stalemate = parse("7k/5Q2/8/8/8/8/8/K7 b - - 0 1");
        assert!(stalemate.legal_moves().is_empty());
        assert!(!stalemate.in_check());
    }
}
