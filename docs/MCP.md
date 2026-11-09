# MCP server

`dbl-mcp` lets an AI model design binary circuits from NAND gates, check
them, simulate them and save them into a Digital Binary Logic project. It
speaks MCP over stdio and is built with
[FlyMCPRust](https://crates.io/crates/flymcprust).

## Build

```bash
cargo build --release -p dbl-mcp
```

The binary is `target/release/dbl-mcp` (`dbl-mcp.exe` on Windows).

## Connect a client

Create a project first, so saved chips have somewhere to go (or let the
model call `create_project`):

```bash
cargo run --release -p dbl-cli -- new "Laboratorio Binario"
```

**Claude Code** (user scope, so every session sees it)

```bash
claude mcp add -s user digital-binary-logic -- <repo>\target\release\dbl-mcp.exe --project "Laboratorio Binario"
```

**Claude Desktop** (`claude_desktop_config.json`)

```json
{
  "mcpServers": {
    "digital-binary-logic": {
      "command": "C:\\path\\to\\DigitalBinaryLogic\\target\\release\\dbl-mcp.exe",
      "args": ["--project", "Laboratorio Binario"]
    }
  }
}
```

`--project` is optional. It sets the project used when a tool call names
none; it can also be given in the `DBL_PROJECT` environment variable.
`--projects-dir` changes where projects are looked up (by default, the same
folder the app uses: `Documents\DigitalBinaryLogic\Projects`). Projects are
kept in `Documents`, not `%APPDATA%`, because Windows gives packaged apps
(such as an MSIX-installed AI client) a private copy of `AppData`.

## What the model gets

| Tool | Does |
| --- | --- |
| `list_chips` | Chips available to a circuit (built-ins and project chips), with pins in argument order |
| `check_circuit` | Compiles `.dbl` text without saving; returns every error with its line, or the pins of each chip |
| `truth_table` | Every input combination and the outputs (up to 9 input bits) |
| `verify_circuit` | Checks a rule such as `S + 256*COUT == X + Y + CIN` for every input combination (up to 20 input bits) and lists the failures |
| `test_circuit` | Runs input/expected-output cases in order on one simulation (state carries over, for sequential circuits). With `clock` set to the clock input, each case is one full clock cycle (0, 1, 0); `repeat` runs many cycles in one case |
| `save_circuit` | Saves the chips into the project and writes the source to `Circuits/` |
| `get_chip` | A project chip as `.dbl` text, ready to edit |
| `delete_chip` | Removes a project chip |
| `list_projects`, `create_project` | Projects |

| Resource | Content |
| --- | --- |
| `dbl://docs/format` | The [format reference](DBL-FORMAT.md) |
| `dbl://examples/gates` | NOT, AND, OR, XOR, MUX... from NAND |
| `dbl://examples/wide` | 4/8/16-bit gates, multiplexers, zero tests |
| `dbl://examples/arithmetic` | Adders, incrementers, a subtractor |
| `dbl://examples/storage` | Tested latches, flip-flop, registers and a counter |
| `dbl://docs/b8` | Spec, build plan and programs of the B8 computer |
| `dbl://examples/b8` | The B8 computer: ALU, control, processor, front panel |

The prompt `design_chip(goal)` walks the model through the workflow:
read the reference → list chips → write → check → test → save.

## Working with the app

`save_circuit` writes the source into the project's `Circuits/` folder. If the
app has that project open, it imports the chips within a second. Otherwise
they are in the library the next time the project opens.

## Updating the server

A client keeps the server process running. After rebuilding `dbl-mcp`, restart
the client (for the Claude app, quit and reopen it) so it starts the new
binary; until then, tool calls still run the old one. On Windows the build
cannot overwrite a running `dbl-mcp.exe`: rename it first (for example to
`dbl-mcp.old-HHMMSS.exe`; Windows allows renaming a running program) or stop
the client.

## Safety

- The model can only name projects inside the projects folder; paths are
  rejected.
- Sources are limited to 1 MiB, truth tables to 512 rows, rules to 20 input
  bits, test runs to 2000 cases and 200 000 clock cycles.
- Errors returned to the model never include file paths or system messages;
  details go to the server's log (stderr).
- Only `save_circuit`, `delete_chip` and `create_project` write files; they
  are marked as such for the client.
