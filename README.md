# Cheng (rewrite)

A UCI chess engine written in safe Rust.

> **This is a complete rewrite of the original [Cheng](https://github.com/RamezEssam/cheng).**
> The original mirrored an educational C engine, with global mutable state and
> `unsafe` throughout. This version keeps its ideas, piece-square tables and magic
> numbers, and rebuilds everything else from scratch.

In a 200-game match at 8 seconds + 0.08 per move, the rewrite beat the original
with **191 wins, 8 draws and 1 loss**.

## What's new compared with the original

### Design

- No `unsafe` code, enforced by the compiler, and no dependencies. The original
  needed `libc`, `winapi` and `regex`.
- Split into small modules instead of one 4,500-line file, and usable as a library.
- No global state: the position, search and transposition table are ordinary values.
- Lookup tables are built at compile time, or safely on first use.

### Move generation

- About 7 times faster in perft: 150 million positions per second instead of 21
  million on the same PC.
- Pins and checks are worked out once per position instead of for every move.
- Moves take 2 bytes, and move lists need no memory allocation.
- Exact on all seven standard perft positions, 777 million positions in total.
- Can generate only captures and promotions, for the quiescence search.

### Search

- Aspiration windows that search the same depth again when they fail. The original
  skipped that depth.
- A transposition table with a fixed size, which stores the best move and is kept
  between moves. The original's grew without limit and was cleared before every move.
- Any number of threads, which share the transposition table.
- Static exchange evaluation, to skip captures that lose material or try them last.
- Reverse futility, futility and late move pruning near the end of each line.
- Delta pruning in the quiescence search, which also looks at every way out of check.
- Late move reductions that grow with depth and move number, instead of always
  one ply.
- Null-move pruning with protection against zugzwang: with only one piece left, a
  normal search has to confirm the result.
- Better move ordering: the stored best move first, and history scores that are
  bounded and also count failures.
- Draws by the 50-move rule and insufficient material, not only by repetition.

### Evaluation

- A smooth transition from middlegame to endgame over the whole game. The original
  could jump when a trade crossed one of its two phase limits.
- Knows typical drawish endings: the wrong-coloured bishop with a rook pawn, and
  bishops on opposite colours, with or without rooks.
- Piece values and placement are updated with each move instead of added up again.

- Optional evaluation by a neural network, see [below](#neural-network).

### Time management

- Never plans to use more time than is left on the clock.
- Supports limits by depth, nodes, time per move and game clock, in any order.
- Plays forced moves at once when a clock is running.
- Takes more time when the best move has just changed or the score is falling, and
  less when the choice is clear.

### UCI

- Reads commands while searching, so `stop`, `isready` and `quit` always work.
- Bad input is reported instead of crashing the engine.
- `Hash` option for the size of the transposition table, and `Threads` for the
  number of threads.
- Full search information: selective depth, speed, time and table usage.
- Extra commands: `d`, `eval`, `bench` and `go perft <depth>`.

### Bugs of the original that are fixed

- Illegal en passant captures that exposed the king, and missing ones that would
  have answered a check.
- White promotions sent as `e7e8Q` instead of `e7e8q`, which loses the game.
- `stop` was ignored on Windows when running under a GUI.
- Commands that arrived during a search were lost.
- Crashes caused by a sort key that changed while sorting, with newer Rust versions.
- Possible crash when searching 64 plies deep.
- Repetitions were missed in games that started from a FEN.
- Losing on time with little time left and a large increment.
- The engine kept running at full load after the GUI had closed.
- Wrong distance for "being mated in N".

### Testing

- More than 300 automated tests, including some that run the real program through
  pipes like a GUI does.
- GitHub checks on Linux and Windows, set up in `.github/workflows`.
- A match script and 1,000 balanced openings, to measure whether a change really
  makes the engine stronger.

## Build and run

Install [Rust](https://www.rust-lang.org/) (developed with 1.99.1), then run this
in the project folder:

```bash
cargo build --release
```

Add `target/release/cheng` (`cheng.exe` on Windows) as a UCI engine in a GUI such
as [CuteChess](https://github.com/cutechess/cutechess) or
[Arena](http://www.playwitharena.de/).

Builds use everything the processor of your PC can do, so they may not run on other
PCs. Remove the setting in `.cargo/config.toml` to change that.

## Neural network

By default Cheng uses its own hand-written evaluation. It can also use the neural
network of Stockfish 13, which is **not part of this project**. To switch it on:

1. Download
   [nn-62ef826d1a6d.nnue](https://github.com/official-stockfish/networks/raw/master/nn-62ef826d1a6d.nnue)
   (21 MB) into a folder called `networks`.
2. Set these UCI options:

| Option | Default | Meaning |
|---|---|---|
| `Use NNUE` | `false` | `true` evaluates with the network |
| `EvalFile` | `networks/nn-62ef826d1a6d.nnue` | the file, seen from the current folder or the program's folder |

If the file is missing or of another design, the engine says so and keeps using its
own evaluation. Networks of Stockfish 12 have the same design and work too, newer
ones don't.

In this mode the knowledge about positions is Stockfish's, not Cheng's. Please say
so when you publish results.

## Development

```bash
cargo test                                          # all regular tests
cargo test --release --test perft -- --ignored      # the deep perft test
cargo run --release -- bench                        # fixed workload
```

`bench` always visits the same number of positions, recorded in
[bench-nodes.txt](bench-nodes.txt). If a pure speedup changes that number, it's a
bug. If the search or evaluation was meant to change, update the file.

To find out whether a change helps, put
[fastchess](https://github.com/Disservin/fastchess) in `tools/bin`, save a build from
before the change there as well, and run this in PowerShell:

```powershell
tools\match.ps1 -Old tools\bin\before.exe -Sprt
```

[ROADMAP.md](ROADMAP.md) has the plan behind the rewrite.

## Not supported yet

- Pondering (thinking during the opponent's turn)
- Opening books, endgame tablebases and Chess960

## Credits

- The original [Cheng](https://github.com/RamezEssam/cheng) by Ramez Essam, inspired
  by the BBC engine by Code Monkey King
  ([YouTube channel](https://www.youtube.com/@chessprogramming591))
- The PeSTO piece-square tables by Ronald Friederich
- The optional neural network by the
  [Stockfish](https://github.com/official-stockfish/Stockfish) developers, and the
  NNUE design by Yu Nasu

## License

GNU General Public License v3, like the original. See its
[license file](https://github.com/RamezEssam/cheng/blob/main/LICENCE.txt).
