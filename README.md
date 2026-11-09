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
