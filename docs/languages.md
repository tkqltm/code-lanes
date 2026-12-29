# What was measured for each language

`code-lanes-tsread` has a query folder for 174 languages, each with a test fixture that `code-lanes-tsread check` runs. A passing fixture says the rules work on a small example. This page says how they did on real code: one or two public repositories for each of 113 languages, read from an empty cache by the build of 24 December 2026, with no network and with `node`, `python3`, `ty` and rust-analyzer installed. More than half of these repositories were used while the rules were developed, so the numbers are not a result on code code-lanes had never seen. The rows for TypeScript, TSX, Python and Rust use those programs; without them more calls are missing or inferred there. The other 61 languages were not measured for this page; they are listed at the end and nothing is claimed for them here.

How to read the columns:

- **Files read**: files of that language that were read, of all files of that language the repository tracks. Files that are not read (over 2 MiB, for example) appear on the map by name only.
- **Names found**: a script picks up to 100 names out of the files that are not tests, with a plain regular expression (fixed seed), asks `find` for each, and counts the answers that point within three lines of the place. The regular expression also picks lines that are not definitions (examples in comments, text inside strings), so a number under 100 is not all misses. In brackets: fewer than 30 names, too few to judge.
- **Calls drawn**: calls between files and folders that code-lanes draws on the map. Answers mark them `!`, with two exceptions that are drawn and marked `?`: in Go, a call through an interface that the project defines is linked to every implementation in the project (calls through an interface of the standard library, such as `io.Writer`, are not drawn); and a call to a name that one file defines several times, when code-lanes cannot tell which one is meant. **Inferred**: calls that are not drawn; answers mark them `?`.
- **Read back**: up to 30 drawn calls are picked; `refs` is asked for the callers of the target, then for its tests, and the calling file has to be in one of the two answers. When a file defines the name several times and the map does not know which one is called, the first of them is asked. This checks that the answer agrees with the map. It does not check that the call is right.

Of the 72 languages with 30 names or more, 64 are at 95 % or above, 7 between 90 and 95 %, 1 between 70 and 90 %, and 0 below 70 %.

| Language | Repository | Files read | Definitions | Names found | Calls drawn | Inferred | Read back |
|---|---|---|---|---|---|---|---|
| ada | [alire-project/alire](https://github.com/alire-project/alire) `657655974` | 476 of 476 | 5,325 | 98 of 100 | 1,007 | 1,768 | 29 of 30 |
| agda | [agda/cubical](https://github.com/agda/cubical) `572f1801e` | 1280 of 1280 | 30,248 | 100 of 100 | 470 | 154,352 | 30 of 30 |
| apex | [jongpie/NebulaLogger](https://github.com/jongpie/NebulaLogger) `b792ac8d8` | 252 of 252 | 3,132 | 100 of 100 | 5,877 | 6,419 | 30 of 30 |
| arduino | [platformio/platform-espressif32](https://github.com/platformio/platform-espressif32) `210dcffb6` | 3 of 3 | 9 | - | 0 | 0 | - |
| arkts | [openharmony/applications_settings](https://github.com/openharmony/applications_settings) `3c76f7fcc` | 1895 of 1895 | 20,779 | 100 of 100 | 8,312 | 11,016 | 30 of 30 |
| asl | [jenkinsci/job-dsl-plugin](https://github.com/jenkinsci/job-dsl-plugin) `f2bd7ab6f` | 11 of 11 | 0 | - | 0 | 0 | - |
| asm | [lowRISC/ibex](https://github.com/lowRISC/ibex) `3be5223a8` | 763 of 763 | 83,884 | 100 of 100 | 0 | 92 | - |
| astro | [withastro/starlight](https://github.com/withastro/starlight) `36d2f081b` | 94 of 94 | 294 | (14 of 17) | 192 | 26 | 30 of 30 |
| autoconf | [lowRISC/ibex](https://github.com/lowRISC/ibex) `3be5223a8` | 1 of 1 | 0 | - | 0 | 0 | - |
| awk | [soimort/translate-shell](https://github.com/soimort/translate-shell) `dc67af4e6` | 28 of 28 | 237 | 100 of 100 | 1,455 | 0 | 30 of 30 |
| bash | [Bash-it/bash-it](https://github.com/Bash-it/bash-it) `76fa7b0a3` | 378 of 378 | 3,508 | 94 of 100 | 52 | 1,959 | 30 of 30 |
| bats | [Bash-it/bash-it](https://github.com/Bash-it/bash-it) `76fa7b0a3` | 34 of 34 | 141 | - | 19 | 482 | 19 of 19 |
| beancount | [Xbang0222/beancount-ai-ledger](https://github.com/Xbang0222/beancount-ai-ledger) `0c2279f4d` | 22 of 22 | 187 | - | 0 | 502 | - |
| bicep | [Azure/bicep-registry-modules](https://github.com/Azure/bicep-registry-modules) `bdbac8b13` | 2407 of 2407 | 36,402 | 97 of 100 | 271 | 29 | 30 of 30 |
| c | [Genymobile/scrcpy](https://github.com/Genymobile/scrcpy) `3d624f8ba` | 197 of 197 | 2,927 | 97 of 100 | 1,937 | 698 | 30 of 30 |
| cfml | [cfwheels/cfwheels](https://github.com/cfwheels/cfwheels) `752a3d1f3` | 2375 of 2375 | 10,851 | 91 of 100 | 245 | 90,100 | 30 of 30 |
| clojure | [metosin/reitit](https://github.com/metosin/reitit) `d64885ad9` | 170 of 170 | 888 | 96 of 100 | 1,466 | 66 | 30 of 30 |
| cmake | [aminya/project_options](https://github.com/aminya/project_options) `3678c0643` | 72 of 72 | 118 | 100 of 100 | 23 | 89 | 23 of 23 |
| commonlisp | [edicl/hunchentoot](https://github.com/edicl/hunchentoot) `65a3a3cca` | 31 of 31 | 464 | 96 of 100 | 406 | 75 | 30 of 30 |
| cpp | [ocornut/imgui](https://github.com/ocornut/imgui) `f81df82ba` | 95 of 95 | 6,805 | 99 of 100 | 10,678 | 2,472 | 30 of 30 |
| cpp | [google/leveldb](https://github.com/google/leveldb) `29465588d` | 132 of 132 | 2,058 | 95 of 100 | 1,979 | 1,947 | 30 of 30 |
| crystal | [kemalcr/kemal](https://github.com/kemalcr/kemal) `da9841225` | 79 of 79 | 479 | 100 of 100 | 484 | 378 | 30 of 30 |
| csharp | [serilog/serilog](https://github.com/serilog/serilog) `e942f542f` | 804 of 804 | 6,083 | 100 of 100 | 4,028 | 2,520 | 30 of 30 |
| css | [animate-css/animate.css](https://github.com/animate-css/animate.css) `3f8ab233d` | 106 of 106 | 706 | - | 0 | 0 | - |
| cuda | [karpathy/llm.c](https://github.com/karpathy/llm.c) `f1e2ace65` | 38 of 38 | 511 | 93 of 100 | 1,457 | 104 | 30 of 30 |
| d | [dlang-community/D-Scanner](https://github.com/dlang-community/D-Scanner) `457fab85a` | 78 of 78 | 1,133 | 100 of 100 | 632 | 22 | 30 of 30 |
| dart | [jonataslaw/getx](https://github.com/jonataslaw/getx) `a294d2fbf` | 218 of 218 | 2,365 | 95 of 100 | 674 | 443 | 30 of 30 |
| dataweave | [trailheadapps/apex-recipes](https://github.com/trailheadapps/apex-recipes) `02dd8630e` | 14 of 14 | 2 | - | 0 | 0 | - |
| devicetree | [zmkfirmware/zmk](https://github.com/zmkfirmware/zmk) `603bc3c75` | 798 of 798 | 1,390 | - | 6,563 | 0 | 30 of 30 |
| diff | [lowRISC/ibex](https://github.com/lowRISC/ibex) `3be5223a8` | 17 of 17 | 0 | - | 0 | 0 | - |
| dockerfile | [docker/awesome-compose](https://github.com/docker/awesome-compose) `2fee7d3e7` | 35 of 35 | 70 | 48 of 50 | 0 | 0 | - |
| dune | [ocsigen/lwt](https://github.com/ocsigen/lwt) `d4938b14a` | 22 of 22 | 68 | - | 0 | 0 | - |
| elisp | [emacs-lsp/lsp-mode](https://github.com/emacs-lsp/lsp-mode) `0670e5531` | 183 of 183 | 3,183 | 98 of 100 | 2,534 | 35 | 30 of 30 |
| elixir | [phoenixframework/phoenix](https://github.com/phoenixframework/phoenix) `ca9bbebf1` | 207 of 207 | 2,986 | 96 of 100 | 3,117 | 11 | 29 of 30 |
| elm | [rtfeldman/elm-spa-example](https://github.com/rtfeldman/elm-spa-example) `cb32acd73` | 34 of 34 | 375 | 94 of 100 | 330 | 0 | 30 of 30 |
| embedded_template | [lobsters/lobsters](https://github.com/lobsters/lobsters) `61184cd4f` | 128 of 128 | 0 | - | 43 | 565 | 30 of 30 |
| epics_cmd | [nim-lang/nimble](https://github.com/nim-lang/nimble) `9d01187fd` | 2 of 2 | 0 | - | 0 | 0 | - |
| epics_db | [open-telemetry/opentelemetry-demo](https://github.com/open-telemetry/opentelemetry-demo) `bc82e79f8` | 2 of 2 | 0 | - | 0 | 0 | - |
| erlang | [ninenines/cowboy](https://github.com/ninenines/cowboy) `bfcf7aa1c` | 196 of 196 | 4,500 | 98 of 100 | 2,338 | 301 | 30 of 30 |
| fish | [fish-shell/fish-shell](https://github.com/fish-shell/fish-shell) `96ff93db7` | 1632 of 1632 | 1,520 | 98 of 100 | 806 | 1,136 | 30 of 30 |
| fluent | [fish-shell/fish-shell](https://github.com/fish-shell/fish-shell) `96ff93db7` | 10 of 10 | 40 | - | 0 | 0 | - |
| fortran | [fortran-lang/fpm](https://github.com/fortran-lang/fpm) `058aa35c6` | 212 of 214 | 1,635 | 100 of 100 | 3,385 | 1,243 | 30 of 30 |
| fsharp | [fsprojects/fantomas](https://github.com/fsprojects/fantomas) `cb64e7a9f` | 5860 of 5860 | 11,470 | 88 of 100 | 2,282 | 454 | 30 of 30 |
| fsharp_signature | [fsprojects/fantomas](https://github.com/fsprojects/fantomas) `cb64e7a9f` | 325 of 325 | 974 | - | 0 | 0 | - |
| gdscript | [Orama-Interactive/Pixelorama](https://github.com/Orama-Interactive/Pixelorama) `9803ec3b9` | 250 of 250 | 3,425 | 100 of 100 | 115 | 2,932 | 30 of 30 |
| gitattributes | [Bash-it/bash-it](https://github.com/Bash-it/bash-it) `76fa7b0a3` | 2 of 2 | 0 | - | 0 | 0 | - |
| gitignore | [github/gitignore](https://github.com/github/gitignore) `2dd7806f9` | 317 of 317 | 0 | - | 0 | 0 | - |
| gleam | [gleam-lang/stdlib](https://github.com/gleam-lang/stdlib) `bc017294f` | 42 of 42 | 827 | 97 of 100 | 228 | 0 | 30 of 30 |
| glsl | [KhronosGroup/glTF-Sample-Renderer](https://github.com/KhronosGroup/glTF-Sample-Renderer) `89790a0f2` | 30 of 30 | 237 | 100 of 100 | 143 | 26 | 30 of 30 |
| go | [hashicorp/hcl](https://github.com/hashicorp/hcl) `94e232b58` | 200 of 200 | 1,646 | 100 of 100 | 3,206 (1,459 of them interface calls, marked `?`) | 0 | 28 of 30 |
| gomod | [open-telemetry/opentelemetry-go](https://github.com/open-telemetry/opentelemetry-go) `1eab11a79` | 31 of 31 | 0 | - | 0 | 0 | - |
| gosum | [open-telemetry/opentelemetry-go](https://github.com/open-telemetry/opentelemetry-go) `1eab11a79` | 31 of 31 | 0 | - | 0 | 0 | - |
| graphql | [graphql/graphql-js](https://github.com/graphql/graphql-js) `a4bf9ebf5` | 2 of 2 | 542 | 100 of 100 | 0 | 1 | - |
| groovy | [jenkinsci/job-dsl-plugin](https://github.com/jenkinsci/job-dsl-plugin) `f2bd7ab6f` | 904 of 904 | 3,086 | 95 of 100 | 2,366 | 1,911 | 30 of 30 |
| handlebars | [OpenZeppelin/openzeppelin-contracts](https://github.com/OpenZeppelin/openzeppelin-contracts) `22300bec6` | 13 of 13 | 0 | - | 0 | 0 | - |
| haskell | [koalaman/shellcheck](https://github.com/koalaman/shellcheck) `d41442190` | 31 of 31 | 4,348 | 98 of 100 | 1,911 | 5 | 30 of 30 |
| hcl | [terraform-aws-modules/terraform-aws-eks](https://github.com/terraform-aws-modules/terraform-aws-eks) `aa6f440f9` | 90 of 90 | 1,187 | 100 of 100 | 0 | 0 | - |
| html | [mdn/dom-examples](https://github.com/mdn/dom-examples) `142834eb2` | 206 of 206 | 355 | - | 0 | 78 | - |
| ini | [pylint-dev/pylint](https://github.com/pylint-dev/pylint) `b9cb1b679` | 96 of 96 | 0 | - | 0 | 0 | - |
| java | [spring-projects/spring-petclinic](https://github.com/spring-projects/spring-petclinic) `1a87d2987` | 50 of 50 | 272 | 100 of 100 | 311 | 28 | 30 of 30 |
| javascript | [jsdoc/jsdoc](https://github.com/jsdoc/jsdoc) `828120165` | 527 of 527 | 2,149 | 100 of 100 | 674 | 2,430 | 30 of 30 |
| jinja2 | [kubernetes-sigs/kubespray](https://github.com/kubernetes-sigs/kubespray) `a7ef9f184` | 285 of 285 | 0 | - | 0 | 0 | - |
| json | [vitejs/vite](https://github.com/vitejs/vite) `b021d811b` | 419 of 419 | 40 | - | 0 | 0 | - |
| json5 | [openharmony/applications_settings](https://github.com/openharmony/applications_settings) `3c76f7fcc` | 107 of 107 | 34 | - | 0 | 0 | - |
| jsonnet | [grafana/jsonnet-libs](https://github.com/grafana/jsonnet-libs) `28f0965f2` | 1228 of 1228 | 3,551 | 100 of 100 | 951 | 59 | 30 of 30 |
| julia | [JuliaCollections/DataStructures.jl](https://github.com/JuliaCollections/DataStructures.jl) `5bdf98b23` | 81 of 81 | 987 | 100 of 100 | 288 | 1,526 | 30 of 30 |
| just | [ethereum-optimism/optimism](https://github.com/ethereum-optimism/optimism) `167f6701b` | 40 of 40 | 417 | 100 of 100 | 39 | 0 | 30 of 30 |
| kconfig | [buildroot/buildroot](https://github.com/buildroot/buildroot) `7fb10cc32` | 3415 of 3415 | 11,986 | 100 of 100 | 80 | 20,548 | 30 of 30 |
| kdl | [kdl-org/kdl](https://github.com/kdl-org/kdl) `89c1087d5` | 586 of 588 | 0 | - | 0 | 0 | - |
| kotlin | [square/kotlinpoet](https://github.com/square/kotlinpoet) `86f8fb0fa` | 128 of 134 | 2,583 | 100 of 100 | 4,039 | 3,132 | 30 of 30 |
| lua | [luarocks/luarocks](https://github.com/luarocks/luarocks) `85bfe36c8` | 162 of 162 | 2,343 | 96 of 100 | 1,687 | 1,284 | 30 of 30 |
| mailmap | [agda/agda-stdlib](https://github.com/agda/agda-stdlib) `ca2376dac` | 1 of 1 | 0 | - | 0 | 0 | - |
| makefile | [grafana/jsonnet-libs](https://github.com/grafana/jsonnet-libs) `28f0965f2` | 118 of 118 | 123 | 62 of 62 | 0 | 0 | - |
| matlab | [matlab2tikz/matlab2tikz](https://github.com/matlab2tikz/matlab2tikz) `806c97d99` | 65 of 65 | 557 | 100 of 100 | 162 | 100 | 30 of 30 |
| mermaid | [pylint-dev/pylint](https://github.com/pylint-dev/pylint) `b9cb1b679` | 41 of 41 | 314 | - | 0 | 0 | - |
| nim | [nim-lang/nimble](https://github.com/nim-lang/nimble) `9d01187fd` | 295 of 295 | 2,417 | 98 of 100 | 3,764 | 1,301 | 30 of 30 |
| nix | [nix-community/home-manager](https://github.com/nix-community/home-manager) `24e60be4c` | 4012 of 4012 | 1,588 | - | 0 | 0 | - |
| objc | [AFNetworking/AFNetworking](https://github.com/AFNetworking/AFNetworking) `d9f589cc2` | 49 of 49 | 921 | 97 of 100 | 50 | 446 | 30 of 30 |
| ocaml | [ocsigen/lwt](https://github.com/ocsigen/lwt) `d4938b14a` | 148 of 148 | 3,513 | 95 of 100 | 4,096 | 2,720 | 30 of 30 |
| ocaml_interface | [janestreet/base](https://github.com/janestreet/base) `49a861eb3` | 123 of 123 | 1,611 | 99 of 100 | 0 | 0 | - |
| odin | [DanielGavin/ols](https://github.com/DanielGavin/ols) `fc62d2248` | 171 of 171 | 3,183 | 98 of 100 | 2 | 2,583 | - |
| pascal | [HashLoad/horse](https://github.com/HashLoad/horse) `4057d780a` | 215 of 215 | 5,594 | 94 of 100 | 582 | 3,449 | 30 of 30 |
| perl | [libwww-perl/libwww-perl](https://github.com/libwww-perl/libwww-perl) `57af6da52` | 66 of 66 | 216 | 98 of 100 | 320 | 82 | 30 of 30 |
| php | [Seldaek/monolog](https://github.com/Seldaek/monolog) `6d4cf3a11` | 230 of 230 | 2,071 | 100 of 100 | 2,864 | 387 | 30 of 30 |
| po | [Orama-Interactive/Pixelorama](https://github.com/Orama-Interactive/Pixelorama) `9803ec3b9` | 128 of 128 | 0 | - | 0 | 0 | - |
| powershell | [ScoopInstaller/Scoop](https://github.com/ScoopInstaller/Scoop) `fdd8f6a77` | 81 of 81 | 324 | 100 of 100 | 686 | 781 | 30 of 30 |
| proto | [envoyproxy/data-plane-api](https://github.com/envoyproxy/data-plane-api) `ecb48a49c` | 730 of 730 | 2,644 | 100 of 100 | 1,478 | 0 | 30 of 30 |
| python | [prompt-toolkit/python-prompt-toolkit](https://github.com/prompt-toolkit/python-prompt-toolkit) `6c7fbc108` | 298 of 298 | 3,968 | 98 of 100 | 2,775 | 0 | 29 of 30 |
| qml | [AvengeMedia/DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell) `e6dac8436` | 1233 of 1233 | 28,148 | 100 of 100 | 1,609 | 2,884 | 30 of 30 |
| r | [r-lib/testthat](https://github.com/r-lib/testthat) `8c88dba2a` | 265 of 265 | 1,014 | 97 of 100 | 4,337 | 335 | 30 of 30 |
| racket | [mbutterick/pollen](https://github.com/mbutterick/pollen) `99c43e6ad` | 94 of 94 | 665 | 100 of 100 | 230 | 18 | 30 of 30 |
| razor | [serilog/serilog](https://github.com/serilog/serilog) `e942f542f` | 15 of 15 | 0 | - | 0 | 0 | - |
| requirements | [Xbang0222/beancount-ai-ledger](https://github.com/Xbang0222/beancount-ai-ledger) `0c2279f4d` | 2 of 2 | 1 | - | 0 | 0 | - |
| rst | [pylint-dev/pylint](https://github.com/pylint-dev/pylint) `b9cb1b679` | 336 of 336 | 8 | - | 0 | 0 | - |
| ruby | [rack/rack](https://github.com/rack/rack) `2e175f4a6` | 105 of 105 | 1,307 | 100 of 100 | 2,205 | 2,332 | 30 of 30 |
| ruby | [sinatra/sinatra](https://github.com/sinatra/sinatra) `ebcaff20b` | 151 of 151 | 1,359 | 100 of 100 | 1,344 | 4,566 | 30 of 30 |
| rust | [casey/just](https://github.com/casey/just) `c03e6340d` | 278 of 278 | 3,828 | 96 of 100 | 11,278 | 0 | 30 of 30 |
| rust | [BurntSushi/ripgrep](https://github.com/BurntSushi/ripgrep) `669cb4c75` | 105 of 105 | 3,828 | 95 of 100 | 4,227 | 0 | 30 of 30 |
| scala | [circe/circe](https://github.com/circe/circe) `a0b1292fd` | 230 of 230 | 3,646 | 99 of 100 | 1,709 | 3,739 | 30 of 30 |
| scheme | [ashinn/chibi-scheme](https://github.com/ashinn/chibi-scheme) `f4e6258c4` | 632 of 632 | 7,407 | 94 of 100 | 17,618 | 1,112 | 30 of 30 |
| scss | [carbon-design-system/carbon-components-svelte](https://github.com/carbon-design-system/carbon-components-svelte) `e47501388` | 289 of 289 | 1,558 | 98 of 100 | 204 | 34,489 | 30 of 30 |
| solidity | [OpenZeppelin/openzeppelin-contracts](https://github.com/OpenZeppelin/openzeppelin-contracts) `22300bec6` | 457 of 457 | 5,748 | 100 of 100 | 940 | 2,004 | 30 of 30 |
| soql | [trailheadapps/apex-recipes](https://github.com/trailheadapps/apex-recipes) `02dd8630e` | 1 of 1 | 0 | - | 0 | 0 | - |
| starlark | [envoyproxy/data-plane-api](https://github.com/envoyproxy/data-plane-api) `ecb48a49c` | 565 of 565 | 41 | (22 of 22) | 4 | 0 | - |
| svelte | [carbon-design-system/carbon-components-svelte](https://github.com/carbon-design-system/carbon-components-svelte) `e47501388` | 2689 of 2689 | 15,137 | 96 of 100 | 14,740 | 718 | 30 of 30 |
| swift | [Alamofire/Alamofire](https://github.com/Alamofire/Alamofire) `e2b7fd322` | 102 of 102 | 2,987 | 100 of 100 | 5,052 | 1,875 | 30 of 30 |
| tcl | [lowRISC/ibex](https://github.com/lowRISC/ibex) `3be5223a8` | 25 of 25 | 23 | (18 of 18) | 0 | 34 | - |
| toml | [alire-project/alire](https://github.com/alire-project/alire) `657655974` | 391 of 391 | 0 | - | 0 | 0 | - |
| tsx | [umami-software/umami](https://github.com/umami-software/umami) `71b7be542` | 590 of 590 | 1,544 | 100 of 100 | 3,385 | 0 | 30 of 30 |
| typescript | [graphql/graphql-js](https://github.com/graphql/graphql-js) `a4bf9ebf5` | 414 of 414 | 3,381 | 97 of 100 | 10,060 | 0 | 29 of 30 |
| verilog | [lowRISC/ibex](https://github.com/lowRISC/ibex) `3be5223a8` | 693 of 693 | 2,869 | 94 of 100 | 2,368 | 3,533 | 29 of 30 |
| vhdl | [stnolting/neorv32](https://github.com/stnolting/neorv32) `f462f1428` | 69 of 69 | 413 | 100 of 100 | 375 | 113 | 30 of 30 |
| vue | [vitejs/vite](https://github.com/vitejs/vite) `b021d811b` | 26 of 26 | 77 | (5 of 5) | 19 | 1 | 19 of 19 |
| xml | [jongpie/NebulaLogger](https://github.com/jongpie/NebulaLogger) `b792ac8d8` | 1417 of 1417 | 0 | - | 0 | 0 | - |
| yaml | [alire-project/alire](https://github.com/alire-project/alire) `657655974` | 420 of 420 | 1 | - | 0 | 0 | - |
| zig | [zigtools/zls](https://github.com/zigtools/zls) `d063b84f2` | 91 of 91 | 2,707 | 98 of 100 | 1,161 | 563 | 30 of 30 |

## Languages with rules and a fixture but no measured repository

actions, agentica, alloy, apache_avro, applesoft, asn1, aspx, autohotkey, blk, bloblang, bpftrace, bsl, cel, cfscript, clingo, compact, compmd, cool, cql, cryptol, cstack, dbc, dm, dshl, duper, elvish, elvish_transcript, epics_substitutions, flutmax, fpcore, gap, gitconfig, gosu, gramdoc, gyp, hocon, ifc, integerbasic, irules, javadoc, jsdoc, kickstart, lambdamoo, llvm, lp, luau, macaulay2, mage, masterbelt, mojo, nickel, prisma, regex, smali, snl, sosl, structured_text, typst, vb_net, vba, vim.
