# Digital Binary Logic

A binary sibling of [Digital Ternary Logic](https://github.com/charlesmmorais/DigitalTernaryLogic),
itself a Rust port of Sebastian Lague's
[Digital Logic Sim](https://github.com/SebLague/Digital-Logic-Sim).

Every wire carries bits, and the only logic gate is **NAND**. The aim is a
platform for building real CPUs, microcontrollers and 8-bit computers such
as an Altair 8800, gate by gate.

Pins are 1, 4, 8 or 16 bits wide. A 16-bit pin addresses 64 KiB.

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
