use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

/// A middlegame and an endgame score, kept side by side until the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Score {
    middlegame: i32,
    endgame: i32,
}

impl Score {
    pub const ZERO: Self = Self::new(0, 0);

    #[must_use]
    pub const fn new(middlegame: i32, endgame: i32) -> Self {
        Self {
            middlegame,
            endgame,
        }
    }

    /// Blends the two into one number. `phase` runs from `max_phase` (all
    /// pieces on the board) down to 0 (a pure endgame).
    #[must_use]
    pub const fn blend(self, phase: i32, max_phase: i32) -> i32 {
        (self.middlegame * phase + self.endgame * (max_phase - phase)) / max_phase
    }
}

impl Add for Score {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self::new(self.middlegame + rhs.middlegame, self.endgame + rhs.endgame)
    }
}

impl AddAssign for Score {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Neg for Score {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.middlegame, -self.endgame)
    }
}

impl Sub for Score {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        self + -rhs
    }
}

impl SubAssign for Score {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

impl Mul<i32> for Score {
    type Output = Self;

    fn mul(self, factor: i32) -> Self::Output {
        Self::new(self.middlegame * factor, self.endgame * factor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_works_on_both_parts() {
        let (a, b) = (Score::new(10, -20), Score::new(3, 4));
        assert_eq!(a + b, Score::new(13, -16));
        assert_eq!(a - b, Score::new(7, -24));
        assert_eq!(-a, Score::new(-10, 20));
        assert_eq!(a * 3, Score::new(30, -60));
        assert_eq!(a * -1, -a);
        let mut c = a;
        c += b;
        c -= a;
        assert_eq!(c, b);
    }

    #[test]
    fn blend_moves_from_one_score_to_the_other() {
        let score = Score::new(100, 20);
        assert_eq!(score.blend(24, 24), 100);
        assert_eq!(score.blend(12, 24), 60);
        assert_eq!(score.blend(0, 24), 20);
    }

    #[test]
    fn blend_rounds_the_same_way_for_both_sides() {
        // otherwise swapping the colors could change a score by 1
        for phase in 0..=24 {
            let score = Score::new(17, -8);
            assert_eq!((-score).blend(phase, 24), -score.blend(phase, 24));
        }
    }
}
