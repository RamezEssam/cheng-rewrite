# cheng rewrite: roadmap

Goal: rewrite the engine in idiomatic Rust. It should be structured, faster and
testable, with **zero `unsafe`** and **no FFI**: stdin is read on a thread, so
`libc` and `winapi` are no longer needed.

Rules for every task:
- `#![forbid(unsafe_code)]` in `lib.rs` from day one.
- `cargo clippy --all-targets -- -D warnings` and `cargo test` pass before the
  next task starts.
- Each task ends with something you can test. Don't start the search until perft
  is exact.

Target layout:

```
src/
  main.rs          // thin: build Engine, run the UCI loop
  lib.rs           // pub mod ...; forbid(unsafe_code)
  types/           // Square, File, Rank, Color, PieceType, Piece, CastlingRights
  bitboard.rs      // Bitboard newtype, ops, iterator
  chess_move.rs    // Move newtype (u16) + MoveList (fixed array, no heap)
  attacks/         // leaper tables (const), magic sliders (LazyLock)
  zobrist.rs       // const-generated keys
  position/        // Position, FEN, make_move, legality helpers
  movegen.rs       // legal generation: All / Captures / Quiets
  perft.rs
  eval/            // tapered PeSTO + pawn terms
  search/          // Searcher, ordering, TT, time management
  uci.rs           // protocol parsing + engine thread orchestration
tests/
  perft.rs, fen.rs, eval_symmetry.rs
```

---

## Phase 0: Project setup

**T0. Crate setup**
- Split into a lib and a bin (`src/lib.rs` + a thin `src/main.rs`) so tests and
  benchmarks can use the library.
- Add `[lints]` to `Cargo.toml`: `rust.unsafe_code = "forbid"`, and
  `clippy.pedantic = "warn"` (opt out of the noisy lints individually).
- Release profile: `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`.
- No dependencies for now. (`regex`, `libc` and `winapi` are all gone.)

Done when: `cargo build --release` and `cargo clippy` are clean.

---

## Phase 1: Core types (replaces the `static` enums and macros)

**T1. Primitive types** (`types/`)
- `Color { White, Black }` with `!` (`Not`) for the opposite side, and `.index()`.
- `PieceType { Pawn..King }` and `Piece { color, kind }`, or a packed `u8` with
  accessors. Add `from_char` and `to_char`.
- `Square(u8)` newtype, plus `File` and `Rank` enums. Use `a1 = 0`, as now.
  Add `Square::new(file, rank)`, `.file()`, `.rank()`, `.flip()` (replaces
  `MIRROR_SCORE`), `FromStr` and `Display` (replaces `SQUARE_TO_COORD`), and
  `const` square names (`Square::E1`).
- `CastlingRights(u8)` with `const` flags, `has()`, `remove()`, and a `const`
  per-square update mask (replaces `CASTLING_RIGHTS`).

**T2. `Bitboard` newtype** (`bitboard.rs`)
- `#[derive(Copy, Clone, PartialEq, Eq, Default)] struct Bitboard(u64)`.
- `BitAnd`, `BitOr`, `BitXor`, `Not` and `Shl`/`Shr` (plus the `*Assign` forms),
  all as `const fn` where possible.
- `contains(sq)`, `set`, `clear`, `count()`, `lsb() -> Option<Square>`, `is_empty()`.
- `impl Iterator` that pops the lowest bit, so code reads `for sq in bb { … }`.
  This replaces every `while bb != 0 { index_lsb… reset_bit! }` loop.
- `const` file and rank masks, and shift helpers (`north`, `south_east`, …) that
  mask out wraparound.
- `Debug` prints an 8×8 grid (replaces `print_bitboard`).

**T3. `Move` and `MoveList`** (`chess_move.rs`)
- `Move(u16)`: from (6 bits), to (6 bits), flags (4 bits): quiet, double push,
  castle K/Q, capture, en passant, 4 promotions, 4 promotion-captures.
  The moved and captured pieces are read from the board, not packed into the move.
- `Display` gives lowercase UCI form (fixes the `e7e8Q` bug).
- `Move::NULL` instead of `0` used as a magic value.
- `MoveList { moves: [Move; 256], len: usize }` with `push`, `iter`, `len`,
  and `Index`/`IndexMut`. Nothing is allocated on the heap per node.

Done when: unit tests cover Square/FEN-char round trips, Bitboard iteration
order, and Move encode/decode for every flag.

---

## Phase 2: Attack tables (replaces `init_*` and the mutable tables)

**T4. Leaper attacks**: `const fn`-generated `[Bitboard; 64]` tables for the
knight, king and pawn (per color), stored in `static` (not `static mut`) and
built at compile time.

**T5. Slider attacks with magics**
- Keep the magic numbers you already found, or use known ones.
- Use **fancy magics**: one shared attack table with a per-square offset
  (~107k entries in total, instead of 64×4096 + 64×512).
- Build at startup with `std::sync::LazyLock<SliderTables>` (safe, built once).
  A `build.rs` that generates the table is an alternative.
- API: `bishop_attacks(sq, occ)`, `rook_attacks(sq, occ)`, `queen_attacks(sq, occ)`.
- Keep the slow ray-walking functions as a test oracle.
- Optional, later: a `pext` path with a `cfg(target_feature = "bmi2")` gate. Skip
  it if it would need `unsafe`.

Done when: a test checks magic lookups against ray-walking for all 64 squares
with random occupancies.

**T6. Precomputed geometry**: `BETWEEN[a][b]` and `LINE[a][b]` bitboards.
Pin and check detection in T9 needs them.

---

## Phase 3: Position

**T7. Zobrist keys** (`zobrist.rs`): a `const fn` xorshift PRNG generates
`[[u64; 64]; 12]` piece keys, 16 castling keys, 8 en-passant **file** keys and a
side key, all at compile time. Keys are no longer built from 16-bit chunks.

**T8. `Position` struct and FEN**
```rust
#[derive(Clone)]
pub struct Position {
    by_type:  [Bitboard; 6],
    by_color: [Bitboard; 2],
    mailbox:  [Option<Piece>; 64],   // O(1) "what's on this square"
    side: Color,
    castling: CastlingRights,
    ep: Option<Square>,
    halfmove: u16,                   // 50-move rule (was missing)
    fullmove: u16,
    hash: u64,
    checkers: Bitboard,              // cached when the position is set
}
```
- `Position::from_fen(&str) -> Result<Self, FenError>`: tokenize with
  `split_ascii_whitespace`, never panic, and accept FENs with no move counters.
  Add `to_fen()` and `Display` (replaces `print_board`).
- Hash the en-passant square only when a capture is actually possible.
  Otherwise the same position gets different hashes and repetitions are missed.
- `debug_assert!` that the incrementally updated hash equals a from-scratch hash.

**T9. Making moves**
- Copy-make: `fn make_move(&self, m: Move) -> Position` (the struct is about 200
  bytes and `Copy`-friendly). It's simpler than unmake, and fast enough.
- Use helpers `put_piece`, `remove_piece` and `move_piece` that update the
  bitboards, mailbox and hash together.
- `make_null_move()` for null-move pruning.
- A `History` of `Vec<u64>` hashes, plus the index of the last irreversible move,
  owned by the game and search state rather than a global 1000-element table.

Done when: FEN round-trip tests pass, and making then copying back moves keeps
the hash consistent.

---

## Phase 4: Move generation and perft (correctness gate)

**T10. Legal move generator** (`movegen.rs`)
- Once per node, compute `checkers`, `pinned` (with `LINE`) and the check mask
  (`BETWEEN[king][checker] | checker`).
- Double check: generate king moves only.
- Pinned pieces may only move along `LINE[king][sq]`.
- King moves: test target squares with the king removed from the occupancy.
- En passant: run an explicit horizontal-pin and checker-capture test. (The old
  engine gets both cases wrong.)
- One generic function `generate<const KIND: GenKind>(&Position, &mut MoveList)`
  where `KIND` is `All`, `Captures` or `Quiets`. This replaces the duplicated
  white/black blocks: side differences become `Color` parameters
  (`pawn_push_dir`, `promo_rank`, …).
- Qsearch gets a real captures-only generator.

**T11. Perft**
- `perft(pos, depth)` with bulk counting at depth 1, and `divide` output.
- `tests/perft.rs`: the standard CPW positions (start, Kiwipete, positions 3–6)
  up to depth 5 or 6. Mark the deep ones `#[ignore]` and run them in release.
- Wire up `go perft N` in UCI later (T19).

Done when: **every perft number matches exactly.** Don't go further until it does.

---

## Phase 5: Evaluation

**T12. Tapered PeSTO evaluation** (`eval/`)
- `const` tables `[[i32; 64]; 6]` for middlegame and endgame, indexed by the
  white-relative square (black uses `sq.flip()`).
- Phase from piece counts (N=1, B=1, R=2, Q=4, max 24), blended continuously.
  The old 3-band switch is replaced.
- A `Score` type for packed mid/end values (or a struct) with `Add`/`Sub`.
- Later: update material and PST incrementally inside `put_piece` and
  `remove_piece`.

**T13. Pawn structure and piece terms**: doubled, isolated and passed pawns
(the masks become `const` tables), rook on open or semi-open file, bishop and
queen mobility, king shield. Each term is its own small function.

Done when: `tests/eval_symmetry.rs` checks that `eval(pos) == eval(mirrored(pos))`
over a set of FENs. This catches sign and flip bugs.

---

## Phase 6: Search

**T14. Transposition table** (`search/tt.rs`)
- `Vec<Entry>` with a power-of-two size set from MB (`setoption name Hash`).
- `Entry { key: u16 or u32 check, best_move: Move, score: i16, depth: u8,
  bound: Bound { Exact, Lower, Upper }, age: u8 }`.
- Replacement policy based on depth and age.
- Not cleared on `position`, only on `ucinewgame`, so results carry over between moves.
- Mate scores adjusted by ply when storing and loading.
- Stores the hash move (the old table had none).

**T15. Searcher core** (`search/mod.rs`)
```rust
pub struct Searcher<'a> {
    tt: &'a mut TranspositionTable,
    stop: Arc<AtomicBool>,
    limits: SearchLimits,
    clock: TimeManager,
    killers: [[Move; 2]; MAX_PLY],
    history: [[[i16; 64]; 64]; 2],   // butterfly [color][from][to], with gravity/clamp
    pv: PvTable,
    nodes: u64,
    stack: Vec<u64>,                 // repetition hashes
}
```
- Iterative deepening, and an aspiration window that **re-searches the same
  depth** when it fails.
- Negamax with PVS and fail-soft. Draw on repetition or the 50-move rule. Mate
  and stalemate come from an empty legal move list.
- `MAX_PLY` checks happen **before** any array index (fixes the `PV_LENGTH[64]` panic).
- Report the best move from the last **completed** iteration. Track it in a
  local variable, not by swapping global tables.

**T16. Move ordering** (`search/ordering.rs`)
- Score each move once into a parallel array, then pick the next best with a
  partial selection sort. Stop using `sort_by_key` with side effects.
- Order: hash move > good captures (MVV-LVA, later SEE) > killers > history.
- History uses the gravity formula or a clamp, so it can't overflow past the
  other buckets.

**T17. Quiescence and pruning**
- Qsearch with the captures-only generator, stand pat, and delta pruning. Skip
  stand pat when in check and search evasions instead.
- Check extension.
- Null-move pruning: not at PV nodes, not when in check, and not when the side
  to move has only pawns and king (zugzwang guard).
- LMR with a log-based reduction table. Reverse futility pruning can come later.

**T18. Time management** (`search/time.rs`)
- `std::time::Instant`, not `SystemTime`.
- `SearchLimits` built from `go`: depth, nodes, movetime, wtime/btime/winc/binc,
  movestogo, infinite.
- A soft limit (don't start a new iteration) and a hard limit (abort). Both are
  always capped at `remaining - overhead`, so the engine never plans to use more
  time than is on the clock.
- Check every N nodes with `stop.load(Relaxed)` or the clock.

Done when: `bench` (a fixed list of FENs at a fixed depth) prints a stable node
count, and mate-in-N test positions are found and reported correctly.

---

## Phase 7: UCI and threading (all FFI removed)

**T19. UCI layer** (`uci.rs`)
- **Input thread:** a `std::thread` reads `stdin().lines()` and sends each line
  over `mpsc::Sender<String>`. EOF sends `quit`, so the engine never spins.
  This is safe and portable, and replaces `libc` and `winapi`.
- **Main loop:** receive a line and parse it into an `enum Command { Uci, IsReady,
  Position{..}, Go(SearchLimits), Stop, Quit, SetOption{..}, NewGame, … }`.
  Parsing uses tokens, ignores unknown tokens, and returns `Result`.
  Bad input produces `info string error: …`, never a panic.
- **Search thread:** `go` spawns a thread that owns the search. `stop` sets the
  shared `AtomicBool`. `isready` is answered right away, even during a search.
  The thread is joined before the next `go`.
- Options: `Hash` and `Threads` (1 for now; leaves room for Lazy SMP).
- Output: `info depth seldepth score cp|mate nodes nps time hashfull pv …` with
  the correct mate distance formula. All debug output goes through `info string`.
- `go infinite` only sends `bestmove` after `stop`.
- Extra commands: `d` (board), `eval`, `go perft N`, `bench`.

Done when: the engine plays complete games in CuteChess or fastchess on Windows,
and `stop`, `isready` mid-search and `quit` all work.

---

## Phase 8: Verification and tuning

**T20. Regression tooling**
- A CI workflow (GitHub Actions) that runs fmt, clippy `-D warnings`, tests,
  release perft and the `bench` node count.
- A gauntlet against the **old** cheng with fastchess (SPRT). The rewrite should
  win clearly, both from the bug fixes and from search speed.

**T21. Strength improvements, one at a time and each SPRT-tested**: SEE for
capture ordering and qsearch pruning, futility and reverse futility pruning,
late move pruning, incremental eval, an improved time manager, and later Lazy SMP
on top of the shared TT, which is already `Sync`-friendly with atomic entries.

Status: all of these are implemented, and so is an optional neural network. Only
SEE in the quiescence search and the network have been confirmed by matches so far
(SEE by one that was stopped early). The rest passed the tests and solves tactical
puzzles at least as well as before, but its effect on strength isn't measured yet.

---

## Old code → new home (porting cheat sheet)

| Old (`src/main.rs`)                         | New                                   |
|---------------------------------------------|---------------------------------------|
| `static mut PIECE_BITBOARDS/OCCUPANCIES/…`  | `Position` fields                     |
| `set_bit!/get_bit!/reset_bit!`              | `Bitboard` methods                    |
| `encode_move!/get_move_*!`                  | `Move` methods                        |
| `copy_board/take_back`                      | `Position: Clone` copy-make           |
| `is_piece_pinned_absolute`, `is_king_in_check` | pin/check masks in `movegen`       |
| `HashMap<u64, TTEntry>`                     | `TranspositionTable` (fixed `Vec`)    |
| `KILLER_MOVES/HISTORY_MOVES/PV_*`           | `Searcher` fields                     |
| `STOPPED/QUIT/TIMESET/...`                  | `Arc<AtomicBool>` + `TimeManager`     |
| `input_waiting` (libc/winapi)               | stdin thread + `mpsc` channel         |
| `parse_fen` / regex                         | `Position::from_fen -> Result`        |
| `parse_go` / `parse_position`               | `Command` enum parser                 |
