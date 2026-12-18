use super::MAX_PLY;
use crate::chess_move::Move;

/// The best line found so far from each ply of the current search path.
pub(super) struct PvTable {
    lines: Vec<Vec<Move>>,
}

impl PvTable {
    pub(super) fn new() -> Self {
        // one extra, so that the deepest ply still has a line below it
        Self {
            lines: vec![Vec::new(); usize::from(MAX_PLY) + 2],
        }
    }

    pub(super) fn clear(&mut self, ply: u16) {
        self.lines[usize::from(ply)].clear();
    }

    /// Makes `mv`, followed by the best line one ply deeper, the best line here.
    pub(super) fn update(&mut self, ply: u16, mv: Move) {
        let (above, below) = self.lines.split_at_mut(usize::from(ply) + 1);
        let line = &mut above[usize::from(ply)];
        line.clear();
        line.push(mv);
        line.extend_from_slice(&below[0]);
    }

    /// The best line from the root.
    pub(super) fn root(&self) -> &[Move] {
        &self.lines[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess_move::MoveFlag;
    use crate::types::Square;

    #[test]
    fn lines_grow_from_the_bottom_up() {
        let a = Move::new(Square::E2, Square::E4, MoveFlag::DoublePush);
        let b = Move::new(Square::E7, Square::E5, MoveFlag::DoublePush);
        let c = Move::new(Square::G1, Square::F3, MoveFlag::Quiet);

        let mut pv = PvTable::new();
        pv.update(2, c);
        pv.update(1, b);
        pv.update(0, a);
        assert_eq!(pv.root(), [a, b, c]);

        // a better first move replaces the whole line
        pv.clear(1);
        pv.update(0, c);
        assert_eq!(pv.root(), [c]);
    }

    #[test]
    fn deepest_ply_is_in_bounds() {
        let mut pv = PvTable::new();
        pv.update(MAX_PLY, Move::NULL);
        pv.clear(MAX_PLY);
    }
}
