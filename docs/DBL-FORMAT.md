# The `.dbl` circuit format

`.dbl` is a plain-text way to describe chips for **Digital Binary Logic**. It
is meant to be written by people and by AI models. A `.dbl` file holds logic
only: ids, positions, sizes and wire paths are generated when it is imported.

This document is the complete reference. If you are an AI model asked to build
a circuit, read it all, write a `.dbl` file, then check and test it with the
MCP tools `check_circuit` and `truth_table` / `verify_circuit` /
`test_circuit` (or the `dbl` command line, see [Workflow](#7-workflow)) and
fix what they report.

## 1. Values

Every wire carries **bits**. A pin carries 1, 4, 8, 12 or 16 bits:

| Width | Values | Typical use |
| --- | --- | --- |
| 1 | 0, 1 | a control line |
| 4 | 0 … 15 | a nibble, a hex digit |
| 8 | 0 … 255 | a byte, a data bus |
| 12 | 0 … 4095 | a 4 KiB address (a PDP-8 word), a program counter |
| 16 | 0 … 65535 | an address (64 KiB) |

In a multi-bit value, bit 0 is the least significant. Values are unsigned;
two's complement is up to the logic (and `signed()` in rules).

A pin with no driver is *disconnected* (shown `z`). Gates read a
disconnected input as `0`.

Enable, write, reset and clock inputs act on `1`. Keys and buttons give `1`
while held. `CLOCK` is a square wave: low, then high, each for the project's
steps per tick.

## 2. The gate

There is one logic gate, **NAND**: `OUT` is 0 only when both `A` and `B`
are 1. Everything else is built from it.

```text
A  B | NAND
0  0 |  1
0  1 |  1
1  0 |  1
1  1 |  0
```

[`examples/gates.dbl`](../examples/gates.dbl) builds NOT, AND, OR, NOR, XOR,
XNOR, MUX and DEMUX; build on those rather than starting from NAND every time.

## 3. File structure

A file contains one or more chips. Later chips may use earlier ones, and any
chip already in the project.

```text
# comment (also: // comment)
chip NAME
  colour 4caf7a          # optional, 6 hex digits
  in  A, B, DATA:8       # inputs; ":4" / ":8" / ":12" / ":16" sets the width (default 1)
  out SUM, CARRY         # outputs
  ...statements...
end
```

- Names are case-sensitive for signals and case-insensitive for chips. Chip and
  pin names are stored in upper case.
- A name that is not a plain identifier (letters, digits, `_`) must be quoted:
  `"PIXEL IN"`, `"OUT 2"`, `"3-STATE BUFFER"`.
- Statements end at the end of the line. Inside `( )` and `[ ]` you may break
  lines freely.

## 4. Statements

| Statement | Meaning |
| --- | --- |
| `name = CHIP(args)` | Place a chip and call it `name` |
| `name = signal` | Give a signal another name (an alias) |
| `name = 0x3F` | Name a constant |
| `OUT = expr` | Drive output `OUT` with `expr` |
| `CHIP(args)` | Place a chip whose outputs you do not need (e.g. a display) |
| `wire signal -> target` | Extra wire; `target` is an output or `chip.INPUT` |

`expr` is a signal, a constant or a chip call. Calls nest:
`OUT = NOT(NAND(A, B))`.

### Signals

| Form | Meaning |
| --- | --- |
| `A` | input `A`, an alias, or the **only** output of chip `A` |
| `h.S` | output `S` of chip `h` |
| `h."OUT 2"` | quoted output name |
| `h.0` | output by position (0 = first) |

A nested call (`AND(NOT(A), B)`) must have exactly one output. For chips with
several outputs, name the chip and pick the pin: `h = HALF_ADD(A, B)` then `h.S`.

**Outputs cannot be read** inside the chip. Compute the value under a name,
then assign it: `q = ...` then `Q = q`.

**Order does not matter**: a name may be used before the line that defines it.
That is how feedback loops (latches, memory) are written:

```text
q  = NAND(S, nq)     # q and nq feed each other
nq = NAND(R, q)
Q  = q
```

### Arguments

Arguments are positional, in the order of the chip's input pins (see
`list_chips` or `dbl chips`), or named with `PIN=signal`. `_` leaves an input
unconnected.

```text
b = "3-STATE-8"(DATA, EN)                 # positional
b = TRISTATE8(IN=DATA, ENABLE=EN)         # named (TRISTATE8 is an alias)
r = RAM(ADDR, DATA, WRITE=W, CLOCK=CLK)   # RESET left unconnected
```

Widths must match exactly. Use the split and merge chips to change width.

### Constants

Numbers are decimal, hex (`0x3F`) or binary (`0b1010`); `_` may separate
digits (`0b1010_0101`). A constant takes its width from where it goes: an
input of a chip, an output, a `wire` target. Where nothing gives it a width
(a named constant used in several places is fine: each use decides), write
it: `0x3F:8`, `5:4`, `0x200:12`. The constants `0` and `1` alone are one bit.

```text
OUT  = 0x3C                  # 8 bits if OUT is 8 bits
sum  = ADD8(X, 1, 0)         # 1 is 8 bits here (ADD8's Y), 0 is 1 bit (CIN)
mask = 0xF0:8
```

Constants are built from NAND gates (a NAND with no inputs gives 1) and merge
chips, once per value per chip.

### Options

Some chips take settings after `with`:

| Chip | Option | Example |
| --- | --- | --- |
| `KEY` | `key=<letter or digit>` | `k = KEY() with key=A` |
| `PULSE` | `width=<steps 1..10000>` | `p = PULSE(T) with width=20` |
| `ROM-64K` | `data=[bytes]` (up to 65536, 0..255; -128..-1 as two's complement) | `r = ROM(ADDR) with data=[0x3E, 0x05, 0x76]` |
| `ROM 256×16` | `data=[words]` (up to 256, 0..65535) | `m = ROM16(OP) with data=[0x8001, 0x0042]` |

### Multiple drivers

Several wires may drive the same input (use `wire`). Normally only one should
be connected at a time, through three-state buffers (a shared data bus); real
conflicts resolve at random to OR or AND of the drivers each step.

### Memory and clocks

- **Start-up:** a feedback loop starts with every gate output at 0, then
  settles; which way a symmetric latch falls is random. Give registers a
  reset, or load them before use.
- **Latches are transparent:** while a D latch is enabled it follows its
  input.
- **Edge-triggered registers:** the usual master-slave D flip-flop (two D
  latches, the master open while `CLK` is 0, the slave while it is 1) takes
  its input when `CLK` rises. [`examples/storage.dbl`](../examples/storage.dbl)
  has tested latches, flip-flops and registers.
- **Memories next to registers:** the simulator has no gate delays, so a RAM
  (or display, or terminal) clocked by the same edge as the registers may
  see their new values. Clock memories with `NOT(CLK)`: they then write in
  the middle of the cycle, once the registers have settled.
  [`examples/b8.dbl`](../examples/b8.dbl) does this.
- To test a clocked chip, call `test_circuit` with `clock` set to its clock
  input: each case is then one full cycle (0, then 1, then back to 0), with
  the inputs applied while the clock is 0.

## 5. Built-in chips

Inputs and outputs in pin order. `:4`/`:8`/`:16` give the width; other pins
are 1 bit. Aliases in parentheses.

| Chip | Inputs | Outputs | Notes |
| --- | --- | --- | --- |
| `NAND` | `A`, `B` | `OUT` | the only gate |
| `"3-STATE BUFFER"` (`TRISTATE`) | `IN`, `ENABLE` | `OUT` | passes IN when ENABLE = 1, else disconnected |
| `3-STATE-4/8/12/16` (`TRISTATE4/8/12/16`) | `IN:n`, `ENABLE` | `OUT:n` | the same, n bits wide |
| `CLOCK` | — | `CLK` | square wave (speed set in the app); 0 while stopped |
| `PULSE` | `IN` | `PULSE` | 1 for `width` steps after IN rises to 1, else 0 |
| `KEY` | — | `OUT` | 1 while the key is held |
| `BUTTON` | — | `OUT` | 1 while the mouse holds it down; shown on the chip's face. Stays 0 in `truth_table` / `test_circuit`: test with an input pin instead |
| `RAM-64K` (`RAM`) | `ADDRESS:16`, `DATA:8`, `WRITE`, `RESET`, `CLOCK` | `OUT:8` | 65536 bytes; writes (or clears all, on RESET) when CLOCK rises; OUT always shows the addressed byte; starts with random contents |
| `ROM-64K` (`ROM`) | `ADDRESS:16` | `OUT:8` | 65536 bytes from `data=` |
| `"ROM 256×16"` (`ROM16`) | `ADDRESS:8` | `OUT:16` | 256 words, e.g. microcode |
| `4-1BIT` | `IN:4` | `"OUT 3"` … `"OUT 0"` | split; `"OUT 0"` is bit 0 |
| `8-1BIT` | `IN:8` | `"OUT 7"` … `"OUT 0"` | split |
| `8-4BIT` | `IN:8` | `"OUT 1":4`, `"OUT 0":4` | split; `"OUT 1"` = high nibble |
| `16-4BIT` | `IN:16` | `"OUT 3":4` … `"OUT 0":4` | split |
| `16-8BIT` | `IN:16` | `"OUT 1":8`, `"OUT 0":8` | split; `"OUT 1"` = high byte |
| `12-1BIT` | `IN:12` | `"OUT 11"` … `"OUT 0"` | split |
| `12-4BIT` | `IN:12` | `"OUT 2":4` … `"OUT 0":4` | split; `"OUT 2"` = high nibble |
| `12-8BIT` | `IN:12` | `"OUT 1":4`, `"OUT 0":8` | split: high nibble, low byte |
| `16-12BIT` | `IN:16` | `"OUT 1":4`, `"OUT 0":12` | split: high nibble, low 12 bits |
| `1-4BIT` | `"IN 3"` … `"IN 0"` | `OUT:4` | merge; first argument is the top bit |
| `1-8BIT` | `"IN 7"` … `"IN 0"` | `OUT:8` | merge |
| `4-8BIT` | `"IN 1":4`, `"IN 0":4` | `OUT:8` | merge; first argument is the high nibble |
| `4-16BIT` | `"IN 3":4` … `"IN 0":4` | `OUT:16` | merge |
| `8-16BIT` | `"IN 1":8`, `"IN 0":8` | `OUT:16` | merge; first argument is the high byte |
| `1-12BIT` | `"IN 11"` … `"IN 0"` | `OUT:12` | merge |
| `4-12BIT` | `"IN 2":4` … `"IN 0":4` | `OUT:12` | merge; first argument is the high nibble |
| `8-12BIT` | `"IN 1":4`, `"IN 0":8` | `OUT:12` | merge: high nibble, low byte |
| `12-16BIT` | `"IN 1":4`, `"IN 0":12` | `OUT:16` | merge: e.g. `12-16BIT(0, PC)` puts a 12-bit address on a 16-bit bus |
| `LED` | `IN` | — | lit at 1 |
| `7-SEGMENT` (`SEG7`) | `A` … `G` | — | segments a–g, lit at 1 |
| `"RGB DISPLAY"` (`RGB_DISPLAY`) | `ADDRESS:16`, `RED:4`, `GREEN:4`, `BLUE:4`, `RESET`, `WRITE`, `REFRESH`, `CLOCK` | `"R OUT":4`, `"G OUT":4`, `"B OUT":4` | 64×64 pixels |
| `TERMINAL` (`TTY`) | `DATA:8`, `WRITE`, `READ`, `RESET`, `CLOCK` | `KEY:8`, `READY` | 40×16 text screen and a keyboard queue |

**RGB display.** `ADDRESS` is `X + 64·Y` (the low 6 bits are the column, the
next 6 the row, 0 at the **top**; the top 4 bits are ignored).
`WRITE` stores the colour into a hidden buffer and `REFRESH` copies that
buffer to the screen, both when `CLOCK` rises. Pixels start black.

**Terminal.** When `CLOCK` rises: with `WRITE` = 1 the byte on `DATA` is
printed (printable ASCII; `\r` returns, `\n` goes down a line, 8 erases
back, 12 clears the screen; the screen scrolls); with `READ` = 1 the oldest
key in the queue is removed. `KEY` shows the oldest typed key and `READY` is
1 while the queue is not empty (up to 32 keys). `RESET` clears the screen and
the queue. In the app, click the terminal and type.

Displays used inside a chip are shown on that chip's body automatically.
Buses and the `IN-n`/`OUT-n` pin chips belong to the editor and cannot be used
in text (declare pins with `in`/`out`).

## 6. Example

The file [`examples/arithmetic.dbl`](../examples/arithmetic.dbl) builds
adders on top of the gates. Its core:

```text
chip HALF_ADD
  in  A, B
  out S, C
  S = XOR(A, B)
  C = AND(A, B)
end

chip FULL_ADD
  in  A, B, CIN
  out S, COUT
  h1 = HALF_ADD(A, B)
  h2 = HALF_ADD(h1.S, CIN)
  S = h2.S
  COUT = OR(h1.C, h2.C)
end
```

## 7. Workflow

The same steps are available as MCP tools (server `dbl-mcp`) and as the `dbl`
command line:

| Step | MCP tool | Command line |
| --- | --- | --- |
| What can I use? | `list_chips` | `dbl chips -p MyProject` |
| Validate | `check_circuit` | `dbl check adder.dbl -p MyProject` |
| All input combinations | `truth_table` | `dbl table adder.dbl FULL_ADD` |
| A rule for every input combination | `verify_circuit` | `dbl verify adder.dbl ADD8 "S + 256*COUT == X + Y + CIN"` |
| Chosen cases, sequential circuits | `test_circuit` | — |
| Save into the project | `save_circuit` | `dbl import adder.dbl -p MyProject` |
| A project chip as text | `get_chip` | `dbl export FULL_ADD -p MyProject` |
| Projects | `list_projects`, `create_project` | `dbl projects`, `dbl new MyProject` |

Errors look like `adder.dbl:12: error: width mismatch: …` and say how to fix
the problem.

**With the app open**, use MENU → Import .dbl… to pick a file anywhere, or
save the file into the project's `Circuits/` folder (MENU → Open Circuits
Folder). The app compiles it within a second and adds the chips to the
library and bottom bar. If the file has errors, a window lists them; fix the
file and save again.

A file is re-imported only when it changes, and re-importing replaces the
chips it defines, including any layout changes made in the editor. Pins keep
their ids when a chip is re-imported (they are matched by name), so chips
that use it stay wired even if pins are added. A file with one chip appears in
the bottom bar's CIRCUITS group; a file with several chips gets a group named
after the file.

## 8. Rules for `verify_circuit`

`verify_circuit` (and `dbl verify`) checks a combinational chip against a
rule for **every** input combination, up to 20 input bits (1 048 576
combinations), and reports how many fail plus up to 20 examples spread over
them.

A rule compares two integer expressions over pin names with `==`, `!=`, `<`,
`<=`, `>` or `>=`. Separate several rules with `;`: all must hold. Pin values
are unsigned. Quote pin names with spaces: `"OUT 2"`. Numbers may be decimal,
`0x` hex or `0b` binary.

Operators, loosest first: `|`, `^`, `&`, `<<` `>>`, `+` `-`, `*` `/` `%`,
then unary `-`, `~` (bitwise not) and `!` (1 if zero, else 0). Inside
parentheses a comparison is a value, 1 if true and 0 if not:
`BORROW == (X < Y)`.

| Function | Value |
| --- | --- |
| `wrap(x, n)` | `x` modulo 2^n (overflow, as the hardware does) |
| `bit(x, i)` | bit `i` of `x` (0 = least significant) |
| `bits(x, lo, n)` | `n` bits of `x` starting at bit `lo` |
| `signed(x, n)` | `x` read as an `n`-bit two's-complement number |
| `ones(x)` | number of 1 bits (parity: `ones(x) % 2`) |
| `select(c, a, b)` | `a` if `c` is not 0, else `b` |
| `min(a, b, ...)`, `max(a, b, ...)`, `abs(x)` | as usual |

| Chip | Rule |
| --- | --- |
| adder | `S + 256*COUT == X + Y + CIN` |
| incrementer | `Y == wrap(X + 1, 8)` |
| 2-way mux | `OUT == select(SEL, B, A)` |
| equality | `E == (X == Y)` |
| subtractor | `D == wrap(X - Y, 8); BORROW == (X < Y)` |
| zero and parity flags | `Z == (R == 0); P == 1 - ones(R) % 2` |

## 9. Grammar

```text
file      = { chip } ;
chip      = "chip" NAME NL { stmt NL } "end" NL ;
stmt      = ("in" | "out") port { "," port }
          | "colour" HEX6
          | "wire" expr "->" signal
          | NAME "=" expr [ options ]
          | call [ options ] ;
port      = NAME [ ":" ("1" | "4" | "8" | "12" | "16") ] ;
expr      = call | signal | constant ;
call      = CHIPNAME "(" [ arg { "," arg } ] ")" ;
arg       = [ NAME "=" ] ( expr | "_" ) ;
signal    = NAME [ "." ( NAME | INDEX ) ] ;
constant  = NUMBER [ ":" ("1" | "4" | "8" | "12" | "16") ] ;
NUMBER    = decimal | "0x" hex | "0b" binary ;
options   = "with" option { "," option } ;
option    = NAME "=" ( NAME | INTEGER | "[" [ INTEGER { "," INTEGER } ] "]" ) ;
NAME      = identifier | '"' text '"' ;
CHIPNAME  = NAME | word with '-' such as RAM-64K, 8-16BIT ;
```
