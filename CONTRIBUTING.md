# Contributing

Bug reports, fixes and new languages are welcome. English or Korean, both are fine. Code comments and most developer messages are in Korean; you do not have to write yours that way.

## Report a wrong or missing line

The most useful report is a small one:

1. A few lines of source that show the problem, with file names.
2. What you asked (`find`, `refs`, `trace`, ...) and the whole answer, `note:` lines included.
3. What the right answer is, with file and line.
4. The output of `code-lanes doctor`.

Leave out the `key=` part of the map address and any code you may not share.

## Build and test

You need a Rust toolchain (tested with 1.97), a C compiler, `git` and `python3`.

```sh
cargo build --release
cargo test --release --workspace
cargo test --release --manifest-path readers/rust/Cargo.toml
(cd readers/go && go test ./...)         # needs Go 1.26
cargo clippy --release --all-targets -- -D warnings
target/release/code-lanes-tsread check   # last line: fixtures 174, failed 0
```

The release profile optimizes across all crates, which makes every build slow. While you work, turn that off:

```sh
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
```

Tests that need a tool you do not have (`python3`, `node` with the packages of `readers/ts`, `php`, `ty`, rust-analyzer) check nothing and still count as passed; `cargo test --release --workspace -- --nocapture` shows the lines that name them.

## Where things are

| Folder | What |
|---|---|
| `engine/code-lanesd` | the map server: index, answers, map, page |
| `engine/code-lanes` | the command and the MCP server the assistant starts |
| `engine/code-lanes-hook` | the hook that adds map answers to searches |
| `engine/proto` | the texts an assistant reads: instructions and tool descriptions |
| `readers/tree-sitter` | the grammar reader for all languages |
| `readers/go`, `ts`, `py`, `rust` | type-aware readers for one language each |
| `readers/php` | follows PHP `include` and `require` paths; no type information |
| `readers/java` | a `javac` reader that needs a class path (`code-lanesd build --java-classpath`); the map server does not use it |
| `web` | the map page. Read [DESIGN.md](DESIGN.md) before you change it |
| `bench` | `screen_i18n.py`, which opens the map page in a browser and looks for untranslated or missing text |

## Fix or add a language

Each language is one folder in `readers/tree-sitter/queries`: `lang.json` (extensions and scoping rules), `tags.scm` (tree-sitter queries) and `fixture.txt` (a small example and the lines it must give). You can change them without a rebuild:

```sh
target/release/code-lanes-tsread --queries readers/tree-sitter/queries check lua
```

1. Put the case that is wrong into `fixture.txt` first and watch the check fail.
2. Change `tags.scm` or `lang.json` until it passes, then run `check` without a language name: a rule that helps one language must not break another.
3. Try it on a real repository. A fixture shows that a rule works, not that it is right.

A line that is wrong is worse than a line that is missing. When the grammar alone cannot tell which definition is meant, leave the line inferred (`?`).

A new grammar is a new dependency in `readers/tree-sitter/Cargo.toml`. It needs a license that allows redistribution; run `scripts/third_party.py` afterwards so its text is in `THIRD_PARTY_LICENSES.txt`.

## Pull requests

- One change per pull request, with a test that fails without it.
- Say what you ran and what came out. If something was not checked, say that too.
- Numbers in the documentation come from a measurement you can point to, never from an estimate.
- Contributions are taken under the same terms as the project: MIT or Apache-2.0, at the user's option.
