# code-lanes

[한국어](README.ko.md)

code-lanes builds a call and dependency map of a local Git repository, drawn as lanes you read from left to right, and hands it to your coding assistant over MCP, so "where is X defined, who calls it, what breaks if I change this file" is answered from the map with file and line instead of by searching text. It is for people who work with Claude Code, Codex CLI, Gemini CLI or OpenCode on real repositories and want the assistant to look at the map first; the same map opens in your browser on your own machine. It reads [174 languages and file formats](#languages) out of the box.

![Map of Gotify: eight stages from the web form to the browser, two of its four lanes, and where the code runs](docs/map-gotify.png)

The map page for [Gotify](https://github.com/gotify/server), two of its four lanes. A coding assistant wrote it by following [step 10](#for-your-ai-follow-these-steps-in-order) below: it chose the stages and names, and every line is a call code-lanes found in the code or a step the assistant added with the source line that proves it. A second assistant then checked 143 statements of the map against the code and found 4 wrong; they are corrected here. Before step 10 the page shows a draft with folder names.

Linux only. Built and tested on x86_64; the executables need glibc 2.34 or newer. Everything runs locally: one small server per user, a Unix socket for the assistant, a `127.0.0.1` page for the browser. Nothing is uploaded, nothing is downloaded unless you allow `cargo` and `rustup` to, and your project code is read, never run.

## Install

1. Download `code-lanes-<version>-linux-x86_64.tar.gz` and its `.sha256` file from the Releases page of this repository, check it, and unpack it in a folder you own, for example `/home/you`. It creates `code-lanes/`; keep the folders in it together:

   ```sh
   sha256sum -c code-lanes-<version>-linux-x86_64.tar.gz.sha256 && tar -xzf code-lanes-<version>-linux-x86_64.tar.gz -C /home/you
   ```

   ```
   code-lanes/
     bin/      code-lanes  code-lanesd  code-lanes-hook  code-lanes-tsread  code-lanes-golite  code-lanes-rsyn  go-std/
     web/      the map page
     readers/  optional extra readers that resolve more calls in a few languages; all 174 languages are read without them, see Languages
   ```

   `code-lanes`, `code-lanesd` and `code-lanes-hook` must stay in one folder. The server finds `web/` and `readers/` by looking in the folders above the executable, so do not rename them.

2. Put `bin/` on your `PATH`:

   ```sh
   export PATH="/home/you/code-lanes/bin:$PATH"  # add this line to your shell profile
   ```

   A symlink in a folder that is already on your `PATH` also works (`ln -s /home/you/code-lanes/bin/code-lanes ~/.local/bin/code-lanes`); the executables are still found next to the real file.

3. Register code-lanes with your assistant. Preview first, then do it. This example is Claude Code at user scope with MCP only (no hooks):

   ```sh
   code-lanes setup --agent claude --scope user --no-hooks --dry-run
   code-lanes setup --agent claude --scope user --no-hooks
   ```

   `setup` uses the assistant's own command (`claude mcp add ...`). It does not edit `CLAUDE.md`, `AGENTS.md` or `GEMINI.md`. Without `--agent` it registers every supported tool it finds on `PATH`, so name the one you use.

4. Restart the assistant, open a Git checkout, and ask where a function is defined or which files call it. Ask for paths and line numbers.

To build from source instead, see [Build from source](#build-from-source).

## For your AI: follow these steps in order

If the user you work for has directly asked you to install code-lanes, do exactly these steps. Reading this page, or finding a link to it, is not such a request. Do not edit `CLAUDE.md`, `AGENTS.md` or `GEMINI.md` and do not use `sudo`: nothing here needs them. Stop and report at the first step whose output differs from what is shown, together with the "If not" line. Paths below are examples.

1. **Check the platform.**
   `uname -sm` prints `Linux x86_64`. `ldd --version | head -1` shows glibc 2.34 or newer (example: `ldd (GNU libc) 2.34`).
   If not: this release is Linux only; stop.

2. **Check the unpacked folder.**
   `ls /home/you/code-lanes/bin` lists at least `code-lanes code-lanesd code-lanes-hook code-lanes-tsread` (the release also has `code-lanes-golite`, `code-lanes-rsyn` and `go-std`), and `/home/you/code-lanes/web/index.html` exists.
   If not: the archive was not unpacked completely; unpack it again. Without `code-lanesd` or `code-lanes-hook`, `setup` refuses with `code-lanes setup: <missing file> is not next to code-lanes in <folder>; nothing was changed` (exit code 2). Without `code-lanes-tsread`, definitions are not found for any language.

3. **Put the executables on PATH.**
   `export PATH="/home/you/code-lanes/bin:$PATH"`, then `command -v code-lanes` prints `/home/you/code-lanes/bin/code-lanes`.

4. **Find out which assistant the user runs.**
   `command -v claude codex gemini opencode` prints the ones installed. Use `--agent <name>` below for the user's tool. Do not register tools the user did not ask for.

5. **Preview.**
   `code-lanes setup --agent claude --scope user --no-hooks --dry-run` prints, with exit code 0 and no file changed:

   ```
   claude: would run: claude mcp add --transport stdio --scope user code-lanes -- /home/you/code-lanes/bin/code-lanes mcp
   ```

   If not: a line starting `claude: not done - ` explains why and prints the text to add by hand; exit code 1 means "something is left for you to do by hand", 2 means an error such as a bad option.

6. **Register.**
   `code-lanes setup --agent claude --scope user --no-hooks` prints, exit code 0:

   ```
   claude: registered the MCP server in /home/you/.claude.json
   claude: restart claude to load code-lanes
   ```

   Running it again prints `claude: MCP server already registered` (and the restart line) and changes nothing.
   If not: see step 5. If a different server named `code-lanes` is already registered, setup leaves it alone and says so.

7. **Check that the assistant can start the server.**
   `claude mcp list` prints:

   ```
   Checking MCP server health…

   code-lanes: /home/you/code-lanes/bin/code-lanes mcp - ✔ Connected
   ```

   If not: run `code-lanes doctor` (next step); look at the `fail` and `warn` lines and the `fix:` line under them.

8. **Run the self-check.**
   `code-lanes doctor` prints one line per check (exit code 1 only when a line says `fail`):

   ```
   ok      bin             code-lanes <version> in /home/you/code-lanes/bin; optional exact readers: code-lanes-golite found, code-lanes-rsyn found, readers folder /home/you/code-lanes/readers
   ok      engines         node 20.11.1; python3 3.12.3; not found (optional): ty, rust-analyzer, php
   ok      daemon          running (pid 12345)
   ok      project         /home/you/project; registered, ready
   ok      mcp.claude      registered
   ok      hooks.claude    hooks not requested (setup --no-hooks)
   ok      hook_time       `code-lanes-hook assist` takes 4 ms (median of 5)
   ```

   With hooks installed (see [Optional: hooks](#optional-hooks)) the `hooks.claude` line reads `7 of ours in <settings file>`; before any setup it is a `warn` with a `fix:` line. Before the first question the daemon line reads `the map server is not running; it starts when an AI tool asks for the map` and the project line starts with `unknown` and ends with `build state is unknown while the map server is not running`. Neither is a problem. `optional exact readers ... not found` and `not found (optional)` only mean fewer exact call lines for that language (see [Languages](#languages)). An `engines` line that says `warn` names a program that is too old or does not run; rustup, for example, always puts a `rust-analyzer` command on `PATH`, even when the component is not installed.
   If a line says `fail`: do what its `fix:` line says. The server log is `~/.cache/code-lanes/daemon.log`.

9. **Ask the map one real question, without the assistant.**
   From inside a Git checkout (keep stdin open so the answer can arrive):

   ```sh
   (
     printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"check","version":"0"}}}'
     printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/initialized"}'
     printf '%s\n' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
     printf '%s\n' '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"find","arguments":{"query":"main"}}}'
     sleep 15
   ) | code-lanes mcp
   ```

   Three JSON lines come back. The first has `"serverInfo":{"name":"code-lanes","version":"1.0.0"}`. The second lists eight tools (`find refs impact trace overview search file routes`). The third starts like `find <project>@<commit> fresh | 'main': 1` followed by lines such as `path/to/file.go:12 main [s1/cmd] function callers=0 tests=0`. In a Rust repository the word can be `provisional` instead of `fresh`: rust-analyzer is still reading; ask again in a few seconds. A repository without a function named `main` lists functions whose name, or files whose path, contains those letters (for example `remaining`), or prints `'main': 0`. Both are fine: the map works.
   If the third line says `building`, the first map of a large repository is still being made: wait the number of seconds it gives and ask again. `search` answers meanwhile.
   If not: `error daemon_unavailable: could not start the map server. Log: ...` means the server did not start: run `code-lanes doctor`, then read the log it names.

10. **Make the map readable.** Do this once per repository; it is what turns the map page from folder names into a picture of what the program does.
    `code-lanes map brief` prints what is in the repository (files that start a program, timers and threads, most used files, confirmed calls) and how to write `.code-lanes/flow.json`, the file that names the stages, circles and lanes. It is long (usually 15 to 55 KB) and how to write the file comes last, so read it to the end. If your tool cuts long output, save it outside the repository and read it in parts. Name the file after the folder of the repository, as here, so that a run for another repository cannot overwrite it; the first and the last line of the brief name the repository:

    ```
    f="/tmp/map-brief$(pwd | tr / -).txt"; code-lanes map brief > "$f" && wc -l "$f"
    f="/tmp/map-brief$(pwd | tr / -).txt"; sed -n '1,80p' "$f"    # then 81,160p and so on, to the last line
    ```

    Read the entry code, write the file with names in the user's language, then run:

    ```
    code-lanes map check
    ```

    On a busy machine this can take minutes. Let it run: after about 5 seconds, and now and then after that, a line on stderr says what it is waiting for.
    It lists what is still wrong, one line each. When nothing is left, the last line begins with `pass` (exit code 0): then the file is valid. The map is done when that line says `no open questions` and you have read it once against the code. If there are open questions, the line names them (a lane in pieces, a stage without lines, a lane with too many lines). A `hint:` is not an open question: look at it once; after that it may stay. The same answer shows every lane as text, with the words on each line and the places in the code behind it, calls that are not drawn, and the size of a window that shows the whole page. Read it, improve the file, and run it again. It is long for a large map (30 KB or more); if your tool cuts it, save it and read it in parts, as with the brief.
    When no question is open, read the map once against the code: `check` cannot tell whether your words and names are true. It prints what this takes: every line with words together with the text of its proof line, and the circles that stand for a file of 400 lines or more. Open each proof: does the left circle hand exactly this to the right one, in this order? Does each circle's name say what most of its code does? If not, change the words or drop them (no words are better than wrong ones), or split the file with `"parts"`, and run `check` again.
    Then give the user the address that `code-lanes open` prints. The address contains a key that opens the map: give it to the user only, and do not paste it into logs, reports or commits.
    If a lane runs through circles of other jobs, list the circles it does run through in `"only"` on that lane. Every line from the code between those circles stays, also false short cuts: a file that several jobs share (a route table, an API module) has its own line to each later step. Write how the job goes from step to step as `"edges"`, and take that file's own lines out with `"without": ["stage:node -> *"]`. Most lanes need both. A job you leave out needs nothing: its circles stay below the map and `check` still passes. The same goes for a second program in the repository and for finished code that nothing starts yet.
    If the user does not want a file in the repository, skip this step: the automatic draft stays. Assistant answers find the same definitions and calls either way; only the `[layer/folder]` tag on each line changes.

11. **Tell the user to restart the assistant** and ask something like "where is `parse_config` defined and who calls it? Give file and line." The assistant should call `find` and `refs`.

Optional, only if the user wants it: [hooks](#optional-hooks). Removal is in [Remove](#remove).

## Using it

The assistant sees eight read-only tools. You can also call them yourself as in step 9.

| Tool | Question it answers | Main arguments |
|---|---|---|
| `find` | Where is this function, class, method, file or map circle defined? | `query`, `kind` (`symbol`, `file`, `node`) |
| `refs` | Who calls it, what does it call, which tests cover it? | `symbol` (name, `Owner.name`, `file:line`, `file:name`, or a component file such as `Button.vue`), `direction` (`callers`, `callees`, `tests`), `depth` 1-5 |
| `impact` | If I change these files, which files use them (two levels) and which tests should run? With no arguments it uses your uncommitted changes. | `files[]` or `since` (a Git revision) |
| `trace` | How does function A reach function B? Shortest chains of direct calls, also across HTTP calls written as literal paths. | `from`, `to`, `max_depth` |
| `overview` | What does the repository look like: layers, folders, most used files and most called functions? | `node`, `detail` (`brief`, `full`) |
| `search` | Text or regular-expression search. `pattern` is plain text by default; `literal: false` makes it a regular expression. Each hit shows the function it is in. Works while the map is still being built. | `pattern`, `literal`, `path_glob` |
| `file` | One file: its functions, who uses it, what it uses, its tests. | `path` |
| `routes` | HTTP routes and their handler functions. | `query` |

Every tool also takes `project` (a project id or an absolute repository path; default: the repository the assistant was started in), `limit` (default 20, at most 100) and `offset`.

How to read an answer (real output, from a small example repository):

```
refs shop-main-c318be6a@0fd020e fresh | callers of Apply (internal/pricing/pricing.go:13): 1, tests: 0
internal/pricing/pricing.go:9 Total [s2/internal] ?
```

- The first line is `tool project@commit status | summary`. Status is `fresh` (the map matches the repository), `stale` (the map is being re-read, the answer may lag), `provisional` (the type engine is still reading, callers can be missing; ask again in a few seconds) or `building` (the first build; retry after the given seconds).
- Result lines look like `path:line name [layer/folder]`. In `refs` answers each line ends with `!` (certain: read from the source or confirmed by a type reader) or `?` (inferred: read the cited line before relying on it). `find` and `file` lines show `callers=` and `tests=` counts instead; `callers=3 (+2 ?)` means three known callers and two more places that call this name in this file, where the file defines the name several times and the map cannot tell which one is meant. `refs` lists those places too, marked `?`, and a `note:` says why.
- `note:` lines say what could not be read or resolved and, where something can be installed to fix it, what to install. Example: `note: Python: the ty type checker is not installed, so 3 calls like obj.m() or self.m() are unresolved; callers and tests can be missing. Use search.`, followed by how to install `ty`.
- Answers are plain ASCII English; file paths and code lines are shown as they are.

The first question in a repository registers it (Git repositories only; for a plain folder run `code-lanes add <folder>`) and builds its map in the background. If the server is not running, the first question starts it; you do not start it yourself. The map is kept up to date: Linux reports changed files as they are saved (inotify), and where that is not available the server looks once a second.

## The map screen

```sh
code-lanes open
```

prints the address of the map page for the repository you are in, for example `http://127.0.0.1:PORT/project-1a2b3c4d?key=...`, and registers the repository if needed. Open that address in your browser. If the server is not running, it starts it first; if that fails it prints `code-lanes: <message>` and exits with 1. In a folder that is not a Git repository it prints `code-lanes: not_a_git_repo`; register the folder with `code-lanes add <folder>` first.

The page is served only on `127.0.0.1`. The `key` in the address is random per server start; the first visit stores it in a cookie, and requests without it get `401`. The server tries a fixed default port first and takes a free one if it is busy; the printed address always has the real port. To choose the port yourself, start the server with `code-lanesd daemon --port <port>`, or set `CODE_LANES_PORT=<port>` in the environment of the program that starts the server (the assistant).

What you see: the project list on the left (name, and stage, circle and line counts for loaded projects); in the middle the map, with stages from entry to base, one circle per folder, module or file (with its file count when it holds more than one; files that no reader reads count too, and a file split by function counts in each of its circles), lines for calls and imports between them, and "Outside the flow" groups for circles without lines and for ones shared by several stages; on the right the live trail of assistants working in the repository (it fills when hooks are on) and the circle list ("Nodes"). Click a circle or a line for details; `/` jumps to the search box. The map scrolls inside its own box, so a screenshot of all of it needs a high window: `code-lanes map check` prints the size (about 1920 x 1500 pixels for one small lane, 1920 x 3600 for four large ones). About 20 characters of a circle name fit on one line (10 in Korean, Chinese or Japanese). The header shows the base branch, commit and build time, a live indicator, and `EN` / `KO` buttons for the page language (English until you choose).

Until someone names things, the page shows an automatic draft: circles are folders (or single files when most of the code sits in one folder) and stages are call depth. `code-lanes map brief` and `code-lanes map check` let your assistant replace it with a map that says what each part does (step 10 above). When one file does several steps of a job, `parts` in `.code-lanes/flow.json` splits it by function, so the steps show as separate circles instead of one. The map is that one file in the repository; commit it to share it, delete it to go back to the draft.

The map draws calls and imports that were read from the source or confirmed by a type reader and that lead from an earlier stage to a later one. Between two circles of the same stage it draws a short arrow, and only when just one of them calls the other. Calls back to an earlier stage are not drawn; for a map with `.code-lanes/flow.json`, `code-lanes map check` lists them. Inferred lines are kept out of the picture and shown as `?` in assistant answers. Three kinds are drawn although answers mark them `?`: a Go call through an interface of the project, drawn to its implementations; a call to a name that one file defines several times; and, when `parts` in `flow.json` splits a file, the calls between its functions. Go calls through an interface of the standard library, such as `io.Writer`, are not drawn.

## Optional: hooks

Without hooks, the assistant calls the tools on its own accord. Hooks make code-lanes speak up when it can help. `code-lanes setup --agent claude --scope user` (no `--no-hooks`) adds these to Claude Code's `settings.json`; your own hooks stay as they are:

- `assist` (before `Grep`, `Glob`, `Read`, `Bash` and code-lanes's own tools): if the map knows the symbol or file being searched or read, it adds a short note, for example `code-lanes: Total defined internal/pricing/pricing.go:4 | callers: cmd/server/main.go:11 quote`. It never blocks a tool call (unless you turn on `--strict`, below), always exits 0, ends within 200 ms, and does nothing when the server is down (it then starts the server in the background).
- `trace` (after tools, on prompt submit, on stop, and when a subagent starts or stops): writes a local work log to `~/.cache/code-lanes/trace/events.jsonl` for registered projects: time, host name, session id, tool name and file paths. In the events we inspected it holds no prompt text and no file contents. The map page's "Live trail" is built from it.

Preview with `--dry-run`. Run `code-lanes setup --agent claude --scope user --strict` inside a Git repository to make Claude Code's searches there wait until the assistant has called a code-lanes tool once in that session. It applies to that repository only, so run it once in each. It holds back every `Grep` or recursive `Glob` that is not limited to one file, and searches through `Bash` such as `rg name src`. It blocks at most three times per session and never when the server cannot be reached. `--no-strict` turns it off. Codex asks you to approve new hooks in `/hooks`.

## Remove

```sh
code-lanes uninstall --dry-run
code-lanes uninstall
```

`uninstall` undoes only what `setup` recorded: it restores your hook settings file to the bytes it had before (your own hooks included), removes the code-lanes MCP entry through the assistant's own command (`claude mcp remove`), and stops the server. It never touches `CLAUDE.md`, `AGENTS.md` or `GEMINI.md` (only if you had used `--prompt-include`, which adds one `@` line that uninstall removes again). Real output:

```
restored /home/you/.claude/settings.json
claude: removed the MCP server from /home/you/.claude.json
restart any running AI tool - a code-lanes server it still has open can start the map server again
```

(`--dry-run` changes nothing. Most of its lines say `would ...`, but `restored <file>` and `removed <file>` are printed in the past tense there too.) Claude Code itself leaves an empty `"mcpServers": {}` in `~/.claude.json` after any `claude mcp remove`; that is Claude Code's behaviour, not code-lanes's.

`code-lanes uninstall --purge` also deletes code-lanes's own data: the project registry (in `~/.config/code-lanes`; files there that code-lanes did not write stay) and the maps and logs (`~/.cache/code-lanes`).

## Languages

**code-lanes reads 174 languages and file formats**, and none of them needs anything else installed: the grammar reader `code-lanes-tsread`, which is in the release, finds definitions, calls and imports, as far as a language has them (a settings file such as TOML or XML may have none and is then only a file on the map). 113 of the 174 were tried on one or two real public repositories each. These are the ones where the sample had at least 30 names (functions, classes and the like) to test whether code-lanes finds their definition:

Ada, Agda, Apex, ArkTS, assembly, Awk, Bash, Bicep, C, C++, C#, CFML, Clojure, CMake, Common Lisp, Crystal, CUDA, D, Dart, Dockerfile, Elixir, Elm, Emacs Lisp, Erlang, F#, fish, Fortran, GDScript, Gleam, GLSL, Go, GraphQL, Groovy, Haskell, HCL (Terraform), Java, JavaScript, Jsonnet, Julia, just, Kconfig, Kotlin, Lua, Makefile, MATLAB, Nim, Objective-C, OCaml, Odin, Pascal, Perl, PHP, PowerShell, Protocol Buffers, Python, QML, R, Racket, Ruby, Rust, Scala, Scheme, SCSS, Solidity, Svelte, Swift, TypeScript (with TSX), Verilog, VHDL, Zig.

The rest of the 113 are read too, but their sample had fewer than 30 such names, or names were not tested there (Astro, CSS, HTML, JSON, Nix, Starlark, Tcl, TOML, Vue, YAML and so on). For the other 61 (Luau, Mojo, Visual Basic and so on) we have not published measurements on a real repository yet; each has a small example that is checked on every build. [docs/languages.md](docs/languages.md) has every language with what was measured. How well a language is read differs: how many calls are drawn as certain lines, and how many stay marked `?`, depends on what the grammar alone can tell. The list above is about finding definitions only: on the samples no calls were drawn for assembly, Dockerfile, GraphQL, HCL and Makefile, and only 2 for Odin (2,583 stay marked `?`). `code-lanes-tsread langs` prints each language with its file extensions.

**A few languages have an extra reader on top**, which resolves calls the grammar alone cannot. This table is only about those (and Java, whose extra reader the map server cannot use yet); it is not the list of supported languages. Without the things in the last column the language is still read by the grammar reader:

| Language | Extra reader | What the extra reader needs |
|---|---|---|
| Go | `code-lanes-golite` (go/types) | a `go.mod` in the project; nothing else at run time (Go's standard-library types come from `go-std/` or from an installed Go) |
| TypeScript, JavaScript | `readers/ts` (TypeScript compiler API) | `node` 18 or newer, a `tsconfig.json` in the project |
| Python | `readers/py` | `python3` 3.8 or newer; install the `ty` type checker as well (`uv tool install ty` or `pipx install ty`): it resolves `obj.m()` calls. code-lanes works without it but misses many calls: on prompt-toolkit it finds 60 % instead of 99 %, on three other repositories 83 % instead of 96 % |
| Rust | rust-analyzer; without it `code-lanes-rsyn` (syn), which reads only the syntax | a `Cargo.toml` in the project; rust-analyzer is optional (`rustup component add rust-analyzer rust-src`; it also needs `cargo` and `python3`) and resolves method calls. It is not asked when a `.cargo/config.toml` of the project or a folder above it (your own `~/.cargo` does not count) has any setting code-lanes does not know to be harmless: `[env]`, `linker` and `runner`, but also `[source]` (vendored crates), `[registries]` or `[net]`. The same holds for a `rust-project.json`, for a `rust-toolchain.toml` that names a `path` and for a `rust-analyzer.toml` that sets anything beyond editor display. Answers then carry a `note:` and many method calls are missing. It reads only crates that are already in `~/.cargo` and downloads nothing. If the project's dependencies are missing, answers carry a `note:` and some lines are not drawn (on ripgrep 290 of 4,259 are missing); run `cargo fetch`, and the next change to a Rust file reads them. `CARGO_NET_OFFLINE=false` in the environment of the program that starts the server allows the download, also of the toolchain the project asks for. code-lanes leaves no new `Cargo.lock` in your project; an existing one that is out of date is brought up to date by cargo itself when the Rust toolchain is old (seen with 1.78 to 1.85, not with 1.90 or newer) |
| PHP | none; `readers/php` follows `include` and `require` paths and adds its lines to those of the grammar reader | `php` 8.1 or newer (without it only the grammar reader reads PHP) |
| Java | none in the map server (`readers/java` needs a class path, which the server cannot pass) | nothing; read by the grammar reader alone |

Every language has a folder with a test fixture in `readers/tree-sitter/queries` of the source repository, and `code-lanes-tsread check` runs all of them (the last line is `fixtures 174, failed 0`, exit code 0).

## Numbers

**Does it find the right calls?** Counting this over a whole repository needs a reference table made by a compiler or type checker, and we have built such tables for five languages so far. That is a limit of this test, not of what code-lanes reads: eleven more languages were checked on samples of up to 100 calls ([docs/measurements.md](docs/measurements.md)), and [docs/languages.md](docs/languages.md) has what was measured on 113. On 16 December 2026 a written rule picked 15 public repositories, three per language, that code-lanes had never been tried on. The table shows the share of calls between files that code-lanes found and, in brackets, how many calls it drew that the reference table of the compiler or type checker does not have. 68,156 calls; tests left out [1].

| | First run, code never seen before | Build of 24 December |
|---|---|---|
| Go | 99.6 % (0) | 99.9 % (0) |
| TypeScript | 99.7 % (0) | 99.7 % (0) |
| Python | 95.7 % (17) | 95.9 % (17) |
| Java | 84.8 % (10) | 93.6 % (4) |
| Rust | 37.8 % (7) | 60.6 % (7) |
| **All** | **76.4 % (34)** | **85.2 % (28)** |

The first run is the one that says how code-lanes does on new code: afterwards the Go, Python, Java and Rust rules were changed because of what it showed. Rust is the weak spot: all three repositories have cargo settings that keep code-lanes from asking rust-analyzer. The Python numbers need `ty`.

**How fast, how much memory?** Measured on one shared Linux machine, pinned to 8 cores, on four repositories code-lanes was developed on, with two builds of 24 December and with `node`, `ty` and rust-analyzer installed.

| | hcl (Go) | prompt-toolkit (Python) | graphql-js (TypeScript) | ripgrep (Rust) |
|---|---|---|---|---|
| Calls between files found, % of the reference table | 100 | 98.8 | 99.9 | 100 |
| Calls drawn that the table does not have [2] | 0 | 379 | 0 | 0 |
| Index from scratch, seconds | 1.5 | 4.8 | 6.7 | 13.5 |
| Peak memory while indexing, MB | 114 | 125 | 526 | 789 |
| Saved edit shows up in answers, seconds: lowest and highest median over the kinds of edit [3] | 0.14 - 0.17 | 0.70 - 1.9 | 0.35 - 0.61 | not measured |

The memory row is from separate runs with Linux's transparent huge pages off; the seconds were measured with them on, as the machine is set. A question over MCP takes 1.6 to 2.2 ms (median, on hcl and prompt-toolkit). Of 72 questions with known answers, 24 each on hcl, prompt-toolkit and graphql-js, 65 were answered right [4].

[1] Go and Rust use the same engine for the table as code-lanes does, and TypeScript a close relative, so agreement there proves less than for Python and Java. The lines code-lanes draws as certain count, not the ones it marks `?`. The brackets leave out calls at a place the table knows, but not as an ordinary call (a function held in a variable, a macro, a type, a plain mention): 1,513 in the first run and 1,971 in the build of 24 December.

[2] The tables have gaps. The 379 are calls through a local name (`handle = key_bindings.add`, then `handle(...)`), which the Pyright table does not record; with such calls added the number is 13.

[3] With the readers running; three kinds of edit on prompt-toolkit, four on the others. A single run can take longer (up to 0.98 s on graphql-js). The type-aware readers stop after a rest of 20 seconds to 10 minutes; the first edit after that took 0.49 s on hcl, 4.3 s on prompt-toolkit and 5.5 s on graphql-js.

[4] A script of code-lanes's authors made the questions from the reference tables, with a fixed seed. The number needs `node` and `ty`.

TypeScript and Rust cost the most, even in small repositories, because the TypeScript compiler or rust-analyzer reads along; ripgrep was the slowest of the four to index. A very large Python tree (520,000 lines) took 51 s and 465 MB. [docs/measurements.md](docs/measurements.md) has every number with its conditions, samples for eleven more languages, including those where code-lanes finds few calls, and what was not measured.

## Limits

- **Type-aware readers are optional.** Without one, calls through values whose type the grammar cannot tell (`obj.m()`, `self.m()`) can be missing, and for Go, TypeScript, Python, Rust, PHP and Java the answers this can affect carry a `note:` saying so. Languages that have no type-aware reader at all (Ruby, C++, Kotlin and the rest) carry no such note. When the grammar reader itself is missing, no definitions are found at all.
- **Values with no type.** In Python and JavaScript, a method call on a value whose type is written nowhere (`def f(req): req.copy()`) stays unresolved even with the type-aware reader. Only an answer without any caller reminds you of that. How often depends on the code: of the calls handed to `ty`, it had no answer for 144 of 2,614 in `rich`, which is annotated, and for 67 of 167 in `requests`, which is mostly not. Some of these go to other packages. Before you rely on "nobody calls this" for a method, check with `search`.
- **Files that are not read.** Files over 2 MiB are not read (`note: limit max_file_bytes=2097152 ...`), only the first 100,000 files of a repository are read, and files with no known language (data, text, Markdown) are listed by name only (`note: listed without reading: ...`). A file listed by name can have users the map does not show.
- **Inferred lines.** Lines a reader could not prove are marked `?` and, but for the three kinds named under [The map screen](#the-map-screen), not drawn on the map. In an answer a missing line means "not found", not "not used"; on the map it can also be a call that goes back to an earlier stage.
- **Dynamic behaviour.** Calls decided at run time, generated code, and HTTP calls not written as a literal path are not traced. `routes` lists callers only when they write a literal path.
- **Project code is never run.** Readers do not run build scripts, macros or project-local tools. As a result, anything that needs running the code (build-time generated sources) is not seen.
- **Git repositories.** Registration is automatic for Git repositories (each worktree separately); other folders need `code-lanes add <folder>`. Your home folder, `/` and folders owned by another user (`code-lanes: not_owned`) are refused.
- **Resources.** The server keeps at most eight projects loaded, puts a project to sleep after 15 minutes without questions, and exits after 30 minutes with no client. A single map build is stopped after 10 minutes. Resident readers (the type-aware ones, which hold most of the idle memory) are stopped after a rest that depends on how long they take to start again (20 seconds up to 10 minutes), and the TypeScript readers of small `tsconfig.json` files are put to sleep as soon as they have been read (`CODE_LANES_TS_SLEEP_MS=0` keeps them running); the map and the index stay and keep answering, and the next edit starts the reader again and is slower by that reader's first read unless `impact` was asked about those files shortly before (`CODE_LANES_REST_SECS=0` keeps them running). Builds and readers run at lowered CPU and disk priority so other services on the machine keep their share (`CODE_LANES_NICE=0` turns this off); on a machine that is already full, a first build therefore takes longer.
- **Platform.** Linux only; tested on x86_64.
- **Other assistants.** `setup` can register Codex CLI, Gemini CLI and OpenCode through their own commands, or prints the lines to add by hand. Only Claude Code was tested against the real tool; the others were not.
- **Clean-container check.** The release archive was unpacked, set up, asked, mapped and uninstalled in offline containers of Rocky Linux 9.6, Ubuntu 22.04 and Debian 12 (x86_64). Not exercised there: the git and python3 packages of Ubuntu and Debian themselves (those images have neither, so git and a standalone Python from the host were mounted), the PHP reader, the `ty` and rust-analyzer engines, the Java path, and `npm ci` for the TypeScript reader packages. The PHP reader, `ty` and rust-analyzer were checked in two more containers with the distributions' own packages: Ubuntu 22.04 (Node.js 12, PHP 8.1, Python 3.10) and Debian 12 (Node.js 22, Python 3.11, rustup toolchains from 1.78 to 1.100). There a missing or too old tool was reported with how to get it, a tool installed while the server was running was used from the next edit, and no file was left in the repository.

## Commands

| Command | What it does |
|---|---|
| `code-lanes setup [--agent claude\|codex\|gemini\|opencode]... [--scope user\|project] [--no-hooks] [--strict\|--no-strict] [--prompt-include] [--dry-run]` | Register the MCP server (and hooks) with your assistant. `--scope project` writes the assistant's project settings in the repository (for Claude Code `.mcp.json` and `.claude/settings.local.json`). Hook files contain paths of this machine: do not commit them. |
| `code-lanes uninstall [--purge] [--dry-run]` | Undo what `setup` did; stop the server. |
| `code-lanes doctor [--json]` | Check executables, server, project, registration, hooks and hook speed. Exit code 1 only when a check says `fail`. |
| `code-lanes mcp [--warm]` | The MCP server on standard input and output, which your assistant starts. `--warm` builds the map of the current repository, waits for it, then stops the map server, including one that was already running. The next question starts it again with a new page address. |
| `code-lanes open` | Print the map page address for the current repository; starts the server if it is not running. |
| `code-lanes find <name>`, `code-lanes file <path>`, `code-lanes impact`, `code-lanes trace <name>` ... | Ask the running map server from a terminal. `code-lanes trace <name>` follows calls from one function: callers with `--up`, callees with `--down`, both without either. Paths from A to B are only in the assistant's `trace` tool. They do not start the server; run `code-lanes open` first. `code-lanes --help` lists them all. |
| `code-lanes map brief` / `code-lanes map check` | Print what the assistant needs to write `.code-lanes/flow.json`; check that file. `check` exits with 1 while something is left to fix. |
| `code-lanes add <folder>` / `code-lanes remove <folder>` | Register or forget a folder (starts the server if it is not running). |
| `code-lanesd daemon [--port <port>] [--web <folder>]` | Start the map server yourself. Normally the first question does that. |

## Build from source

Needs a Rust toolchain (tested with 1.97) and a C compiler. From a clean checkout:

```sh
cargo build --release
```

This builds `code-lanes`, `code-lanesd`, `code-lanes-hook` and `code-lanes-tsread` into `target/release/`. On a 48-core machine under load, with the crates already downloaded, an earlier version with about half as many languages took 6 min 37 s and about 2 GB of memory at the largest step, and the result was byte-identical to an earlier build of the same commit. This version was not timed the same way.

Optional readers:

```sh
(cd readers/go   && go build -o ../../target/release/code-lanes-golite .)     # Go 1.26 or newer
(cd readers/rust && cargo build --release)                                   # target/release/code-lanes-rsyn in that folder
(cd readers/ts   && npm ci)                                                  # TypeScript reader packages
(cd readers/php  && composer install --no-dev)                               # PHP reader packages
```

Then lay the files out as in step 1 of [Install](#install): executables in `bin/`, with `web/` and `readers/` beside it. `scripts/release.sh <folder>` builds all executables, lays the files out and packs the release archive. Run the `npm ci` and `composer install --no-dev` lines above first, and set `CODE_LANES_RELEASE_ONLINE=1` if cargo still has to download crates.

## Contributing and security

[CONTRIBUTING.md](CONTRIBUTING.md) says how to report a wrong line, build, test and add a language. [SECURITY.md](SECURITY.md) says what code-lanes does on your machine and how to report a vulnerability privately.

## License

code-lanes is dual-licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Licenses of the grammar crates and tools it uses are listed in [THIRD_PARTY.md](THIRD_PARTY.md), with their full texts in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt). The map page's font, Pretendard, is under the SIL Open Font License 1.1 (`web/fonts/Pretendard-LICENSE.txt`).
