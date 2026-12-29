# What was measured, and how

Everything here was measured; nothing is a target or an estimate. Where code-lanes does badly, the number is here too.

**How.** One shared 48-core Linux machine, code-lanes pinned to 8 cores. Only repetitions that passed a quiet-machine check count, and each value is the median of them; every section says how many there were and names the exceptions. code-lanes's speed and memory are from two release builds of 24 December 2026, except where the text says "earlier build"; the only change between the two is a repeated scan that the Python reader no longer makes after an edit, and the edit times of prompt-toolkit are from the second. code-lanes ran with `node`, `python3`, `ty`, rust-analyzer and Go installed.

**What to keep in mind.** hcl, prompt-toolkit, graphql-js and ripgrep, on which speed and memory were measured, are repositories code-lanes's rules were developed on. They show that nothing got worse, not how code-lanes does on your code. The closest thing to that is the first run on 15 repositories nobody had tuned for, [below](#are-the-calls-right).

## Index from scratch

This table was measured with the machine's own setting, transparent huge pages always on. Wall-clock seconds, and peak memory of all processes the tool started (PSS). Median of 3 (code-lanes on prompt-toolkit: 6).

| Repository | code-lanes |
|---|---|
| hcl (Go) | 1.46 s, 115 MB |
| prompt-toolkit (Python) | 4.77 s, 128 MB |
| graphql-js (TypeScript) | 6.69 s, 527 MB |
| ripgrep (Rust) | 13.5 s, 788 MB |

ripgrep is the slowest and uses the most memory: rust-analyzer reads the project and its dependencies.

A large Python tree is slow too. The library folder of a Python 3.9 installation with its installed packages (1,086 files, 520,000 lines) took 50.8 s and 465 MB (median of 3). An earlier build, which needed 54 to 62 s, spent 27 to 37 s of them parsing and 24 to 29 s in `ty`.

### Memory without huge pages

Linux can hand out memory in 2 MB pages (transparent huge pages, THP), which can make the same program look larger. code-lanes turns them off for its own processes (`CODE_LANES_THP=1` keeps them). This table was measured with huge pages off for everything code-lanes starts.

| Peak, MB | code-lanes |
|---|---|
| hcl (Go) | 114 |
| prompt-toolkit (Python) | 125 |
| graphql-js (TypeScript) | 526 |
| ripgrep (Rust) | 789 |

7 runs per value (ripgrep 2). Most of the memory on TypeScript and Rust is the type-aware reader (the TypeScript compiler, rust-analyzer), which is also where the accuracy below comes from.

### Switches that trade memory for something else

Measured on earlier builds; the effects were not measured again on this one.

| Setting | Effect |
|---|---|
| `CODE_LANES_RA_SYSROOT=trim` | rust-analyzer reads a lighter standard library: about 580 MB on ripgrep, but method calls on values taken out of a `HashMap` or `HashSet` can be missing. The default leaves out only the library's own test packages, and `stdarch` when the project does not use it; `full` reads all of it |
| `CODE_LANES_RA_THREADS=16` | rust-analyzer uses a quarter less CPU time, and the build takes up to 14 % longer |
| `CODE_LANES_TS_SLEEP_MS=0` | keeps the TypeScript reader of every small `tsconfig.json` running after it has been read. By default they sleep, which on graphql-js took the build peak from 790 to 525 MB |
| `CODE_LANES_TS_KEEPAST=1` | the TypeScript reader keeps syntax trees between edits: 78 MB more, and the first edit of a file is 0.01 to 0.04 s faster |

## Keeping up with edits

Seconds from saving a file until the answer shows the change; the lowest and highest median over four kinds of edit (add a call, add a function, delete a call, rename a function). 3 to 6 runs, each making one edit of each kind. code-lanes noticed the edit by itself, with its default settings. Edits on ripgrep were not measured.

| Repository | code-lanes |
|---|---|
| hcl | 0.14 - 0.17 s |
| graphql-js | 0.35 - 0.61 s |
| prompt-toolkit | 0.70 - 1.9 s |

On an earlier build two of three "add a call" runs on graphql-js took 4.3 and 4.7 s, probably because the TypeScript readers were still starting; that is not confirmed. On this build the slowest of six took 0.98 s. For prompt-toolkit the script could not judge "delete a call", so its range covers the other three kinds; an earlier build was checked by hand and took 1.2 s.

**After a rest.** The type-aware readers stop when nobody edits (after 20 seconds to 10 minutes, longer for readers that are slow to start). The first edit after that waits for them ("add a call", median of 3, from the first of the two builds, by a separate script that only waited for a load below 3.8):

| Repository | Memory while resting | First edit, readers stopped | First edit, readers running |
|---|---|---|---|
| hcl | 25 MB | 0.49 s | 0.14 s |
| prompt-toolkit | 34 MB | 4.3 s | 1.9 s |
| graphql-js | 42 MB | 5.5 s | 0.58 s |

The maps made after a rest and without one are byte-identical. When the assistant asks `impact` about a file before it edits, code-lanes starts the reader right then; an edit ten seconds later is seen after 0.20, 1.9 and 0.68 s. `CODE_LANES_WAKE_ON_ASK=0` turns that off.

## Asking

**Over MCP**, on hcl and prompt-toolkit, 100 questions of each kind, 3 or 4 rounds, median: 1.6 - 2.2 ms. For "where is X defined" the 95th percentile is 2.1 - 5.3 ms. Inside the server a question takes 0.19 - 0.63 ms (95th percentile).

**After a restart, first answer** (hcl, median of 3): 0.041 s.

**First answer on a new Rust repository** (fd, earlier build): 0.5 s from the grammar reader, marked `provisional`; the final map is ready after 9.3 s and is byte-identical to one made without the early answer.

**Text search**, median / 95th percentile in ms, 40 words and 10 regular expressions, median of 3 rounds, not pinned to the 8 cores, by a script that only waited for a load below 3.8:

| hcl (235 files) | ripgrep (129) | code-lanes (459) | rich (437) | zod (550) | nextflow (2,113) |
|---|---|---|---|---|---|
| 2.2 / 4.0 | 2.2 / 4.2 | 3.0 / 14.4 | 2.4 / 5.6 | 2.7 / 6.5 | 5.8 / 12.9 |

## Memory at rest

30 seconds after indexing, PSS, median of 2 or 3:

| Repository | code-lanes |
|---|---|
| hcl | 19 MB |
| prompt-toolkit | 90 MB |
| graphql-js | 384 MB |

On prompt-toolkit and graphql-js the type-aware reader was still running; once it stops, code-lanes holds the smaller amounts in the table "After a rest" above.

## Are the calls right?

The calls code-lanes draws are compared with a table made by the compiler or type checker of the language. Only calls from one file to another count. These files are left out: test files and test folders, folders named `docs`, `vendor`, `build`, `dist`, `target`, `testdata` or `fixtures`, folders starting with a dot, and in Rust also the top-level `examples/` and `benches/`. The tables name the line where the function's name stands; naming an earlier line of the same call is forgiven up to five lines.

A cell says how many of the calls in the table code-lanes **found**, and how many of the calls it **drew are not in the table**. The lines drawn as certain count, not the ones marked `?`.

### 15 repositories picked before code-lanes was run on them

A written rule picked three repositories per language on 16 December 2026: going down GitHub's list by stars, the first three with a permissive licence, 80 to 800 source files without tests, no earlier use in this project and, except for Java, a reference table that could be built without errors, without running the project's own code, and with at least 500 calls between files. Projects that do not compile cleanly that way were skipped. For Java only the build file was checked. code-lanes ran on them that day. **The first-run column is the only one that says how code-lanes does on code it was never adjusted to.**

| Repository | Calls in the table | code-lanes, first run | code-lanes, build of 24 December |
|---|---|---|---|
| [caveman](https://github.com/JuliusBrussee/caveman) (Go) | 4,400 | 100.0 %, 0 of 4,427 | 100.0 %, 0 of 4,427 |
| [hugo](https://github.com/gohugoio/hugo) (Go) | 9,512 | 99.2 %, 0 of 9,558 | 99.9 %, 0 of 9,630 |
| [lazygit](https://github.com/jesseduffield/lazygit) (Go) | 12,187 | 99.8 %, 0 of 12,559 | 99.8 %, 0 of 12,559 |
| [TradingAgents](https://github.com/TauricResearch/TradingAgents) (TypeScript) | 1,928 | 99.8 %, 0 of 1,938 | 99.8 %, 0 of 1,938 |
| [swiper](https://github.com/nolimits4web/swiper) (TypeScript) | 826 | 98.2 %, 0 of 811 | 98.2 %, 0 of 811 |
| [oh-my-claudecode](https://github.com/Yeachan-Heo/oh-my-claudecode) (TypeScript) | 4,704 | 100.0 %, 0 of 4,927 | 100.0 %, 0 of 4,927 |
| [spec-kit](https://github.com/github/spec-kit) (Python) | 3,316 | 98.6 %, 15 of 3,415 | 98.6 %, 15 of 3,415 |
| [MoneyPrinterTurbo](https://github.com/harry0703/MoneyPrinterTurbo) (Python) | 2,069 | 98.7 %, 2 of 2,044 | 99.4 %, 2 of 2,059 |
| [awesome-llm-apps](https://github.com/Shubhamsaboo/awesome-llm-apps) (Python) | 724 | 74.0 %, 0 of 543 | 74.0 %, 0 of 543 |
| [spring-cloud-alibaba](https://github.com/alibaba/spring-cloud-alibaba) (Java) | 1,159 | 84.0 %, 1 of 977 | 90.8 %, 1 of 1,055 |
| [JCSprout](https://github.com/crossoverJie/JCSprout) (Java) | 42 | 92.9 %, 0 of 39 | 92.9 %, 0 of 39 |
| [Hystrix](https://github.com/Netflix/Hystrix) (Java) | 3,070 | 85.0 %, 9 of 2,617 | 94.7 %, 3 of 2,910 |
| [impeccable](https://github.com/pbakaus/impeccable) (Rust) | 17,669 | 31.8 %, 6 of 5,980 | 60.9 %, 6 of 11,574 |
| [tauri](https://github.com/tauri-apps/tauri) (Rust) | 2,260 | 23.6 %, 0 of 562 | 26.5 %, 0 of 634 |
| [rtk](https://github.com/rtk-ai/rtk) (Rust) | 4,290 | 70.0 %, 1 of 3,210 | 77.1 %, 1 of 3,515 |
| **All 15** | 68,156 | **76.4 %, 34 of 53,607** | **85.2 %, 28 of 60,036** |

- **After the first run code-lanes's Go, Python, Java and Rust rules were changed because of what it showed.** The last column is therefore a check that nothing broke, not a result on unseen code. New repositories have not been picked since. Our records show no rule that was changed because of the three TypeScript repositories.
- **Rust is code-lanes's weak spot.** All three Rust repositories have an `[env]` table in `.cargo/config.toml`. Such a file can make `cargo` run a program the repository chose, so code-lanes does not ask rust-analyzer there and reads them with its own syntax reader: 60.6 % found today. With the file removed from a copy, the build of 16 December found 97.5 % when the dependencies had already been downloaded (`cargo fetch`), and 53.8 % when they had not.
- **Python needs `ty`.** Without it today's build finds 82.9 % instead of 95.9 % on the three Python repositories, and 1187 instead of 1969 of 1993 calls on prompt-toolkit. awesome-llm-apps is hundreds of small programs in one repository, each with its own import root; code-lanes finds 74 % there.
- All 28 of code-lanes's calls that are not in the table (last column) were looked up in the source, and none points at a wrong definition: the table misses the place, the function is held in a field, or it names the constructor or the test build differently. In the first run 6 of the 34 did point at a wrong definition, all in Hystrix (five calls on a nested class `Setter` went to the class of that name in another file); that was fixed. Do not read these numbers as a count of errors.
- Counted apart, because the table knows the place but not as an ordinary call (a function held in a variable or field, a macro, a type, a plain mention): 1,513 in the first run and 1,971 now. Of the 1,971, 1,048 are Rust macros and 544 are Go functions held in variables. 237 are TypeScript lines such as `colors.bold(...)`, drawn as a call to `colors`, which is not a call of that name.
- The TypeScript tables were corrected on 23 December (see below) and both runs were scored with the corrected ones. The Java tables were compiled with `javac` without running the projects' own builds.

### The four repositories code-lanes was developed on

| Repository | code-lanes |
|---|---|
| hcl (Go) | 1659 of 1659, 0 not in the table |
| graphql-js (TypeScript) | 1888 of 1889, 0 |
| prompt-toolkit (Python) | 1969 of 1993, **379** |
| ripgrep (Rust) | 1421 of 1421, 0 |

- **"Not in the table" is not the same as wrong.** For each of the 379 on prompt-toolkit the same file has the line that binds the name: they are calls through a local name (366 like `handle = key_bindings.add` and then `handle(...)`, 13 like `write = output.write` and then `write(...)`), which the Pyright table does not record. With 375 such calls added to the table, the same output scores 2335 of 2368 with 13 not in the table. The 13 are the second kind, which the addition does not cover.
- Counted apart, as above: 51 on ripgrep, 11 on prompt-toolkit, 2 on graphql-js.
- **Go calls through an interface.** The table names the interface's own method, and a line to it counts. code-lanes also draws a line to every implementation. Those lines are marked `?` in answers and are left out here like every `?` line, although the map shows them: on hcl 1,339 between scored files, of which 1,288 are not in the table.
- The graphql-js table was corrected on 23 December 2026: it named a function imported as `a as b` by `b`, even where the other file has a different `b`. code-lanes was scored again with the corrected table. Before, 13 of its calls were not in the table.
- The tables name the file and the function, not the line of its definition. Where one file has several methods of the same name (`Store.save`, `Cache.save`), scoring does not show whether the right one was picked. Counted separately, calls between files in code-lanes's own map: prompt-toolkit has 365 of 2,775 such calls, and code-lanes says which definition is meant for 333; 199 of those could be compared with a Pyright index, 196 name the same line and 3 name the method of the parent class instead of the child's. The other 32, and all 208 of 10,077 on graphql-js, are listed under every candidate and marked `?`. On hcl, ripgrep, spring-petclinic (Java) and monolog (PHP) every such call carries the definition line.

### How independent the tables are

The Go and Rust tables come from the engines code-lanes itself uses (go/types, rust-analyzer), and the TypeScript tables from the TypeScript 6 compiler, a close relative of the version 7 code-lanes asks. A mistake both sides make does not show. Python (Pyright; code-lanes uses `ty`) and Java (`javac`; code-lanes reads Java by grammar alone) are independent. The ripgrep table was made from a copy without `crates/pcre2` and the optional dependencies.

### Eleven more languages and another Java repository, by sample

There is no compiler table for the eleven; spring-petclinic was sampled the same way. For each repository up to 100 calls were sampled from those that at least one of three code-graph tools, code-lanes among them, had drawn on 14 and 15 December 2026, and AI agents that saw no tool's output read the source and wrote down where each call goes. No person checked them. A cell says how many of the calls with a definition in another file code-lanes found, then how many of its drawn calls are wrong.

| Language, repository | Sites with a definition | code-lanes, first run | code-lanes, build of 24 December | the same with `?` lines |
|---|---|---|---|---|
| Ada, [hac](https://github.com/zertovitch/hac) | 59 | 26, 58 of 84 | 26, 1 of 27 | 26, 61 of 87 |
| Agda, [agda2hs](https://github.com/agda/agda2hs) | 44 | 0, 0 of 0 | 0, 0 of 0 | 37, 60 of 97 |
| Apex, [NebulaLogger](https://github.com/jongpie/NebulaLogger) | 89 | 39, 0 of 39 | 39, 0 of 39 | 87, 3 of 88 |
| ArkTS, [CollectionViewClassifyMenu](https://github.com/ChenYilong/CollectionViewClassifyMenu) | 66 | 44, 0 of 44 | 47, 0 of 47 | 60, 32 of 90 |
| C, [scrcpy](https://github.com/Genymobile/scrcpy) | 97 | 93, 3 of 96 | 93, 3 of 96 | 94, 3 of 97 |
| C++, [imgui](https://github.com/ocornut/imgui) | 99 | 71, 0 of 71 | 84, 0 of 84 | 90, 0 of 90 |
| CFML, [fw1](https://github.com/framework-one/fw1) | 98 | 3, 0 of 3 | 3, 0 of 3 | 83, 35 of 84 |
| Clojure, [overtone](https://github.com/overtone/overtone) | 90 | 47, 0 of 47 | 47, 0 of 47 | 48, 0 of 48 |
| Common Lisp, [Mezzano](https://github.com/froggey/Mezzano) | 89 | 0, 0 of 0 | 28, 1 of 29 | 87, 12 of 94 |
| Crystal, [hetzner-k3s](https://github.com/vitobotta/hetzner-k3s) | 71 | 4, 0 of 4 | 4, 0 of 4 | 23, 23 of 46 |
| Java, [spring-petclinic](https://github.com/spring-projects/spring-petclinic) | 64 | 58, 0 of 58 | 64, 0 of 64 | 64, 0 of 64 |
| Ruby, [sinatra](https://github.com/sinatra/sinatra) | 41 | 1, 0 of 1 | 11, 0 of 11 | 23, 49 of 68 |

- **This is not a share of all calls.** A call that none of the three tools drew cannot be in the sample, and one repository does not stand for a language. The calls code-lanes itself drew are part of the sample, which favours it in the found numbers. Read it as a rough picture only. The columns for the build of 24 December use the same sample, so a wrong call that only this build draws is not counted.
- With certain lines alone, code-lanes finds less than a third of these calls in Agda (none), CFML, Common Lisp, Crystal and Ruby, 44 % in Ada and in Apex, and about half in Clojure, because the grammar alone often cannot prove a call. The calls it is not sure of are marked `?` in answers and left out of the map; the last column counts certain and `?` calls together. In Ada, 58 of the 84 calls drawn in the first run were wrong; the build of 24 December draws 27, 1 of them wrong, and marks 60 more `?`, all of them wrong.
- scrcpy and imgui were sampled twice with the same build of code-lanes; the table has the second sample. In the first one code-lanes found 75 of 91 on scrcpy (3 of 78 drawn calls wrong) and 63 of 99 on imgui (0 of 63). 42 of the 100 scrcpy calls in that sample were macros; without them code-lanes found 45 of 49.
- Ten of the twelve repositories were picked by a written rule before code-lanes was run on them; sinatra and spring-petclinic were not. Afterwards the rules for most of these languages were changed, so here too only the first run is on unseen code.
- Two more samples were too thin for the table: a Bash repository with seven copies of one call, which code-lanes does not find, and an Awk repository without a call between files.

[languages.md](languages.md) lists what code-lanes draws on one or two public repositories for each of 113 languages, without a check of whether the calls are right. More than half of those repositories were used while the rules were developed.

## Questions with known answers

24 questions on each of 3 repositories, asked in the form code-lanes's own texts recommend and checked by a script: 65 of 72 answered right.

These are questions code-lanes should do well on: its rules were developed on the same three repositories, and its authors chose the kinds of question and wrote the script that generates them from the reference tables. The number needs `node` and `ty`: a build of 22 December answered 64, 2 fewer without `ty` and 3 fewer without `node`.

## Not measured

Repositories the size of the Linux kernel; unseen repositories after the rule changes of December; speed and memory in languages other than the four above; edit times on ripgrep; questions over MCP on graphql-js and ripgrep; answers given by an AI assistant that uses the tools; a machine with nothing else running.

## The code that was measured

The main repositories, at the commits used here; for prompt-toolkit the reference table covers the `src` folder. fd, rich, zod, nextflow, monolog and the two samples too thin for the table are not listed. The measuring scripts are not part of this repository.

- Speed, memory, edits and questions: [hcl](https://github.com/hashicorp/hcl) `94e232b58b`, [python-prompt-toolkit](https://github.com/prompt-toolkit/python-prompt-toolkit) `6c7fbc1080`, [graphql-js](https://github.com/graphql/graphql-js) `a4bf9ebf52`, [ripgrep](https://github.com/BurntSushi/ripgrep) `669cb4c755`.
- The 15 repositories: [caveman](https://github.com/JuliusBrussee/caveman) `c5fea1e0b4`, [hugo](https://github.com/gohugoio/hugo) `2e8494f12b`, [lazygit](https://github.com/jesseduffield/lazygit) `1b9b9c4289`, [TradingAgents](https://github.com/TauricResearch/TradingAgents) `1d94c9c3a8`, [swiper](https://github.com/nolimits4web/swiper) `5626b796eb`, [oh-my-claudecode](https://github.com/Yeachan-Heo/oh-my-claudecode) `6c51a2e54b`, [spec-kit](https://github.com/github/spec-kit) `a5f53678fa`, [MoneyPrinterTurbo](https://github.com/harry0703/MoneyPrinterTurbo) `696ec5c551`, [awesome-llm-apps](https://github.com/Shubhamsaboo/awesome-llm-apps) `8d0e593598`, [spring-cloud-alibaba](https://github.com/alibaba/spring-cloud-alibaba) `9bb0335d7f`, [JCSprout](https://github.com/crossoverJie/JCSprout) `fc4c6e5f6d`, [Hystrix](https://github.com/Netflix/Hystrix) `5ce3bc58c3`, [impeccable](https://github.com/pbakaus/impeccable) `637e3adaa1`, [tauri](https://github.com/tauri-apps/tauri) `11a0020358`, [rtk](https://github.com/rtk-ai/rtk) `2219b26bff`.
- The samples: [hac](https://github.com/zertovitch/hac) `4f5f70d6ee`, [agda2hs](https://github.com/agda/agda2hs) `231a3f8303`, [NebulaLogger](https://github.com/jongpie/NebulaLogger) `b792ac8d8b`, [CollectionViewClassifyMenu](https://github.com/ChenYilong/CollectionViewClassifyMenu) `c55592da41`, [scrcpy](https://github.com/Genymobile/scrcpy) `3d624f8bab`, [imgui](https://github.com/ocornut/imgui) `f81df82ba5`, [fw1](https://github.com/framework-one/fw1) `12e248856b`, [overtone](https://github.com/overtone/overtone) `eb531784b3`, [Mezzano](https://github.com/froggey/Mezzano) `ce6cc25216`, [hetzner-k3s](https://github.com/vitobotta/hetzner-k3s) `5e9d024cbd`, [spring-petclinic](https://github.com/spring-projects/spring-petclinic) `1a87d2987d`, [sinatra](https://github.com/sinatra/sinatra) `ebcaff20b3`.
