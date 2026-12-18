//! Evaluation by a neural network, in the format of Stockfish 12 and 13.
//!
//! The design is called `HalfKP` 256x2-32-32-1. Its inputs are all combinations
//! of the own king's square, another piece and that piece's square. They are
//! summed up once from each side's view, and three small layers turn the result
//! into a score.
//!
//! The network itself is not part of this project: it is loaded from a file.

mod evaluator;

pub use evaluator::NnueEvaluator;

use std::fmt;
use std::path::Path;

use crate::types::{Color, Piece, PieceType, Square};

/// The size of the summed-up view of one side.
const HALF: usize = 256;

/// Inputs for one king square: ten kinds of piece on 64 squares, and number 0,
/// which is never used.
const INPUTS_PER_KING: usize = 10 * 64 + 1;
const INPUTS: usize = 64 * INPUTS_PER_KING;

// The numbers at the start of each part of the file. They identify the design.
const VERSION: u32 = 0x7AF3_2F16;
const FILE_HASH: u32 = 0x3E5A_A6EE;
const INPUT_HASH: u32 = 0x5D69_D7B8;
const LAYERS_HASH: u32 = 0x6333_7156;

/// Why a file can't be used as a network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkError(String);

impl fmt::Display for NetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NetworkError {}

/// A layer that multiplies its inputs with weights and adds a bias.
struct Layer<const IN: usize, const OUT: usize> {
    biases: [i32; OUT],
    /// The file has 8-bit weights. With 16 bits the compiler finds much better
    /// vector instructions.
    weights: Vec<[i16; IN]>,
}

impl<const IN: usize, const OUT: usize> Layer<IN, OUT> {
    fn read(reader: &mut Reader) -> Result<Self, NetworkError> {
        let mut biases = [0; OUT];
        for bias in &mut biases {
            *bias = i32::from_le_bytes(reader.take()?);
        }
        let mut weights = vec![[0; IN]; OUT];
        for weight in weights.iter_mut().flatten() {
            *weight = i16::from(i8::from_le_bytes(reader.take()?));
        }
        Ok(Self { biases, weights })
    }

    fn apply(&self, input: &[i16; IN]) -> [i32; OUT] {
        let mut output = self.biases;
        for (sum, weights) in output.iter_mut().zip(&self.weights) {
            *sum += weights
                .iter()
                .zip(input)
                .map(|(&weight, &value)| i32::from(weight) * i32::from(value))
                .sum::<i32>();
        }
        output
    }
}

/// The outputs of the first layer.
const HIDDEN: usize = 32;

/// The first and by far the largest layer.
///
/// About four out of five of its inputs are zero and change nothing. So the
/// weights are grouped by input instead of by output, and only the inputs that
/// matter are gone through. Taking them in pairs suits the processor.
struct FirstLayer {
    biases: [i32; HIDDEN],
    /// For each pair of inputs, the two weights for each output.
    weights: Vec<[[i16; 2]; HIDDEN]>,
}

impl FirstLayer {
    fn read(reader: &mut Reader) -> Result<Self, NetworkError> {
        let layer = Layer::<{ 2 * HALF }, HIDDEN>::read(reader)?;
        let mut weights = vec![[[0; 2]; HIDDEN]; HALF];
        for (output, row) in layer.weights.iter().enumerate() {
            for (pair, two) in weights.iter_mut().zip(row.as_chunks::<2>().0) {
                pair[output] = *two;
            }
        }
        Ok(Self {
            biases: layer.biases,
            weights,
        })
    }

    fn apply(&self, input: &[i16; 2 * HALF]) -> [i32; HIDDEN] {
        // Listing the pairs first avoids a hard-to-predict decision for each.
        let pairs = input.as_chunks::<2>().0;
        let mut used = [0_u8; HALF];
        let mut count = 0;
        for (number, [first, second]) in (0..=u8::MAX).zip(pairs) {
            used[count] = number;
            count += usize::from(first | second != 0);
        }

        let mut output = self.biases;
        for &number in &used[..count] {
            let number = usize::from(number);
            let [first, second] = pairs[number].map(i32::from);
            for (sum, &[a, b]) in output.iter_mut().zip(&self.weights[number]) {
                *sum += i32::from(a) * first + i32::from(b) * second;
            }
        }
        output
    }
}

/// Scales the sums of a layer down and limits them, for the next layer.
fn activate<const N: usize>(sums: &[i32; N]) -> [i16; N] {
    sums.map(|sum| (sum >> 6).clamp(0, 127) as i16)
}

/// The weights of a whole network.
pub struct Network {
    input_biases: [i16; HALF],
    /// One column for each input.
    input_weights: Vec<[i16; HALF]>,
    hidden: FirstLayer,
    second_hidden: Layer<HIDDEN, 32>,
    output: Layer<32, 1>,
}

impl Network {
    /// Reads a network from a file.
    ///
    /// # Errors
    ///
    /// If the file can't be read, or isn't a network of the right design.
    pub fn load(path: &Path) -> Result<Self, NetworkError> {
        let bytes = std::fs::read(path)
            .map_err(|error| NetworkError(format!("can't read {}: {error}", path.display())))?;
        Self::from_bytes(&bytes)
            .map_err(|error| NetworkError(format!("can't use {}: {error}", path.display())))
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, NetworkError> {
        let mut reader = Reader(bytes);
        reader.expect(VERSION)?;
        reader.expect(FILE_HASH)?;
        let description = u32::from_le_bytes(reader.take()?);
        reader.skip(description)?;

        reader.expect(INPUT_HASH)?;
        let mut input_biases = [0; HALF];
        for bias in &mut input_biases {
            *bias = i16::from_le_bytes(reader.take()?);
        }
        let mut input_weights = vec![[0; HALF]; INPUTS];
        for weight in input_weights.iter_mut().flatten() {
            *weight = i16::from_le_bytes(reader.take()?);
        }

        reader.expect(LAYERS_HASH)?;
        let network = Self {
            input_biases,
            input_weights,
            hidden: FirstLayer::read(&mut reader)?,
            second_hidden: Layer::read(&mut reader)?,
            output: Layer::read(&mut reader)?,
        };
        if reader.0.is_empty() {
            Ok(network)
        } else {
            Err(NetworkError("the file is too long".to_owned()))
        }
    }

    /// The score in centipawns, from the summed-up view of the side to move and
    /// that of its opponent.
    fn score(&self, ours: &[i16; HALF], theirs: &[i16; HALF]) -> i32 {
        let mut input = [0; 2 * HALF];
        for (value, sum) in input.iter_mut().zip(ours.iter().chain(theirs)) {
            *value = (*sum).clamp(0, 127);
        }
        let hidden = activate(&self.hidden.apply(&input));
        let second_hidden = activate(&self.second_hidden.apply(&hidden));
        let [output] = self.output.apply(&second_hidden);
        // Stockfish divides by 16, and then a pawn is worth 208.
        output * 100 / (16 * 208)
    }
}

/// The number of the input for `piece` on `square`, seen by `side` with its king
/// on `king`. Kings themselves are no inputs.
fn input_index(side: Color, king: Square, piece: Piece, square: Square) -> usize {
    debug_assert!(piece.kind() != PieceType::King, "kings are no inputs");
    let is_enemy = usize::from(piece.color() != side);
    let board = 2 * piece.kind().index() + is_enemy;
    1 + board * 64 + turned(side, square) + turned(side, king) * INPUTS_PER_KING
}

/// Black sees the board turned around by 180 degrees, not mirrored.
fn turned(side: Color, square: Square) -> usize {
    match side {
        Color::White => square.index(),
        Color::Black => square.index() ^ 63,
    }
}

/// The part of a file that hasn't been read yet.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], NetworkError> {
        let (bytes, rest) = self
            .0
            .split_first_chunk()
            .ok_or_else(|| NetworkError("the file is too short".to_owned()))?;
        self.0 = rest;
        Ok(*bytes)
    }

    fn skip(&mut self, count: u32) -> Result<(), NetworkError> {
        for _ in 0..count {
            self.take::<1>()?;
        }
        Ok(())
    }

    fn expect(&mut self, expected: u32) -> Result<(), NetworkError> {
        let found = u32::from_le_bytes(self.take()?);
        if found == expected {
            Ok(())
        } else {
            Err(NetworkError(
                "it isn't a Stockfish 12 or 13 network (HalfKP 256x2-32-32-1)".to_owned(),
            ))
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A file of the right shape with small pseudo-random weights, so that tests
    /// don't need the real network.
    fn random_file() -> Vec<u8> {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut random = |limit: i16| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let value = i16::try_from(state >> 49).unwrap();
            value % (2 * limit + 1) - limit
        };
        let mut file = Vec::new();
        for number in [VERSION, FILE_HASH, 3] {
            file.extend(number.to_le_bytes());
        }
        file.extend(b"abc");
        file.extend(INPUT_HASH.to_le_bytes());
        for _ in 0..HALF * (1 + INPUTS) {
            file.extend(random(40).to_le_bytes());
        }
        file.extend(LAYERS_HASH.to_le_bytes());
        for (inputs, outputs) in [(2 * HALF, 32), (32, 32), (32, 1)] {
            for _ in 0..outputs {
                file.extend(i32::from(random(2_000)).to_le_bytes());
            }
            for _ in 0..inputs * outputs {
                file.extend(i8::try_from(random(60)).unwrap().to_le_bytes());
            }
        }
        file
    }

    pub(crate) fn random_network() -> Network {
        Network::from_bytes(&random_file()).unwrap()
    }

    #[test]
    fn files_are_checked() {
        let file = random_file();
        assert!(Network::from_bytes(&file).is_ok());
        let error = |bytes: &[u8]| match Network::from_bytes(bytes) {
            Ok(_) => panic!("accepted"),
            Err(error) => error.to_string(),
        };
        assert!(error(&[]).contains("too short"));
        assert!(error(&file[..file.len() - 1]).contains("too short"));
        let mut long = file.clone();
        long.push(0);
        assert!(error(&long).contains("too long"));
        // another version, and another design
        for position in [0, 4] {
            let mut other = file.clone();
            other[position] ^= 1;
            assert!(error(&other).contains("isn't a Stockfish 12 or 13"));
        }
        let missing = Network::load(Path::new("no-such-file.nnue"));
        assert!(missing.is_err_and(|error| error.to_string().contains("no-such-file")));
    }

    #[test]
    fn first_layer_matches_the_plain_calculation() {
        let file = random_file();
        // the first layer comes after the second of the three hashes
        let start = 12 + 3 + 4 + 2 * HALF * (1 + INPUTS) + 4;
        let plain = Layer::<{ 2 * HALF }, HIDDEN>::read(&mut Reader(&file[start..])).unwrap();
        let fast = FirstLayer::read(&mut Reader(&file[start..])).unwrap();
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        // from all zeros to none
        for percent in [0, 1, 20, 50, 100] {
            for _ in 0..20 {
                let input: [i16; 2 * HALF] = std::array::from_fn(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    let value = i16::try_from((state >> 40) % 127 + 1).unwrap();
                    if (state >> 32) % 100 < percent {
                        value
                    } else {
                        0
                    }
                });
                assert_eq!(fast.apply(&input), plain.apply(&input), "{percent}%");
            }
        }
    }

    #[test]
    fn inputs_by_hand() {
        let index = |side, king, piece: char, square| {
            input_index(side, king, Piece::from_char(piece).unwrap(), square)
        };
        // a1 is 0, and an own pawn is the first kind
        assert_eq!(index(Color::White, Square::A1, 'P', Square::A2), 1 + 8);
        assert_eq!(index(Color::White, Square::A1, 'p', Square::A2), 1 + 64 + 8);
        assert_eq!(
            index(Color::White, Square::B1, 'q', Square::H8),
            641 + 1 + 9 * 64 + 63
        );
        // for Black everything is turned around, and its own pieces come first
        assert_eq!(index(Color::Black, Square::H8, 'p', Square::H7), 1 + 8);
        assert_eq!(index(Color::Black, Square::H8, 'P', Square::H7), 1 + 64 + 8);
    }

    #[test]
    fn inputs_are_unique_and_in_range() {
        let mut seen = vec![false; INPUTS];
        for king in Square::ALL {
            for color in Color::ALL {
                for kind in &PieceType::ALL[..5] {
                    for square in Square::ALL {
                        let piece = Piece::new(color, *kind);
                        let index = input_index(Color::White, king, piece, square);
                        assert!(!seen[index], "{index}");
                        seen[index] = true;
                    }
                }
            }
        }
        assert_eq!(seen.iter().filter(|&&used| !used).count(), 64);
    }
}
