A logic simulator where NAND is the only gate: build CPUs and 8-bit computers gate by gate, from the editor, the `.dbl` text format, or an AI model through MCP.

## Download

| System | File |
| --- | --- |
| Windows (x64) | `DigitalBinaryLogic-…-x86_64-pc-windows-msvc.zip` |
| Linux (x64) | `DigitalBinaryLogic-…-x86_64-unknown-linux-gnu.tar.gz` |
| macOS (Apple silicon) | `DigitalBinaryLogic-…-aarch64-apple-darwin.tar.gz` |

Each archive holds:

| Program | What it is |
| --- | --- |
| `digital-binary-logic` | the editor and simulator |
| `dbl` | the command line: check, tabulate, verify, import and export `.dbl` circuits |
| `dbl-mcp` | the MCP server for Claude Code, Claude Desktop or any MCP client |

plus `docs/` and `examples/` (the gate library and the B8 computer). `SHA256SUMS.txt` lists the checksums.

## Install

Unpack the archive anywhere and run `digital-binary-logic`. Projects are kept in `Documents/DigitalBinaryLogic/Projects` (Windows) or `~/.local/share/DigitalBinaryLogic/Projects`.

The programs are not signed:

- **Windows:** SmartScreen may warn on the first start: *More info → Run anyway*.
- **macOS:** remove the quarantine flag once: `xattr -dr com.apple.quarantine DigitalBinaryLogic-*`.

To try the example library, create a project and import the files in `examples/` in this order: `gates`, `wide`, `arithmetic`, `storage`, `b8` (MENU → Import .dbl…, or `dbl import examples/gates.dbl -p MyProject`).

## MCP server

```bash
claude mcp add -s user digital-binary-logic -- /path/to/dbl-mcp --project MyProject
```

See `docs/MCP.md` for Claude Desktop and other clients.
