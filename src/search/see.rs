//! Static exchange evaluation: who wins a series of captures on one square?

use crate::chess_move::Move;
use crate::position::Position;
use crate::types::PieceType;

/// Simple values, because only the balance of a trade matters. The king is
/// worth more than everything else together.
const VALUE: [i32; PieceType::COUNT] = [100, 320, 330, 500, 950, 20_000];

/// Whether `mv` gains at least `threshold` after the best recaptures by both
/// sides, where either may stop at any point.
///
/// Pins are ignored, so this is a very good guess rather than the truth.
pub(super) fn gains_at_least(position: &Position, mv: Move, threshold: i32) -> bool {
    let (from, to) = (mv.from(), mv.to());
    let us = position.side_to_move();
    let value_on = |square| {
        let piece = position.piece_on(square);
        piece.map_or(0, |piece| VALUE[piece.kind().index()])
    };

    // `balance` is what the side that just captured is ahead by, compared with
    // the threshold, if the other side could take back for free.
    let mut balance = mv.captured_square().map_or(0, value_on) - threshold;
    let mut at_risk = value_on(from);
    if let Some(kind) = mv.promotion() {
        balance += VALUE[kind.index()] - VALUE[PieceType::Pawn.index()];
        at_risk = VALUE[kind.index()];
    }
    if balance < 0 {
        return false; // not even without a recapture
    }
    balance -= at_risk;
    if balance >= 0 {
        return true; // even if the piece is lost for nothing
    }

    let mut occupied = position.occupied();
    occupied.clear(from);
    if let Some(captured) = mv.captured_square() {
        occupied.clear(captured);
    }
    occupied.set(to);

    let mut side = !us;
    loop {
        // Looked up again each time, because a capture can open a line for a
        // slider behind the capturing piece. Pieces already used are gone.
        let attackers = position.attackers_to(to, occupied) & occupied;
        let ours = attackers & position.color(side);
        let cheapest = PieceType::ALL
            .into_iter()
            .find_map(|kind| Some((kind, (ours & position.pieces(side, kind)).lsb()?)));
        // Whoever can't capture any more, or doesn't have to, has lost.
        let Some((kind, square)) = cheapest else {
            break;
        };
        occupied.clear(square);
        side = !side;
        balance = -balance - 1 - VALUE[kind.index()];
        if balance >= 0 {
            // a king may not capture a protected piece
            let remaining = position.attackers_to(to, occupied) & occupied;
            let is_protected = !(remaining & position.color(side)).is_empty();
            if kind == PieceType::King && is_protected {
                side = !side;
            }
            break;
        }
    }
    side != us
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitboard::Bitboard;
    use crate::movegen::MoveKind;
    use crate::types::{Color, Square};

    fn parse(fen: &str) -> Position {
        Position::from_fen(fen).unwrap_or_else(|error| panic!("{fen}: {error}"))
    }

    fn find(position: &Position, text: &str) -> Move {
        let moves = position.legal_moves();
        *moves.iter().find(|mv| mv.to_string() == text).unwrap()
    }

    /// The exact gain, worked out the obvious way: capture with the cheapest
    /// piece, unless what follows makes it a loss.
    fn recapture(
        position: &Position,
        to: Square,
        mut occupied: Bitboard,
        side: Color,
        at_risk: i32,
    ) -> i32 {
        let attackers = position.attackers_to(to, occupied) & occupied;
        for kind in PieceType::ALL {
            let Some(square) = (attackers & position.pieces(side, kind)).lsb() else {
                continue;
            };
            occupied.clear(square);
            let defenders = position.attackers_to(to, occupied) & occupied & position.color(!side);
            if kind == PieceType::King && !defenders.is_empty() {
                return 0;
            }
            let value = VALUE[kind.index()];
            return (at_risk - recapture(position, to, occupied, !side, value)).max(0);
        }
        0
    }

    fn exact_gain(position: &Position, mv: Move) -> i32 {
        let value = |square| {
            position
                .piece_on(square)
                .map_or(0, |p| VALUE[p.kind().index()])
        };
        let mut gain = mv.captured_square().map_or(0, value);
        let mut at_risk = value(mv.from());
        if let Some(kind) = mv.promotion() {
            gain += VALUE[kind.index()] - VALUE[0];
            at_risk = VALUE[kind.index()];
        }
        let mut occupied = position.occupied();
        occupied.clear(mv.from());
        if let Some(captured) = mv.captured_square() {
            occupied.clear(captured);
        }
        occupied.set(mv.to());
        gain - recapture(
            position,
            mv.to(),
            occupied,
            !position.side_to_move(),
            at_risk,
        )
    }

    #[test]
    fn examples() {
        for (fen, mv, gain) in [
            // a free pawn
            ("4k3/8/8/3p4/8/8/8/3QK3 w - - 0 1", "d1d5", 100),
            // the same pawn, protected: a queen for a pawn
            ("4k3/8/2p5/3p4/8/8/8/3QK3 w - - 0 1", "d1d5", -850),
            // protected, but worth it
            ("4k3/8/2p5/3r4/4P3/8/8/4K3 w - - 0 1", "e4d5", 400),
            // two rooks in line win a pawn guarded once by a rook
            ("3rk3/8/8/3p4/8/8/3R4/3RK3 w - - 0 1", "d2d5", 100),
            // one rook alone doesn't
            ("3rk3/8/8/3p4/8/8/3R4/4K3 w - - 0 1", "d2d5", -400),
            // the king can't take back, because the second rook protects
            ("8/8/4k3/3p4/8/8/3R4/3RK3 w - - 0 1", "d2d5", 100),
            // without it, the king can
            ("8/8/4k3/3p4/8/8/3R4/4K3 w - - 0 1", "d2d5", -400),
            // en passant
            ("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", "e5d6", 100),
            // promotion by capture, and a promotion that is simply taken
            ("1n2k3/P7/8/8/8/8/8/4K3 w - - 0 1", "a7b8q", 1_170),
            ("1r2k3/P7/8/8/8/8/8/4K3 w - - 0 1", "a7a8q", -100),
        ] {
            let position = parse(fen);
            let mv = find(&position, mv);
            assert_eq!(exact_gain(&position, mv), gain, "{fen}");
            assert!(gains_at_least(&position, mv, gain), "{fen}");
            assert!(!gains_at_least(&position, mv, gain + 1), "{fen}");
        }
    }

    #[test]
    fn matches_the_simple_version_in_random_games() {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut compared = 0;
        for fen in [
            Position::START_FEN,
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        ] {
            for _ in 0..10 {
                let mut position = parse(fen);
                for _ in 0..100 {
                    for &mv in &position.generate(MoveKind::Tactical) {
                        let gain = exact_gain(&position, mv);
                        let case = format!("{position:?} {mv:?} gains {gain}");
                        assert!(gains_at_least(&position, mv, gain), "{case}");
                        assert!(!gains_at_least(&position, mv, gain + 1), "{case}");
                        compared += 1;
                    }
                    let moves = position.legal_moves();
                    if moves.is_empty() {
                        break;
                    }
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    let choice = usize::try_from(state >> 33).unwrap() % moves.len();
                    position = position.make_move(moves[choice]);
                }
            }
        }
        assert!(compared > 5_000, "{compared}");
    }
}
