# Digital Binary Logic

A binary sibling of [Digital Ternary Logic](https://github.com/charlesmmorais/DigitalTernaryLogic),
itself a Rust port of Sebastian Lague's
[Digital Logic Sim](https://github.com/SebLague/Digital-Logic-Sim).

Every wire carries bits, and the only logic gate is **NAND**. The aim is a
platform for building real CPUs, microcontrollers and 8-bit computers such
as an Altair 8800, gate by gate.

Pins are 1, 4, 8, 12 or 16 bits wide. A 16-bit pin addresses 64 KiB; a 12-bit
one, 4 KiB (a PDP-8, a program counter).

## Download

Ready-to-run builds for Windows, Linux and macOS (Apple silicon) are on the
[Releases](https://github.com/charlesmmorais/DigitalBinaryLogic/releases)
page: the editor (`digital-binary-logic`), the command line (`dbl`) and the
MCP server (`dbl-mcp`), with the docs and the example library.

## Build and run

```bash
cargo run --release -p dbl-app
```

## Releasing

Pushing a version tag builds every program for the three systems, runs the
tests, and publishes a GitHub release with the archives and their checksums
(`.github/workflows/release.yml`; the fixed part of the notes is
`.github/release-notes.md`):

```bash
git tag v0.1.0
git push origin v0.1.0
```

Bump `version` in the workspace `Cargo.toml` first when the version changes.

## Controls

| Action | How |
| --- | --- |
| Place a chip | click it in the bottom bar, then click the canvas (Shift keeps placing) |
| Find a chip | type part of its name in the bottom bar's search field, then click it or press Enter |
| Tidy the bottom bar | MENU → Organize Bottom Bar: imported chips are grouped by their `.dbl` file |
| Wire | click a pin, click to add bends, click the target pin (Shift: straight) |
| Branch a wire | click an existing wire |
| Toggle an input | click it; on a multi-bit pin, click the bit (most significant top left) |
| Press a BUTTON | hold the mouse on its face (drag its border to move it) |
| Type into a TERMINAL | click its screen, then type (Enter sends CR); Esc or a click elsewhere stops |
| Select / move | click or drag a box; drag to move (Ctrl snaps to the grid) |
| Delete | Delete / Backspace, or right-click → Delete |
| Undo / redo | Ctrl+Z / Ctrl+Y |
| Duplicate | Ctrl+D |
| Rotate | R (clockwise), Shift+R (counter-clockwise): the selection, or the chip being placed |
| Pin value | right-click a pin → unsigned, signed, hex or binary |
| Pin colour | right-click a pin → Colour; a chip's outputs: right-click it → Output colour |
| ROM contents | right-click a ROM → Edit contents (hex) |
| Import a `.dbl` file | MENU → Import .dbl… (copies it into `Circuits/` and imports it) |
| Export a chip as text | MENU → Export Chip as .dbl |
| Save chip | Ctrl+S |
| Pan / zoom | middle or right drag / mouse wheel |
| Menu | Esc or the MENU button |

Development self-check: `DBL_DEMO=1 DBL_SCREENSHOT=shot.bmp cargo run -p dbl-app`
opens a sample circuit, saves a screenshot and exits. Other development
variables: `DBL_OPEN=<project folder>` with `DBL_CHIP=<name>` opens a chip,
`DBL_SEARCH=<text>` fills the bottom-bar search, `DBL_SCREENSHOT_FRAME=<n>`
delays the screenshot, `DBL_WINDOW=1280x800` sets the window size, and
`DBL_DEMO_ROTATE` / `DBL_DEMO_PRESS` vary the demo. `DBL_CLOCK=<steps>` sets
the clock speed, and `DBL_PANEL` runs panel actions on the opened chip before
the window shows: `PIN=value` sets an input pin, a button's label presses it,
`wait=n` runs `n` clock cycles. The picture of B8 below was made with
`DBL_CHIP=B8 DBL_CLOCK=8 DBL_PANEL="reset examine DATA_SW=0x80 deposit … run wait=200"`.

On Windows a running `.exe` cannot be overwritten: close the app (and restart
the Claude app, which keeps `dbl-mcp` running), or rename the running `.exe`,
before `cargo build --release`.

## Engine

`crates/dbl-core` compiles a chip hierarchy into a flat netlist of NAND gates
and built-ins, run in dependency order: combinational logic settles in one
step, and only feedback loops (latches, flip-flops) take extra steps. Races
inside loops and conflicting drivers resolve at random, as in the original.

```bash
cargo run --release -p dbl-core --example throughput
```

32 rings of 1001 NAND inverters (32 032 gates, all in feedback loops) run at
about 64 µs per step (500 M gate evaluations per second), against 594 µs for
the same circuit on the Digital Ternary Logic engine.

Inside a feedback loop the operations are ordered depth-first from where
signals enter it, so only true feedback (inside latches, around registers)
waits for the next step. The B8 computer below settles within 8 steps of a
clock edge:

```bash
cargo run --release -p dbl-core --example b8_speed
```

| B8 | |
| --- | --- |
| Netlist | 1 895 NANDs, 226 other built-ins, 2 462 nets |
| Speed | about 225 000 steps/s on one core |
| With `clock: 8 steps` | about 14 000 clock cycles/s, 4 700 instructions/s |

(Measured on the development machine; numbers vary with the CPU.)

Projects are stored in `Documents/DigitalBinaryLogic/Projects` (Windows) or
`~/.local/share/DigitalBinaryLogic/Projects`; `DBL_PROJECTS_DIR` overrides it.

## Circuits as text (`.dbl`)

Chips can also be written as text, by hand or by an AI model:

```text
chip XOR
  in  A, B
  out OUT
  n = NAND(A, B)
  OUT = NAND(NAND(A, n), NAND(B, n))
end
```

The `dbl` command-line tool checks and simulates them without the app:

| Command | Does |
| --- | --- |
| `dbl check <file.dbl>` | validate files; print each chip's pins |
| `dbl table <file.dbl> [CHIP]` | truth table |
| `dbl verify <file.dbl> CHIP 'RULE'` | check a rule for every input combination |
| `dbl chips -p <project>` | chips you can use, with their pins |
| `dbl import <file.dbl> -p <project>` | save the chips into a project |
| `dbl export CHIP -p <project>` | a project chip as `.dbl` text |
| `dbl new <project>`, `dbl projects` | create and list projects |
| `dbl organize -p <project>` | group the bottom bar by `.dbl` file |

```bash
cargo run -p dbl-cli -- verify examples/gates.dbl MUX "OUT == select(SEL, B, A)"
```

Full reference, written to be handed to an AI: [docs/DBL-FORMAT.md](docs/DBL-FORMAT.md).

## Example library

| File | Chips |
| --- | --- |
| [`examples/gates.dbl`](examples/gates.dbl) | NOT, AND, OR, NOR, XOR, XNOR, AND3, OR3, MUX, DEMUX |
| [`examples/wide.dbl`](examples/wide.dbl) | NOT/AND/OR/XOR on 4 and 8 bits, MUX4/8/12/16, MUX4_8, ZERO4/8 |
| [`examples/arithmetic.dbl`](examples/arithmetic.dbl) | HALF_ADD, FULL_ADD, ADD4/8/16, INC4/8/12/16, SUB8 |
| [`examples/storage.dbl`](examples/storage.dbl) | SR_LATCH, D_LATCH, DFF, REG1/4/8/12/16, COUNTER12, COUNTER16 |
| [`examples/b8.dbl`](examples/b8.dbl) | DEC2, DEC4, HEX7, ALU8, CONTROL, ONESHOT, B8_CORE, B8_SYS, HEX2, B8 |

Each file builds on the ones above it; import them in this order.

## B8: an 8-bit computer from NAND gates

B8 is a small accumulator machine with 256 bytes of memory and an
Altair-like front panel: set the switches, DEPOSIT a program byte by byte,
EXAMINE 0, RUN. Specification, build plan and programs:
[docs/B8.md](docs/B8.md).

![B8 after running the HELLO program keyed in from its panel](docs/b8-panel.png)

Every chip was tested before the next used it: `verify_circuit` over all
inputs for the combinational ones (the ALU over all 1 048 576), clocked test
cases for the rest, and the whole computer against a reference model of the
specification (`crates/dbl-core/tests/b8.rs`, `crates/dbl-mcp/tests/b8.rs`).

## MCP server

`dbl-mcp` lets an AI model (Claude Code, Claude Desktop or any MCP client)
design circuits, check them, run truth tables, rules and test cases, and save
them into a project. See [docs/MCP.md](docs/MCP.md) for setup.

```bash
cargo build --release -p dbl-mcp
claude mcp add -s user digital-binary-logic -- <path>/target/release/dbl-mcp --project MyProject
```

## Built-in chips

| Group | Chips |
| --- | --- |
| Basic | `NAND`, `3-STATE BUFFER` (1 bit), `3-STATE-4`, `3-STATE-8`, `3-STATE-12`, `3-STATE-16`, `CLOCK`, `PULSE` |
| In/out | `IN-1/4/8/12/16`, `OUT-1/4/8/12/16`, `KEY`, `BUTTON` |
| Merge/split | `1-4BIT`, `1-8BIT`, `4-8BIT`, `4-16BIT`, `8-16BIT`, `4-1BIT`, `8-1BIT`, `8-4BIT`, `16-4BIT`, `16-8BIT`, and for 12 bits `1-12BIT`, `4-12BIT`, `8-12BIT`, `12-16BIT`, `12-1BIT`, `12-4BIT`, `12-8BIT`, `16-12BIT` |
| Memory | `RAM-64K` (64 KiB, writes on the clock's rising edge), `ROM-64K`, `ROM 256×16` |
| Display | `LED`, `7-SEGMENT`, `RGB DISPLAY` (64×64, 4 bits per channel), `TERMINAL` (40×16 text, with a key queue) |
| Bus | `BUS-1/4/8/12/16` |

## License

MIT. Based on Digital Logic Sim, Copyright (c) 2025 Sebastian Lague
(see `LICENSE-DLS`).
