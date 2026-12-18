use super::Position;

/// The hashes of the positions before the current one, for spotting repetitions.
///
/// Push a position just before making a move from it, and pop when the search
/// steps back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    hashes: Vec<u64>,
}

impl History {
    #[must_use]
    pub const fn new() -> Self {
        Self { hashes: Vec::new() }
    }

    /// Records a position that is about to be left.
    pub fn push(&mut self, position: &Position) {
        self.hashes.push(position.hash());
    }

    /// Removes the position added last.
    pub fn pop(&mut self) {
        self.hashes.pop();
    }

    /// How many times `position` has occurred before.
    ///
    /// Two earlier occurrences make a draw by threefold repetition. A search
    /// usually treats one as a draw already.
    #[must_use]
    pub fn repetitions(&self, position: &Position) -> usize {
        // A capture or pawn move can't be taken back, so nothing before the
        // last one can repeat: the halfmove clock says how far to look.
        self.hashes
            .iter()
            .rev()
            .take(usize::from(position.halfmove()))
            .skip(1) // one move ago it was the other side's turn
            .step_by(2)
            .filter(|&&hash| hash == position.hash())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess_move::{Move, MoveFlag};
    use crate::types::Square;

    /// Plays moves such as `g1f3`, recording each position that is left.
    fn play(position: &mut Position, history: &mut History, moves: &[(&str, MoveFlag)]) {
        for &(text, flag) in moves {
            let from: Square = text[..2].parse().unwrap();
            let to: Square = text[2..].parse().unwrap();
            history.push(position);
            *position = position.make_move(Move::new(from, to, flag));
        }
    }

    const KNIGHTS_OUT_AND_BACK: [(&str, MoveFlag); 4] = [
        ("g1f3", MoveFlag::Quiet),
        ("g8f6", MoveFlag::Quiet),
        ("f3g1", MoveFlag::Quiet),
        ("f6g8", MoveFlag::Quiet),
    ];

    #[test]
    fn counts_repetitions() {
        let mut position = Position::from_fen(Position::START_FEN).unwrap();
        let mut history = History::new();
        assert_eq!(history.repetitions(&position), 0);

        play(&mut position, &mut history, &KNIGHTS_OUT_AND_BACK[..3]);
        assert_eq!(history.repetitions(&position), 0);
        play(&mut position, &mut history, &KNIGHTS_OUT_AND_BACK[3..]);
        assert_eq!(history.repetitions(&position), 1);
        play(&mut position, &mut history, &KNIGHTS_OUT_AND_BACK);
        assert_eq!(history.repetitions(&position), 2);
    }

    #[test]
    fn losing_castling_rights_is_not_a_repetition() {
        let mut position = Position::from_fen("4k3/8/8/8/8/8/8/4K2R w K - 0 1").unwrap();
        let mut history = History::new();
        let shuffle = [
            ("e1e2", MoveFlag::Quiet),
            ("e8e7", MoveFlag::Quiet),
            ("e2e1", MoveFlag::Quiet),
            ("e7e8", MoveFlag::Quiet),
        ];
        // same pieces on the same squares, but castling is gone
        play(&mut position, &mut history, &shuffle);
        assert_eq!(history.repetitions(&position), 0);
        play(&mut position, &mut history, &shuffle);
        assert_eq!(history.repetitions(&position), 1);
    }

    #[test]
    fn does_not_look_past_the_halfmove_clock() {
        let position = Position::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 2 1").unwrap();
        let other = Position::from_fen("4k3/8/8/8/8/8/8/4K3 b - - 2 1").unwrap();
        let mut history = History::new();
        for _ in 0..2 {
            history.push(&position);
            history.push(&other);
        }
        // recorded 2 and 4 moves ago, but only the last 2 moves count
        assert_eq!(history.repetitions(&position), 1);
    }

    #[test]
    fn pop_undoes_push() {
        let mut position = Position::from_fen(Position::START_FEN).unwrap();
        let mut history = History::new();
        play(&mut position, &mut history, &KNIGHTS_OUT_AND_BACK);
        for _ in 0..4 {
            history.pop();
        }
        assert_eq!(history.repetitions(&position), 0);
    }
}
