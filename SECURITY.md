# Security

## Report a problem

Please report it privately with **Security > Report a vulnerability** on the GitHub page of this repository, not in a public issue. Say what an attacker needs, what they get, and how to repeat it. This is a small project without a fixed response time.

Only the newest release gets fixes.

## What code-lanes does on your machine

- It runs as you, one server per user, and only reads your repositories. It writes to `~/.cache/code-lanes`, `~/.config/code-lanes`, `$XDG_RUNTIME_DIR/code-lanes` and the temporary folder; `code-lanes setup` changes the settings of the assistants you name with `--agent`, or of every supported one on your `PATH` when you name none, and `code-lanes uninstall` puts them back.
- Two things can write inside a repository. `code-lanes setup --scope project`, which you run yourself, writes the project settings of the assistants it registers: for Claude Code `.mcp.json` and `.claude/settings.local.json` (with `--prompt-include` also `CLAUDE.local.md`), for the others their own files under `.codex/`, `.gemini/` or `.opencode/`, or `opencode.json`. And an old `cargo` (seen with 1.78 to 1.85) that rust-analyzer starts may bring an out-of-date `Cargo.lock` up to date; in a project without one it creates a `Cargo.lock`, which code-lanes deletes when the reading is done. A newer `cargo` keeps its lock file in the temporary folder and the repository stays as it is.
- It opens no connection to other machines and sends nothing. The one exception is yours to make: with `CARGO_NET_OFFLINE=false` in the environment of the program that starts the server, `cargo` may download the crates of a Rust project, and `rustup` the toolchain that its `rust-toolchain.toml` asks for.
- The map and the answers come only from regular files inside the repository; a path or a link that leads outside is not followed. To work out types, the programs it runs also look at what your languages keep elsewhere: standard libraries, installed Python packages, your cargo registry, crates that a `Cargo.toml` names by path, and `node_modules`, where it reads the JSON settings of packages but no code. Two of them go further than code-lanes itself does: `ty`, the optional Python type checker, follows links of the project that lead outside, and rust-analyzer reads whatever the crates name. What they find there can decide which line of your project a call goes to; the content itself does not appear in the map.
- It never runs code from the project it reads: no build scripts, macros, project-local tools, git hooks or git filters. It does run programs that are installed on your machine: `git`, `node`, `python3`, `php`, `ty`, rust-analyzer with `cargo`, `rustc` and `rustup`, and, during `setup` and `uninstall`, the command of each assistant it registers or removes. It takes a reader program from a variable such as `CODE_LANES_NODE` if you set one, then from its own folder, then from your `PATH`, then from `~/.local/bin` and `~/.cargo/bin`; the assistants' commands it takes from your `PATH` only. Folders of your `PATH` that are inside the repository are left out. If you use asdf or mise, it leaves out `ty`, `cargo` and rust-analyzer in a repository whose `.tool-versions`, `mise.toml` or `mise.lock` holds more than plain versions, because it could pick a program of its own; we have not tried this with those two installed. A `rust-analyzer.toml` that sets anything beyond editor display also leaves out rust-analyzer.
- The assistant talks to the server over a Unix socket in a folder only you can open. If that folder or the socket is open to other users or belongs to someone else, code-lanes does not connect and `code-lanes doctor` says so.
- The map page listens on `127.0.0.1` only. Every request needs the key that `code-lanes open` prints; the key changes with each server start, and requests with a foreign `Host` or `Origin` are refused.
- After the first visit your browser keeps that key in a cookie (`HttpOnly`, `SameSite=Strict`). Browsers do not separate cookies by port, so they also send it to any other server you open at `127.0.0.1`. On a computer you share, open only your own local servers there; restarting the server makes the old key useless.

The list is about the map server, which is what `code-lanes` and your assistant use. `code-lanesd build`, `watch` and `graph` are commands for working on this tool itself and skip some of these limits, so run them only on a repository you trust.

## What counts as a vulnerability

Things that break the list above. For example: a repository that makes code-lanes run a command, read a file outside the repository, or write outside its own folders; another user or a web page that gets map data without the key.

Not covered: another program that already runs as you, since it can read the same files.

A repository can make an answer wrong or slow. Names, paths and comments in an answer come from the repository, so an assistant should treat them as data. A file that makes the server crash or use memory without limit is a bug we want to know about; an ordinary issue is fine for that.
