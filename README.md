# Digital Binary Logic

A binary sibling of [Digital Ternary Logic](https://github.com/charlesmmorais/DigitalTernaryLogic),
itself a Rust port of Sebastian Lague's
[Digital Logic Sim](https://github.com/SebLague/Digital-Logic-Sim).

Every wire carries bits, and the only logic gate is **NAND**. The aim is a
platform for building real CPUs, microcontrollers and 8-bit computers such
as an Altair 8800, gate by gate.

Pins are 1, 4, 8 or 16 bits wide. A 16-bit pin addresses 64 KiB.

## Run

```bash
cargo run --release -p dbl-app
```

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
`DBL_DEMO_ROTATE` / `DBL_DEMO_PRESS` vary the demo.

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
| [`examples/wide.dbl`](examples/wide.dbl) | NOT/AND/OR/XOR on 4 and 8 bits, MUX4/8/16, ZERO4/8 |
| [`examples/arithmetic.dbl`](examples/arithmetic.dbl) | HALF_ADD, FULL_ADD, ADD4/8/16, INC4/8/16, SUB8 |
| [`examples/storage.dbl`](examples/storage.dbl) | SR_LATCH, D_LATCH, DFF, REG1/4/8/16, COUNTER16 |

Each file builds on the ones above it; import them in this order.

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
| Basic | `NAND`, `3-STATE BUFFER` (1 bit), `3-STATE-4`, `3-STATE-8`, `3-STATE-16`, `CLOCK`, `PULSE` |
| In/out | `IN-1/4/8/16`, `OUT-1/4/8/16`, `KEY`, `BUTTON` |
| Merge/split | `1-4BIT`, `1-8BIT`, `4-8BIT`, `4-16BIT`, `8-16BIT`, `4-1BIT`, `8-1BIT`, `8-4BIT`, `16-4BIT`, `16-8BIT` |
| Memory | `RAM-64K` (64 KiB, writes on the clock's rising edge), `ROM-64K`, `ROM 256×16` |
| Display | `LED`, `7-SEGMENT`, `RGB DISPLAY` (64×64, 4 bits per channel), `TERMINAL` (40×16 text, with a key queue) |
| Bus | `BUS-1/4/8/16` |

## License

MIT. Based on Digital Logic Sim, Copyright (c) 2025 Sebastian Lague
(see `LICENSE-DLS`).
