//! Random keys that give every position a 64-bit hash.

use crate::types::{CastlingRights, File, Piece, Square};

/// The `n`th pseudo-random key (`SplitMix64`). Different `n` never give the same key.
const fn random_key(n: u64) -> u64 {
    let mut z = (n + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// `N` keys in a row, starting with number `first`.
const fn keys<const N: usize>(first: u64) -> [u64; N] {
    let mut keys = [0; N];
    let mut i = 0;
    while i < N {
        keys[i] = random_key(first + i as u64);
        i += 1;
    }
    keys
}

static PIECES: [u64; 12 * 64] = keys(0); // numbers 0..768
static CASTLING: [u64; 16] = keys(768); // 768..784
static EN_PASSANT: [u64; 8] = keys(784); // 784..792
/// Included when it is Black's turn.
pub const BLACK_TO_MOVE: u64 = random_key(792);

#[must_use]
pub fn piece(piece: Piece, square: Square) -> u64 {
    PIECES[piece.index() * 64 + square.index()]
}

#[must_use]
pub fn castling(rights: CastlingRights) -> u64 {
    CASTLING[rights.index()]
}

#[must_use]
pub fn en_passant(file: File) -> u64 {
    EN_PASSANT[file.index()]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::types::{Color, PieceType};

    /// Every key, read through the public functions.
    fn all_keys() -> Vec<u64> {
        let mut keys = vec![BLACK_TO_MOVE];
        for color in Color::ALL {
            for kind in PieceType::ALL {
                for square in Square::ALL {
                    keys.push(piece(Piece::new(color, kind), square));
                }
            }
        }
        for white in ["", "K", "Q", "KQ"] {
            for black in ["", "k", "q", "kq"] {
                let text = format!("{white}{black}");
                let rights = if text.is_empty() {
                    CastlingRights::NONE
                } else {
                    text.parse().unwrap()
                };
                keys.push(castling(rights));
            }
        }
        for file in File::ALL {
            keys.push(en_passant(file));
        }
        keys
    }

    #[test]
    fn random_key_matches_published_splitmix64_output() {
        // the first outputs of SplitMix64 with seed 0
        assert_eq!(random_key(0), 0xE220_A839_7B1D_CDAF);
        assert_eq!(random_key(1), 0x6E78_9E6A_A1B9_65F4);
        assert_eq!(random_key(2), 0x06C4_5D18_8009_454F);
        assert_eq!(random_key(3), 0xF88B_B8A8_724C_81EC);
    }

    #[test]
    fn all_keys_are_different_and_not_zero() {
        // also catches overlapping tables and wrong indexing
        let keys = all_keys();
        assert_eq!(keys.len(), 12 * 64 + 16 + 8 + 1);
        let unique: HashSet<u64> = keys.iter().copied().collect();
        assert_eq!(unique.len(), keys.len());
        assert!(!unique.contains(&0));
    }

    #[test]
    fn no_two_pairs_of_keys_cancel_to_the_same_value() {
        // a quiet move changes the hash by the XOR of two keys
        let keys = all_keys();
        let mut seen = HashSet::new();
        for (i, a) in keys.iter().enumerate() {
            for b in &keys[i + 1..] {
                assert!(seen.insert(a ^ b), "{a:#x} ^ {b:#x} seen before");
            }
        }
    }

    #[test]
    fn every_bit_is_set_in_about_half_of_the_keys() {
        let keys = all_keys();
        for bit in 0..64 {
            let ones = keys.iter().filter(|&&key| key >> bit & 1 == 1).count();
            assert!((300..=493).contains(&ones), "bit {bit} is set {ones} times");
        }
    }
}
