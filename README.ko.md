# code-lanes

[English](README.md)

code-lanes는 로컬 Git 저장소의 호출 · 의존 지도를 만들어 왼쪽에서 오른쪽으로 읽는 갈래(lane)로 그리고, MCP로 코딩 AI에게 건네 줍니다. "X는 어디에 정의돼 있나, 누가 부르나, 이 파일을 고치면 어디가 깨지나"를 글자 찾기가 아니라 지도에서 파일과 줄 번호로 답합니다. Claude Code · Codex CLI · Gemini CLI · OpenCode로 실제 저장소를 다루면서 AI가 지도부터 보게 하고 싶은 사람을 위한 도구이고, 같은 지도를 내 컴퓨터의 브라우저에서도 볼 수 있습니다. 따로 깔 것 없이 [174개 언어와 파일 형식](#지원-언어)을 읽습니다.

![Gotify의 지도: 웹 입력 창에서 브라우저까지 여덟 단계, 갈래 넷 가운데 둘, 그리고 코드가 도는 자리](docs/map-gotify.png)

[Gotify](https://github.com/gotify/server)의 지도 화면이고, 갈래 넷 가운데 둘입니다. 코딩 AI가 아래 [10단계](#ai에게-이-차례대로-따라-하세요)를 따라 만들었습니다. 단계와 이름은 AI가 정했고, 선은 모두 code-lanes가 코드에서 찾은 호출이거나 AI가 근거가 되는 소스 줄을 붙여 더한 것입니다. 그 뒤 다른 AI가 이 지도의 주장 143개를 코드와 맞춰 보아 4개가 틀렸다고 했고, 이 그림에는 고친 것이 들어 있습니다. 10단계를 하기 전에는 폴더 이름으로 된 초안이 보입니다.

리눅스 전용입니다. x86_64에서 빌드하고 테스트했으며, 실행 파일은 glibc 2.34 이상이 필요합니다. 모든 것이 내 컴퓨터 안에서 돌아갑니다. 사용자마다 작은 서버가 하나 뜨고, AI와는 유닉스 소켓으로, 브라우저와는 `127.0.0.1` 페이지로 이어집니다. 밖으로 올리는 것이 없고, `cargo`와 `rustup`에 허락하지 않는 한 인터넷에서 내려받는 것도 없으며, 프로젝트 코드는 읽기만 하며 실행하지 않습니다.

## 설치

1. 이 저장소의 Releases 페이지에서 `code-lanes-<version>-linux-x86_64.tar.gz`와 `.sha256` 파일을 내려받아 확인한 뒤, 자기 폴더(예: `/home/you`)에 풉니다. `code-lanes/` 폴더가 생기며, 그 안의 폴더들은 함께 두어야 합니다.

   ```sh
   sha256sum -c code-lanes-<version>-linux-x86_64.tar.gz.sha256 && tar -xzf code-lanes-<version>-linux-x86_64.tar.gz -C /home/you
   ```

   ```
   code-lanes/
     bin/      code-lanes  code-lanesd  code-lanes-hook  code-lanes-tsread  code-lanes-golite  code-lanes-rsyn  go-std/
     web/      지도 화면
     readers/  몇몇 언어에서 호출을 더 풀어 주는 선택 읽개(언어별로 소스를 읽는 프로그램, reader). 174개 언어는 이것 없이도 모두 읽습니다. "지원 언어" 절 참고
   ```

   `code-lanes` · `code-lanesd` · `code-lanes-hook`은 한 폴더에 있어야 합니다. 서버는 실행 파일 위쪽 폴더에서 `web/`과 `readers/`를 찾으므로 이름을 바꾸지 마세요.

2. `bin/`을 `PATH`에 넣습니다.

   ```sh
   export PATH="/home/you/code-lanes/bin:$PATH"  # 이 줄을 셸 설정 파일에도 넣어 두세요
   ```

   이미 `PATH`에 있는 폴더에 링크를 두어도 됩니다(`ln -s /home/you/code-lanes/bin/code-lanes ~/.local/bin/code-lanes`). 이때도 나머지 실행 파일은 링크가 가리키는 원본 파일 옆에서 찾습니다.

3. 쓰는 AI 도구에 code-lanes를 등록합니다. 먼저 미리 보고, 그다음 실제로 합니다. 아래는 Claude Code에 사용자 범위로 MCP만 등록하는 예(훅 없음)입니다.

   ```sh
   code-lanes setup --agent claude --scope user --no-hooks --dry-run
   code-lanes setup --agent claude --scope user --no-hooks
   ```

   `setup`은 그 도구의 공식 명령(`claude mcp add ...`)을 씁니다. `CLAUDE.md` · `AGENTS.md` · `GEMINI.md`는 고치지 않습니다. `--agent`를 빼면 `PATH`에서 찾은 지원 도구를 모두 등록하니, 쓰는 도구를 꼭 적으세요.

4. AI 도구를 다시 열고 Git 작업 사본에서 함수의 정의나 부르는 곳을 물어봅니다. 파일 경로와 줄 번호도 같이 요청하세요.

소스에서 직접 빌드하려면 [소스에서 빌드](#소스에서-빌드)를 보세요.

## AI에게: 이 차례대로 따라 하세요

사용자가 code-lanes를 설치해 달라고 직접 말했을 때만 아래 단계를 그대로 하세요. 이 글을 읽었거나 링크를 보았다는 것은 부탁받은 것이 아닙니다. `CLAUDE.md` · `AGENTS.md` · `GEMINI.md`를 고치지 말고 `sudo`도 쓰지 마세요. 여기에는 둘 다 필요 없습니다. 출력이 아래와 다른 첫 단계에서 멈추고, 그 단계의 "안 되면" 줄과 함께 사용자에게 알리세요. 경로는 예시입니다.

1. **플랫폼 확인.**
   `uname -sm`이 `Linux x86_64`를 찍습니다. `ldd --version | head -1`이 glibc 2.34 이상을 보입니다(예: `ldd (GNU libc) 2.34`).
   안 되면: 이 릴리스는 리눅스 전용입니다. 멈추세요.

2. **푼 폴더 확인.**
   `ls /home/you/code-lanes/bin`에 `code-lanes code-lanesd code-lanes-hook code-lanes-tsread`가 있고 `/home/you/code-lanes/web/index.html`이 있습니다.
   안 되면: 배포 파일이 다 풀리지 않은 것입니다. 다시 푸세요. `code-lanesd`나 `code-lanes-hook`이 없으면 `setup`이 `code-lanes setup: <없는 파일> is not next to code-lanes in <폴더>; nothing was changed`라며 거절합니다(종료 코드 2). `code-lanes-tsread`가 없으면 어떤 언어도 정의를 찾지 못합니다.

3. **실행 파일을 PATH에 넣기.**
   `export PATH="/home/you/code-lanes/bin:$PATH"` 다음에 `command -v code-lanes`가 `/home/you/code-lanes/bin/code-lanes`를 찍습니다.

4. **사용자가 쓰는 AI 도구 확인.**
   `command -v claude codex gemini opencode`가 깔린 것을 보여 줍니다. 아래 `--agent <이름>`에는 사용자가 쓰는 도구를 적습니다. 사용자가 말하지 않은 도구는 등록하지 마세요.

5. **미리 보기.**
   `code-lanes setup --agent claude --scope user --no-hooks --dry-run`은 종료 코드 0으로 아래를 찍고 파일은 바꾸지 않습니다.

   ```
   claude: would run: claude mcp add --transport stdio --scope user code-lanes -- /home/you/code-lanes/bin/code-lanes mcp
   ```

   안 되면: `claude: not done - `로 시작하는 줄이 까닭과 손으로 넣을 글을 보여 줍니다. 종료 코드 1은 "손으로 할 것이 남음", 2는 잘못된 옵션 같은 오류입니다.

6. **등록.**
   `code-lanes setup --agent claude --scope user --no-hooks`는 종료 코드 0으로 아래를 찍습니다.

   ```
   claude: registered the MCP server in /home/you/.claude.json
   claude: restart claude to load code-lanes
   ```

   한 번 더 하면 `claude: MCP server already registered`(와 다시 시작하라는 줄)를 찍고 아무것도 바꾸지 않습니다.
   안 되면: 5단계를 보세요. 이미 `code-lanes`라는 다른 서버가 등록돼 있으면 건드리지 않고 그렇다고 알려 줍니다.

7. **AI 도구가 서버를 띄울 수 있는지 확인.**
   `claude mcp list`가 아래를 찍습니다.

   ```
   Checking MCP server health…

   code-lanes: /home/you/code-lanes/bin/code-lanes mcp - ✔ Connected
   ```

   안 되면: 다음 단계의 `code-lanes doctor`를 돌리고 `fail` · `warn` 줄과 그 아래 `fix:` 줄을 보세요.

8. **자체 점검.**
   `code-lanes doctor`가 점검마다 한 줄을 찍습니다(종료 코드 1은 `fail`이 있을 때만).

   ```
   ok      bin             code-lanes <version> in /home/you/code-lanes/bin; optional exact readers: code-lanes-golite found, code-lanes-rsyn found, readers folder /home/you/code-lanes/readers
   ok      engines         node 20.11.1; python3 3.12.3; not found (optional): ty, rust-analyzer, php
   ok      daemon          running (pid 12345)
   ok      project         /home/you/project; registered, ready
   ok      mcp.claude      registered
   ok      hooks.claude    hooks not requested (setup --no-hooks)
   ok      hook_time       `code-lanes-hook assist` takes 4 ms (median of 5)
   ```

   훅까지 설치했다면([선택: 훅](#선택-훅)) `hooks.claude` 줄은 `7 of ours in <설정 파일>`로 나오고, `setup`을 아직 한 번도 하지 않았다면 `fix:` 줄이 붙은 `warn`으로 나옵니다. 첫 질문 전에는 daemon 줄이 `the map server is not running; it starts when an AI tool asks for the map`로 나오고, project 줄은 `unknown`으로 시작해 `build state is unknown while the map server is not running`으로 끝납니다. 둘 다 문제가 아닙니다. `optional exact readers ... not found`와 `not found (optional)`은 그 언어의 정확한 호출 줄이 줄어든다는 뜻일 뿐입니다([지원 언어](#지원-언어)). `engines` 줄이 `warn`이면 너무 낡았거나 돌지 않는 프로그램이 있다는 뜻입니다. 예를 들어 rustup은 부품을 깔지 않아도 `rust-analyzer` 명령을 늘 `PATH`에 둡니다.
   `fail`이 나오면: 그 줄의 `fix:`대로 하세요. 서버 로그는 `~/.cache/code-lanes/daemon.log`입니다.

9. **AI 없이 지도에 진짜 질문 하나.**
   Git 작업 사본 안에서(답이 올 때까지 표준 입력을 열어 둡니다).

   ```sh
   (
     printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"check","version":"0"}}}'
     printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/initialized"}'
     printf '%s\n' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
     printf '%s\n' '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"find","arguments":{"query":"main"}}}'
     sleep 15
   ) | code-lanes mcp
   ```

   JSON 세 줄이 돌아옵니다. 첫 줄에 `"serverInfo":{"name":"code-lanes","version":"1.0.0"}`, 둘째 줄에 도구 여덟 개(`find refs impact trace overview search file routes`), 셋째 줄은 `find <project>@<commit> fresh | 'main': 1`로 시작하고 `path/to/file.go:12 main [s1/cmd] function callers=0 tests=0` 같은 줄이 이어집니다. Rust 저장소에서는 `fresh` 대신 `provisional`이 나올 수 있습니다. rust-analyzer가 아직 읽는 중이니 몇 초 뒤에 다시 물으세요. `main`이라는 함수가 없는 저장소에서는 이름에 그 글자가 든 함수(예: `remaining`)나 경로에 그 글자가 든 파일이 나오거나 `'main': 0`이 나옵니다. 둘 다 정상이며 지도는 제대로 동작합니다.
   셋째 줄이 `building`이면 큰 저장소의 첫 지도를 아직 만드는 중입니다. 알려 준 초만큼 기다린 뒤 다시 묻세요. 그동안에도 `search`는 답합니다.
   안 되면: `error daemon_unavailable: could not start the map server. Log: ...`는 서버가 안 떴다는 뜻입니다. `code-lanes doctor`를 돌리고 그 줄이 가리키는 로그를 읽으세요.

10. **지도를 읽기 좋게 다듬기.** 저장소마다 한 번 합니다. 폴더 이름뿐인 지도가 프로그램이 하는 일을 보여 주는 그림으로 바뀌는 단계입니다.
    `code-lanes map brief`는 저장소에 무엇이 있는지(프로그램을 시작하는 파일, 타이머와 스레드, 많이 쓰이는 파일, 확인된 호출)와 `.code-lanes/flow.json` 쓰는 법을 찍습니다. 이 파일이 단계 · 원 · 갈래의 이름을 정합니다. 글이 길고(보통 15~55KB) 파일 쓰는 법이 맨 뒤에 나오니 끝까지 읽으세요. 쓰는 도구가 긴 출력을 자르면 저장소 밖에 저장해 두고 나누어 읽습니다. 다른 저장소에서 같이 돌린 것이 덮어쓰지 못하게, 아래처럼 파일 이름에 저장소 폴더를 넣으세요. 안내의 첫 줄과 마지막 줄에도 저장소 이름이 나옵니다.

    ```
    f="/tmp/map-brief$(pwd | tr / -).txt"; code-lanes map brief > "$f" && wc -l "$f"
    f="/tmp/map-brief$(pwd | tr / -).txt"; sed -n '1,80p' "$f"    # 다음은 81,160p, 이렇게 마지막 줄까지
    ```

    시작 코드를 읽고 사용자의 언어로 이름을 붙여 파일을 쓴 뒤 검사합니다.

    ```
    code-lanes map check
    ```

    컴퓨터가 바쁘면 몇 분 걸릴 수 있으니 끊지 말고 기다리세요. 5초쯤 지나면, 그 뒤로도 이따금, 무엇을 기다리는지 표준 오류에 한 줄씩 나옵니다.
    고칠 것을 한 줄씩 알려 주고, 남은 것이 없으면 마지막 줄이 `pass`로 시작합니다(종료 코드 0). 파일이 올바르다는 뜻입니다. 그 줄에 `no open questions`(남은 물음 없음)가 있고 지도를 코드와 한 번 맞춰 읽었으면 지도가 다 된 것입니다. 남은 물음이 있으면 그 줄이 하나씩 말해 줍니다(조각난 갈래, 선이 없는 단계, 선이 너무 많은 갈래). `hint:` 줄(귀띔)은 남은 물음이 아닙니다. 한 번 살펴보고 나면 그대로 두어도 됩니다. 같은 출력에 갈래마다 어떻게 그려지는지를 글로 적은 줄(선에 적힌 말과 코드의 어느 자리에서 나왔는지까지), 그려지지 않은 호출, 화면 전체가 들어가는 창 크기가 함께 나옵니다. 읽고 파일을 다듬은 뒤 다시 돌리세요. 큰 지도에서는 출력이 깁니다(30KB 를 넘기도 합니다). 쓰는 도구가 자르면 안내처럼 저장해 두고 나누어 읽으세요.
    남은 물음이 없으면 지도를 코드와 한 번 맞춰 읽습니다. 적은 말과 이름이 사실인지는 `check`가 알 수 없기 때문입니다. 여기에 필요한 것은 `check`가 함께 찍습니다. 말을 적은 선마다 근거 줄의 글이, 그리고 400줄 이상인 파일을 대신하는 원이 나옵니다. 근거를 하나씩 열어 왼쪽 원이 정말 그것을 오른쪽 원에 넘기는지, 이 차례가 맞는지 보세요. 원의 이름이 그 코드가 하는 일의 대부분을 말하는지도 봅니다. 아니면 말을 고치거나 지우고(틀린 말보다 말이 없는 편이 낫습니다), 또는 `"parts"`로 파일을 나눈 뒤 `check`를 다시 돌리세요.
    끝나면 `code-lanes open`이 찍는 주소를 사용자에게 알려 줍니다. 주소에는 지도를 여는 키가 들어 있으니 사용자에게만 주고, 로그 · 보고서 · 커밋에 붙여 넣지 마세요.
    갈래가 다른 일의 원까지 지나가면 그 갈래의 `"only"`에 실제로 지나는 원만 적으세요. 그 원들 사이에 코드에서 나온 선은 틀린 지름길까지 모두 남습니다. 여러 일이 함께 쓰는 파일(라우트 표, API 모듈)은 뒤 단계마다 선을 따로 갖기 때문입니다. 일이 단계에서 단계로 넘어가는 길을 `"edges"`로 적고, 그 파일에서 나가는 선은 `"without": ["stage:node -> *"]`로 빼세요. 갈래는 대부분 둘 다 필요합니다. 갈래로 만들지 않은 일은 그냥 두면 됩니다. 그 원들은 지도 아래에 남고 `check`도 통과합니다. 저장소에 든 두 번째 프로그램이나, 다 만들었지만 아직 아무도 시작하지 않는 코드도 마찬가지입니다.
    사용자가 저장소에 파일이 생기는 것을 원하지 않으면 건너뜁니다. 자동 초안이 그대로 남습니다. AI가 받는 답의 정의와 호출은 어느 쪽이든 같고, 줄마다 붙는 `[층/폴더]` 표시만 달라집니다.

11. **사용자에게 AI 도구를 다시 열라고 알린 뒤** "`parse_config`는 어디에 정의돼 있고 누가 부르나? 파일과 줄 번호까지"처럼 물어보게 합니다. AI는 `find`와 `refs`를 불러야 합니다.

선택: 사용자가 원할 때만 [훅](#선택-훅). 지우는 법은 [지우기](#지우기)에 있습니다.

## 쓰는 법

AI에게는 읽기 전용 도구 여덟 개가 보입니다. 9단계처럼 직접 불러 볼 수도 있습니다.

| 도구 | 답하는 물음 | 주요 인자 |
|---|---|---|
| `find` | 이 함수 · 클래스 · 메서드 · 파일 · 지도의 원은 어디에 정의돼 있나? | `query`, `kind`(`symbol`, `file`, `node`) |
| `refs` | 누가 부르나, 무엇을 부르나, 어떤 테스트가 다루나? | `symbol`(이름, `Owner.name`, `file:line`, `file:name`, 또는 `Button.vue` 같은 화면 조각 파일), `direction`(`callers`, `callees`, `tests`), `depth` 1~5 |
| `impact` | 이 파일들을 고치면 그것을 쓰는 파일(두 단계까지)과 돌려야 할 테스트는? 인자가 없으면 아직 커밋하지 않은 변경을 기준으로 합니다. | `files[]` 또는 `since`(Git 리비전) |
| `trace` | 함수 A에서 함수 B까지 어떻게 가나? 직접 호출로 이어지는 가장 짧은 경로들. 경로를 글자 그대로 쓴 HTTP 호출도 건너서 잇습니다. | `from`, `to`, `max_depth` |
| `overview` | 저장소 모습은? 층 · 폴더 · 많이 쓰이는 파일 · 많이 불리는 함수. | `node`, `detail`(`brief`, `full`) |
| `search` | 글자 · 정규식 찾기. `pattern`은 기본이 글자 그대로이고, `literal: false`를 주면 정규식으로 찾습니다. 찾은 줄마다 그 줄이 속한 함수를 보여 줍니다. 지도를 만드는 중에도 답합니다. | `pattern`, `literal`, `path_glob` |
| `file` | 파일 하나: 안에 든 함수, 이 파일을 쓰는 파일, 이 파일이 쓰는 파일, 테스트. | `path` |
| `routes` | HTTP 라우트와 처리 함수. | `query` |

모든 도구는 `project`(프로젝트 id나 저장소 절대 경로, 기본은 AI를 띄운 저장소), `limit`(기본 20, 최대 100), `offset`도 받습니다.

답 읽는 법(작은 예제 저장소에서 얻은 실제 출력):

```
refs shop-main-c318be6a@0fd020e fresh | callers of Apply (internal/pricing/pricing.go:13): 1, tests: 0
internal/pricing/pricing.go:9 Total [s2/internal] ?
```

- 첫 줄은 `도구 project@commit 상태 | 요약`입니다. 상태는 `fresh`(지도가 저장소와 맞음), `stale`(지도를 다시 읽는 중이라 답이 최신이 아닐 수 있음), `provisional`(타입 엔진이 아직 읽는 중이라 호출자가 빠졌을 수 있음, 몇 초 뒤 다시), `building`(첫 빌드 중, 알려 준 초 뒤에 다시)입니다.
- 결과 줄은 `path:line name [층/폴더]` 꼴입니다. `refs` 답에서는 줄마다 끝에 `!`(확실: 원문에서 읽었거나 타입 읽개가 확인) 또는 `?`(짐작: 믿기 전에 적힌 줄을 읽으세요)가 붙습니다. `find`와 `file` 답의 줄에는 그 대신 `callers=`와 `tests=` 수가 나옵니다. `callers=3 (+2 ?)`는 아는 부르는 곳이 셋이고, 같은 파일에 같은 이름의 정의가 여럿이라 그중 어느 것을 부르는지 가리지 못한 곳이 둘 더 있다는 뜻입니다. `refs`는 그런 곳도 `?`를 붙여 보여 주고, 까닭을 `note:` 줄에 적습니다.
- `note:` 줄은 읽지 못했거나 풀지 못한 것을 알려 주고, 설치해서 풀 수 있는 것이면 무엇을 설치할지도 적습니다. 예: `note: Python: the ty type checker is not installed, so 3 calls like obj.m() or self.m() are unresolved; callers and tests can be missing. Use search.` 뒤에 `ty` 설치 방법이 이어집니다.
- 답은 영어 ASCII 글입니다. 파일 경로와 코드 줄은 있는 그대로 보여 줍니다.

저장소에서 첫 질문을 하면 그 저장소가 등록되고(Git 저장소만, 일반 폴더는 `code-lanes add <폴더>`) 지도가 백그라운드에서 만들어집니다. 서버가 꺼져 있으면 첫 질문이 서버를 띄우니 따로 띄울 필요가 없습니다. 지도는 늘 최신으로 유지합니다. 파일을 저장하면 리눅스가 바로 알려 주고(inotify), 그 기능을 쓸 수 없는 곳에서는 서버가 1초마다 살핍니다.

## 지도 화면

```sh
code-lanes open
```

지금 있는 저장소의 지도 화면 주소를 찍고, 등록이 안 돼 있으면 등록합니다. 예: `http://127.0.0.1:PORT/project-1a2b3c4d?key=...`. 이 주소를 브라우저에서 여세요. 서버가 꺼져 있으면 먼저 띄우고, 띄우지 못하면 `code-lanes: <안내 글>`을 찍고 종료 코드 1로 끝납니다. Git 저장소가 아닌 폴더에서는 `code-lanes: not_a_git_repo`가 나오니 먼저 `code-lanes add <폴더>`로 등록하세요.

화면은 `127.0.0.1`에서만 열립니다. 주소의 `key`는 서버를 띄울 때마다 무작위로 새로 만드는 값이고, 처음 열면 쿠키에 저장됩니다. 키가 없는 요청은 `401`을 받습니다. 서버는 정해 둔 기본 포트를 먼저 쓰고 이미 쓰는 중이면 빈 포트를 잡습니다. 찍힌 주소에는 늘 실제 포트가 들어 있습니다. 포트를 직접 정하려면 `code-lanesd daemon --port <포트>`로 띄우거나, 서버를 띄우는 프로그램(AI 도구)의 환경에 `CODE_LANES_PORT=<포트>`를 주세요.

화면 구성: 왼쪽에 프로젝트 목록(이름, 불러온 프로젝트는 단계 · 원 · 선 수까지), 가운데에 지도(입구에서 바탕까지 단계, 폴더 · 모듈 · 파일마다 원 하나(파일이 둘 이상 들어 있으면 파일 수도 표시, 읽개가 읽지 않는 파일도 세고, 함수로 나눈 파일은 나눠 든 원마다 셉니다), 원 사이의 호출 · import 선, 선이 없는 원과 여러 단계가 함께 쓰는 원을 따로 모은 "흐름 밖" 묶음), 오른쪽에 그 저장소에서 일하는 AI의 실시간 길(훅을 켜면 채워집니다)과 원 목록(제목 "원"). 원이나 선을 누르면 자세히 나오고 `/`는 찾기 칸으로 갑니다. 지도는 제 칸 안에서 스크롤되므로, 전체를 한 장으로 찍으려면 창이 높아야 합니다. 크기는 `code-lanes map check`가 알려 줍니다(작은 갈래 하나면 1920 x 1500픽셀쯤, 큰 갈래 넷이면 1920 x 3600픽셀쯤입니다). 원 이름은 한 줄에 20자쯤 들어갑니다(한글 · 한자 · 가나는 10자쯤). 머리에는 기준 브랜치 · 커밋 · 만든 때, 연결 표시, 화면 언어를 바꾸는 `EN` / `KO` 단추가 있습니다. 처음에는 영어로 나오니 한국어로 보려면 `KO`를 누르세요.

이름을 붙이기 전에는 자동 초안이 나옵니다. 원은 폴더이고(코드가 대부분 한 폴더에 있으면 파일 하나씩), 단계는 호출의 깊이입니다. `code-lanes map brief`와 `code-lanes map check`로 AI가 각 부분이 하는 일을 적은 지도로 바꿀 수 있습니다(위 10단계). 파일 하나가 여러 단계의 일을 하면 `.code-lanes/flow.json`의 `parts`로 함수 단위로 나눌 수 있어, 그 단계들이 원 하나가 아니라 따로따로 보입니다. 지도는 저장소에 있는 이 파일 하나입니다. 커밋하면 함께 쓰고, 지우면 초안으로 돌아갑니다.

지도에는 원문에서 읽었거나 타입 읽개가 확인한 호출과 import 가운데 앞 단계에서 뒤 단계로 가는 것을 그립니다. 같은 단계의 두 원 사이는 한쪽만 다른 쪽을 부를 때 짧은 화살표로 그립니다. 앞 단계로 되돌아가는 호출은 그리지 않습니다(`.code-lanes/flow.json`이 있는 지도라면 `code-lanes map check`가 적어 줍니다). 짐작 선은 그림에서 빼고 AI 답에서 `?`로 보여 줍니다. 답에서 `?`가 붙는데도 그리는 선이 세 가지 있습니다. 프로젝트 안의 인터페이스를 거치는 Go 호출(그 구현들로 긋습니다), 한 파일에 같은 이름의 정의가 여럿인 이름을 부르는 호출, `flow.json`의 `parts`로 파일을 나눴을 때 그 파일 안 함수끼리의 호출입니다. `io.Writer` 같은 표준 라이브러리 인터페이스를 거치는 Go 호출은 그리지 않습니다.

## 선택: 훅

훅이 없으면 AI가 알아서 도구를 부릅니다. 훅을 켜면 code-lanes가 도울 수 있을 때 먼저 말을 겁니다. `code-lanes setup --agent claude --scope user`(`--no-hooks` 없이)가 Claude Code의 `settings.json`에 아래를 더합니다. 내가 넣어 둔 훅은 그대로 남습니다.

- `assist`(`Grep` · `Glob` · `Read` · `Bash`와 code-lanes 자체 도구 앞): 찾거나 읽는 심볼 · 파일을 지도가 알면 짧은 글을 덧붙입니다. 예: `code-lanes: Total defined internal/pricing/pricing.go:4 | callers: cmd/server/main.go:11 quote`. 도구 호출을 막지 않고(아래 `--strict`를 켰을 때는 예외), 늘 종료 코드 0이며, 200ms 안에 끝나고, 서버가 꺼져 있으면 글을 덧붙이지 않고 백그라운드에서 서버만 띄웁니다.
- `trace`(도구 뒤 · 질문 보낼 때 · 멈출 때 · 하위 에이전트가 시작하거나 끝날 때): 등록된 프로젝트의 작업 기록을 내 컴퓨터의 `~/.cache/code-lanes/trace/events.jsonl`에 적습니다. 시각 · 호스트 이름 · 세션 id · 도구 이름 · 파일 경로가 들어갑니다. 우리가 열어 본 기록에는 질문 글도 파일 내용도 없었습니다. 지도 화면의 "실시간 길"이 이것으로 그려집니다.

`--dry-run`으로 미리 볼 수 있습니다. Git 저장소 안에서 `code-lanes setup --agent claude --scope user --strict`를 실행하면, 그 저장소에서는 AI가 한 세션에서 code-lanes 도구를 한 번 부를 때까지 Claude Code의 찾기가 기다립니다. 그 저장소에만 적용되니 저장소마다 한 번씩 실행하세요. 파일 하나로 좁히지 않은 `Grep`과 하위 폴더까지 훑는 `Glob`, 그리고 `rg name src`처럼 `Bash`로 하는 찾기를 모두 막습니다. 한 세션에 세 번까지만 막고, 서버에 닿을 수 없을 때는 막지 않습니다. `--no-strict`로 끕니다. Codex는 새 훅을 `/hooks`에서 승인해야 합니다.

## 지우기

```sh
code-lanes uninstall --dry-run
code-lanes uninstall
```

`uninstall`은 `setup`이 적어 둔 것만 되돌립니다. 훅 설정 파일은 설치 전 바이트 그대로 되돌리고(내 훅 포함), code-lanes MCP 항목은 AI 도구의 공식 명령(`claude mcp remove`)으로 지우며, 서버를 끕니다. `CLAUDE.md` · `AGENTS.md` · `GEMINI.md`는 건드리지 않습니다(`--prompt-include`를 썼다면 더한 `@` 줄 한 줄만 다시 지웁니다). 실제 출력:

```
restored /home/you/.claude/settings.json
claude: removed the MCP server from /home/you/.claude.json
restart any running AI tool - a code-lanes server it still has open can start the map server again
```

(`--dry-run`은 아무것도 바꾸지 않습니다. 줄은 대부분 `would ...`로 나오지만, `restored <파일>`과 `removed <파일>`은 미리 보기에서도 과거형으로 나옵니다.) Claude Code는 어떤 서버든 `claude mcp remove` 뒤에 `~/.claude.json`에 빈 `"mcpServers": {}`를 남깁니다. code-lanes가 아니라 Claude Code의 동작입니다.

`code-lanes uninstall --purge`는 code-lanes의 자체 자료까지 지웁니다. 프로젝트 등록부(`~/.config/code-lanes` 안, code-lanes가 쓰지 않은 파일은 남깁니다)와 지도 · 로그(`~/.cache/code-lanes`)입니다.

## 지원 언어

**code-lanes는 언어와 파일 형식 174개를 읽으며**, 어느 언어든 따로 깔 것은 없습니다. 배포 파일에 든 문법 읽개 `code-lanes-tsread`가 그 언어에 있는 만큼 정의 · 호출 · import를 찾습니다(TOML이나 XML 같은 설정 파일은 셋 다 없을 수 있고, 그때는 지도에 파일로만 나옵니다). 174개 가운데 113개는 언어마다 실제 공개 저장소 한두 곳에서 돌려 보았습니다. 그 가운데 저장소에서 함수 · 클래스 같은 이름을 30개 이상 뽑아, code-lanes가 정의를 찾아내는지 시험할 수 있었던 언어는 다음과 같습니다.

Ada, Agda, Apex, ArkTS, 어셈블리, Awk, Bash, Bicep, C, C++, C#, CFML, Clojure, CMake, Common Lisp, Crystal, CUDA, D, Dart, Dockerfile, Elixir, Elm, Emacs Lisp, Erlang, F#, fish, Fortran, GDScript, Gleam, GLSL, Go, GraphQL, Groovy, Haskell, HCL(Terraform), Java, JavaScript, Jsonnet, Julia, just, Kconfig, Kotlin, Lua, Makefile, MATLAB, Nim, Objective-C, OCaml, Odin, Pascal, Perl, PHP, PowerShell, Protocol Buffers, Python, QML, R, Racket, Ruby, Rust, Scala, Scheme, SCSS, Solidity, Svelte, Swift, TypeScript(TSX 포함), Verilog, VHDL, Zig.

113개 가운데 나머지도 읽습니다. 다만 표본에 그런 이름이 30개가 안 됐거나 이름 시험을 하지 않았습니다(Astro, CSS, HTML, JSON, Nix, Starlark, Tcl, TOML, Vue, YAML 등). 그 밖의 61개(Luau, Mojo, Visual Basic 등)는 실제 저장소에서 잰 값을 아직 공개하지 않았습니다. 언어마다 작은 예제가 있고, 빌드할 때마다 그것으로 검사합니다. 언어마다 잰 값은 [docs/languages.md](docs/languages.md)(영어)에 모두 있습니다. 읽히는 정도는 언어마다 다릅니다. 문법만으로 알 수 있는 만큼에 따라 확실한 선으로 그려지는 호출과 `?`로 남는 호출의 비율이 달라집니다. 위 목록은 정의를 찾는지만 본 것입니다. 표본에서 어셈블리 · Dockerfile · GraphQL · HCL · Makefile은 그려진 호출이 없고, Odin은 2개뿐입니다(2,583개는 `?`로 남음). `code-lanes-tsread langs`는 언어마다 파일 확장자를 보여 줍니다.

**몇몇 언어에는 읽개가 하나 더 있습니다.** 문법만으로 알 수 없는 호출을 마저 풉니다. 아래 표는 그 언어들과, 추가 읽개를 지도 서버가 아직 쓰지 못하는 Java만 적은 것이고, 지원 언어 목록이 아닙니다. 마지막 칸의 것이 없어도 그 언어는 문법 읽개로 읽습니다.

| 언어 | 추가 읽개 | 추가 읽개에 필요한 것 |
|---|---|---|
| Go | `code-lanes-golite`(go/types) | 프로젝트의 `go.mod`. 그 밖에 실행할 때 필요한 것은 없음(Go 표준 라이브러리 타입은 `go-std/`나 깔린 Go에서 옴) |
| TypeScript · JavaScript | `readers/ts`(TypeScript 컴파일러 API) | `node` 18 이상, 프로젝트의 `tsconfig.json` |
| Python | `readers/py` | `python3` 3.8 이상. `ty` 타입 검사기도 함께 까세요(`uv tool install ty`나 `pipx install ty`). `obj.m()` 호출을 풂. 없어도 돌지만 많은 호출을 놓침: prompt-toolkit에서 99% 대신 60%, 다른 저장소 셋에서 96% 대신 83%를 찾음 |
| Rust | rust-analyzer. 없으면 문법만 읽는 `code-lanes-rsyn`(syn) | 프로젝트의 `Cargo.toml`. rust-analyzer는 선택(`rustup component add rust-analyzer rust-src`, `cargo`와 `python3`도 필요)이며 메서드 호출을 풂. 프로젝트나 그 위 폴더의 `.cargo/config.toml`(내 `~/.cargo`는 빼고 봄)에 code-lanes가 해가 없다고 아는 것 말고 다른 설정이 하나라도 있으면 rust-analyzer에 묻지 않음. `[env]`, `linker`, `runner`뿐 아니라 `[source]`(vendor로 받아 둔 crate), `[registries]`, `[net]`도 해당함. `rust-project.json`이 있거나, `rust-toolchain.toml`이 `path`를 가리키거나, `rust-analyzer.toml`에 편집기 표시 말고 다른 설정이 있을 때도 묻지 않으며, 그때는 답에 `note:`가 붙고 메서드 호출이 많이 빠짐. 이미 `~/.cargo`에 있는 crate만 읽고 아무것도 내려받지 않음. 의존 패키지가 빠져 있으면 답에 `note:`가 붙고 일부 선이 빠짐(ripgrep은 4,259개 중 290개가 빠짐). `cargo fetch`를 돌리면 다음에 Rust 파일을 고칠 때 읽음. 서버를 띄우는 프로그램의 환경에 `CARGO_NET_OFFLINE=false`를 주면 내려받기를 허용함(프로젝트가 정한 도구 모음도 받을 수 있음). 프로젝트에 `Cargo.lock`을 새로 남기지 않음. 다만 이미 있는 낡은 `Cargo.lock`은 옛 Rust 도구 모음에서 cargo가 스스로 맞춰 고침(1.78~1.85에서 봄, 1.90부터는 그렇지 않음) |
| PHP | 없음. `readers/php`가 `include` · `require` 경로를 따라가 문법 읽개의 줄에 보탬 | `php` 8.1 이상(없으면 문법 읽개만 PHP를 읽음) |
| Java | 지도 서버에는 없음(`readers/java`는 클래스 경로가 필요한데 서버가 넘겨줄 수 없음) | 없음. 문법 읽개만으로 읽음 |

소스 저장소의 `readers/tree-sitter/queries`에 언어마다 폴더와 테스트 픽스처가 있고, `code-lanes-tsread check`가 모두 돌립니다(마지막 줄은 `fixtures 174, failed 0`, 종료 코드 0).

## 숫자

**호출을 제대로 찾나?** 저장소 전체에서 이것을 세려면 컴파일러나 타입 검사기로 만든 정답표가 있어야 하는데, 지금까지 다섯 언어의 정답표를 만들었습니다. 이 시험의 범위가 다섯 언어일 뿐, 읽는 언어가 다섯이라는 뜻은 아닙니다. 열한 언어는 호출을 100개까지 뽑아 따로 확인했고([docs/measurements.md](docs/measurements.md), 영어), 113개 언어에서 잰 값은 [docs/languages.md](docs/languages.md)(영어)에 있습니다. 2026년 12월 16일에 미리 적어 둔 규칙으로, code-lanes를 한 번도 돌려 보지 않은 공개 저장소를 언어마다 셋씩 15곳 뽑았습니다. 표의 값은 파일 사이 호출 가운데 찾은 비율이고, 괄호 안은 code-lanes가 그렸지만 정답표(컴파일러나 타입 검사기로 만든 표)에 없는 호출의 수입니다. 호출은 모두 68,156개이고 테스트 코드는 뺐습니다 [1].

| | 첫 실행, 처음 보는 코드 | 12월 24일 빌드 |
|---|---|---|
| Go | 99.6 % (0) | 99.9 % (0) |
| TypeScript | 99.7 % (0) | 99.7 % (0) |
| Python | 95.7 % (17) | 95.9 % (17) |
| Java | 84.8 % (10) | 93.6 % (4) |
| Rust | 37.8 % (7) | 60.6 % (7) |
| **모두** | **76.4 % (34)** | **85.2 % (28)** |

새 코드에서 어떤지를 말해 주는 것은 첫 실행입니다. 그 뒤 이 결과를 보고 Go · Python · Java · Rust 규칙을 고쳤습니다. Rust가 약합니다. 세 저장소 모두 code-lanes가 rust-analyzer에 묻지 못하게 하는 cargo 설정이 있습니다. Python 값은 `ty`가 있을 때의 값입니다.

**얼마나 빠르고 메모리를 얼마나 쓰나?** 공유하는 리눅스 컴퓨터 한 대에서 8코어에 묶어, code-lanes를 만들며 써 온 저장소 넷에서 쟀습니다. 12월 24일에 만든 빌드 둘로 쟀고, 컴퓨터에는 `node` · `ty` · rust-analyzer가 깔려 있었습니다.

| | hcl (Go) | prompt-toolkit (Python) | graphql-js (TypeScript) | ripgrep (Rust) |
|---|---|---|---|---|
| 찾은 파일 사이 호출(정답표의 %) | 100 | 98.8 | 99.9 | 100 |
| 그렸지만 정답표에 없는 호출 [2] | 0 | 379 | 0 | 0 |
| 처음부터 색인(초) | 1.5 | 4.8 | 6.7 | 13.5 |
| 색인하는 동안 최고 메모리(MB) | 114 | 125 | 526 | 789 |
| 저장한 수정이 답에 나오기까지(초, 수정 종류별 중앙값 가운데 가장 작은 값과 가장 큰 값) [3] | 0.14 - 0.17 | 0.70 - 1.9 | 0.35 - 0.61 | 재지 않음 |

메모리 줄은 리눅스의 큰 페이지(transparent huge pages)를 끄고 따로 잰 값이고, 초는 이 컴퓨터의 설정대로 켠 채 잰 값입니다. MCP 질문 하나는 1.6~2.2 ms 걸립니다(중앙값, hcl과 prompt-toolkit). 정답이 있는 질문 72개(hcl · prompt-toolkit · graphql-js에 24개씩) 가운데 65개를 맞혔습니다 [4].

[1] Go와 Rust는 정답표를 만든 엔진이 code-lanes가 쓰는 것과 같고 TypeScript도 가까운 사이라, 거기서 맞는 것은 Python과 Java에서 맞는 것보다 증거로서 약합니다. 확실하다고 그린 선만 세고 `?`를 붙인 선은 세지 않았습니다. 괄호에 넣지 않은 것도 있습니다. 정답표에 자리는 있지만 보통 호출로 적혀 있지 않은 것(변수에 담긴 함수, 매크로, 타입, 이름만 적은 곳)으로, 첫 실행 때 1,513개, 12월 24일 빌드에서 1,971개입니다.

[2] 정답표에는 빈 곳이 있습니다. 379개는 지역 이름을 거친 호출입니다(`handle = key_bindings.add` 다음에 `handle(...)`). Pyright로 만든 표에는 이런 호출이 없습니다. 이런 호출을 정답표에 더하면 379개가 13개로 줄어듭니다.

[3] 읽개가 떠 있을 때의 값이고, 수정은 prompt-toolkit이 세 종류, 나머지는 네 종류입니다. 한 번 한 번은 더 늦을 수 있습니다(graphql-js에서 가장 늦은 것이 0.98초). 타입 읽개는 20초에서 10분쯤 쉬면 멈추고, 그 뒤 첫 수정은 hcl 0.49초, prompt-toolkit 4.3초, graphql-js 5.5초가 걸렸습니다.

[4] code-lanes를 만든 쪽이 짠 스크립트가 정답표에서 정해 둔 씨앗 값으로 뽑은 질문입니다. `node`와 `ty`가 있을 때의 값입니다.

TypeScript와 Rust는 작은 저장소에서도 많이 듭니다. TypeScript 컴파일러나 rust-analyzer가 함께 읽기 때문이고, 색인도 ripgrep이 넷 가운데 가장 느렸습니다. 아주 큰 Python 코드(52만 줄)는 51초와 465 MB가 들었습니다. 모든 값과 잰 조건, 열한 언어를 더 본 표본(code-lanes가 호출을 적게 찾는 언어도 있습니다), 재지 않은 것은 [docs/measurements.md](docs/measurements.md)(영어)에 있습니다.

## 한계

- **타입 읽개는 선택입니다.** 없으면 문법이 타입을 알 수 없는 값의 호출(`obj.m()`, `self.m()`)이 빠질 수 있고, Go · TypeScript · Python · Rust · PHP · Java에서는 영향을 받을 수 있는 답에 `note:`로 알려 줍니다. 타입 읽개가 아예 없는 언어(Ruby · C++ · Kotlin 등)의 답에는 이 `note:`가 붙지 않습니다. 문법 읽개 자체가 없으면 정의를 전혀 못 찾습니다.
- **타입이 없는 값.** Python과 JavaScript에서, 타입이 어디에도 적혀 있지 않은 값의 메서드 호출(`def f(req): req.copy()`)은 타입 읽개가 있어도 풀리지 않습니다. 이 점은 부르는 곳이 하나도 없다는 답에서만 알려 줍니다. 얼마나 자주 있는지는 코드에 달려 있습니다. `ty`에 물은 호출 가운데 답이 없던 것은, 타입을 적어 둔 `rich`에서 2,614개 중 144개, 거의 적지 않은 `requests`에서 167개 중 67개였습니다. 이 가운데 일부는 다른 패키지로 가는 호출입니다. 메서드를 두고 "아무도 안 부른다"는 답에 기대기 전에 `search`로 확인하세요.
- **읽지 않는 파일.** 2 MiB를 넘는 파일은 읽지 않고(`note: limit max_file_bytes=2097152 ...`), 저장소에서 앞 100,000개 파일만 읽으며, 아는 언어가 없는 파일(데이터 · 글 · Markdown)은 이름만 올립니다(`note: listed without reading: ...`). 이름만 올린 파일은 지도에 안 보이는 사용처가 있을 수 있습니다.
- **짐작 선.** 읽개가 증명하지 못한 선은 `?`로 표시하고, [지도 화면](#지도-화면)에 적은 세 가지를 빼고는 지도에 그리지 않습니다. 답에 선이 없다는 것은 "못 찾음"이지 "안 쓰임"이 아닙니다. 지도에서는 앞 단계로 되돌아가는 호출이라 그리지 않은 것일 수도 있습니다.
- **실행할 때 정해지는 동작.** 실행 중에 정해지는 호출, 생성 코드, 글자 그대로 쓰지 않은 경로의 HTTP 호출은 따라가지 않습니다. `routes`가 함께 보여 주는 부르는 쪽은 경로를 글자 그대로 쓴 곳뿐입니다.
- **프로젝트 코드는 실행하지 않습니다.** 읽개는 빌드 스크립트 · 매크로 · 프로젝트 안의 도구를 돌리지 않습니다. 그래서 코드를 돌려야 생기는 소스(빌드 때 만드는 파일)는 보이지 않습니다.
- **Git 저장소.** Git 저장소는 자동으로 등록됩니다(작업 트리마다 따로). 그 밖의 폴더는 `code-lanes add <폴더>`가 필요하고, 홈 폴더와 `/`, 다른 사용자가 소유한 폴더(`code-lanes: not_owned`)는 거절합니다.
- **자원.** 서버는 프로젝트를 최대 여덟 개까지 올려 두고, 15분 동안 묻지 않은 프로젝트는 재우며, 30분 동안 붙은 것이 없으면 끝납니다. 지도 한 번 만들기는 10분이 넘으면 멈춥니다. 상주 읽개(타입 읽개로, 유휴 메모리의 대부분을 차지합니다)는 한동안 쓰지 않으면(다시 띄우는 데 걸리는 시간에 따라 20초에서 10분) 멈추고, 작은 `tsconfig.json`을 맡은 TypeScript 읽개는 다 읽는 즉시 재웁니다(`CODE_LANES_TS_SLEEP_MS=0`이면 계속 띄워 둡니다). 읽개가 멈춰도 지도와 색인은 남아 계속 답합니다. 다음 수정이 읽개를 다시 띄우므로 그 수정은 읽개가 처음 읽는 시간만큼 늦게 반영되지만, 고치기 조금 전에 그 파일을 `impact`로 물었다면 늦어지지 않습니다. `CODE_LANES_REST_SECS=0`이면 읽개를 멈추지 않습니다. 지도 만들기와 읽개는 CPU와 디스크 우선순위를 낮춰 돌리므로 같은 컴퓨터의 다른 서비스가 제 몫을 그대로 씁니다(`CODE_LANES_NICE=0`이면 낮추지 않습니다). 그래서 이미 꽉 찬 컴퓨터에서는 첫 지도를 만드는 데 더 오래 걸립니다.
- **플랫폼.** 리눅스 전용이며 x86_64에서 테스트했습니다.
- **다른 AI 도구.** `setup`은 Codex CLI · Gemini CLI · OpenCode도 그 도구의 공식 명령으로 등록하거나 손으로 넣을 줄을 보여 줍니다. 실제 도구로 테스트한 것은 Claude Code뿐입니다.
- **깨끗한 컨테이너 확인.** 배포 파일을 인터넷이 없는 Rocky Linux 9.6 · Ubuntu 22.04 · Debian 12 컨테이너(x86_64)에서 풀고, 설치하고, 질문하고, 지도를 만들고, 지우는 데까지 확인했습니다. 거기서 돌려 보지 못한 것은 Ubuntu와 Debian이 스스로 제공하는 git · python3 패키지(이미지에 둘 다 없어 호스트의 git과 독립 실행 Python을 붙여 썼습니다), PHP 읽개, `ty` · rust-analyzer 엔진, Java 처리 경로, TypeScript 읽개 패키지의 `npm ci`입니다. PHP 읽개 · `ty` · rust-analyzer는 배포판이 주는 패키지를 쓰는 다른 두 컨테이너에서 따로 확인했습니다. Ubuntu 22.04(Node.js 12, PHP 8.1, Python 3.10)와 Debian 12(Node.js 22, Python 3.11, rustup 도구 모음 1.78부터 1.100까지)입니다. 거기서 없거나 낡은 도구는 받는 법과 함께 알려 주었고, 서버가 켜져 있는 동안 깐 도구는 다음 수정부터 쓰였으며, 저장소에 남는 파일은 없었습니다.

## 명령

| 명령 | 하는 일 |
|---|---|
| `code-lanes setup [--agent claude\|codex\|gemini\|opencode]... [--scope user\|project] [--no-hooks] [--strict\|--no-strict] [--prompt-include] [--dry-run]` | MCP 서버(와 훅)를 AI 도구에 등록합니다. `--scope project`는 그 AI 도구의 프로젝트 설정 파일을 저장소 안에 씁니다(Claude Code는 `.mcp.json`과 `.claude/settings.local.json`). 훅 파일에는 이 컴퓨터의 경로가 들어 있으니 커밋하지 마세요. |
| `code-lanes uninstall [--purge] [--dry-run]` | `setup`이 한 일을 되돌리고 서버를 끕니다. |
| `code-lanes doctor [--json]` | 실행 파일 · 서버 · 프로젝트 · 등록 · 훅 · 훅 속도를 점검합니다. 종료 코드 1은 `fail`이 있을 때만입니다. |
| `code-lanes mcp [--warm]` | 표준 입출력으로 도는 MCP 서버. AI 도구가 띄웁니다. `--warm`은 지금 저장소의 지도를 만들고 끝날 때까지 기다린 뒤 지도 서버를 끕니다. 이미 돌고 있던 서버도 꺼집니다. 다음 질문이 서버를 다시 띄우며, 이때 화면 주소가 새로 바뀝니다. |
| `code-lanes open` | 지금 저장소의 지도 화면 주소를 찍습니다. 서버가 꺼져 있으면 먼저 띄웁니다. |
| `code-lanes find <이름>`, `code-lanes file <경로>`, `code-lanes impact`, `code-lanes trace <이름>` 등 | 돌고 있는 지도 서버에 터미널에서 묻습니다. `code-lanes trace <이름>`은 함수 하나에서 호출을 따라갑니다. `--up`은 부르는 쪽, `--down`은 부르는 것, 둘 다 없으면 양쪽입니다. A에서 B까지 가는 길은 AI가 쓰는 `trace` 도구에만 있습니다. 서버를 띄우지는 않으니 `code-lanes open`을 먼저 실행하세요. 전체 목록은 `code-lanes --help`에 나옵니다. |
| `code-lanes map brief` / `code-lanes map check` | AI가 `.code-lanes/flow.json`을 쓰는 데 필요한 것을 찍기 / 그 파일 검사. 고칠 것이 남으면 `check`의 종료 코드는 1입니다. |
| `code-lanes add <폴더>` / `code-lanes remove <폴더>` | 폴더를 등록하거나 뺍니다(서버가 꺼져 있으면 먼저 띄웁니다). |
| `code-lanesd daemon [--port <포트>] [--web <폴더>]` | 지도 서버를 직접 띄웁니다. 보통은 첫 질문이 띄웁니다. |

## 소스에서 빌드

Rust 도구 모음(1.97로 테스트)과 C 컴파일러가 필요합니다. 깨끗한 작업 사본에서:

```sh
cargo build --release
```

`target/release/`에 `code-lanes` · `code-lanesd` · `code-lanes-hook` · `code-lanes-tsread`가 생깁니다. 언어 수가 절반쯤이던 앞선 버전을 코어 48개 컴퓨터에서 다른 일이 도는 중에, crate를 미리 받아 둔 채 빌드했을 때 6분 37초, 가장 큰 단계에서 메모리 약 2 GB가 들었고, 결과는 같은 커밋의 앞선 빌드와 바이트까지 같았습니다. 이 버전은 같은 방법으로 재지 않았습니다.

선택 읽개:

```sh
(cd readers/go   && go build -o ../../target/release/code-lanes-golite .)     # Go 1.26 이상
(cd readers/rust && cargo build --release)                                   # 그 폴더의 target/release/code-lanes-rsyn
(cd readers/ts   && npm ci)                                                  # TypeScript 읽개 패키지
(cd readers/php  && composer install --no-dev)                               # PHP 읽개 패키지
```

그다음 [설치](#설치) 1단계처럼 파일을 놓습니다. 실행 파일은 `bin/`에, 그 옆에 `web/`과 `readers/`. `scripts/release.sh <폴더>`는 실행 파일을 모두 빌드하고 파일을 배치한 뒤 배포 파일까지 만듭니다. 먼저 위의 `npm ci`와 `composer install --no-dev` 줄을 실행해 두고, cargo가 crate를 더 내려받아야 하면 `CODE_LANES_RELEASE_ONLINE=1`을 주세요.

## 기여와 보안

틀린 줄을 알리는 법, 빌드와 시험, 언어를 더하는 법은 [CONTRIBUTING.md](CONTRIBUTING.md)에 있습니다. code-lanes가 이 컴퓨터에서 무엇을 하는지와 취약점을 비공개로 알리는 법은 [SECURITY.md](SECURITY.md)에 있습니다(둘 다 영어).

## 라이선스

code-lanes는 [MIT](LICENSE-MIT)와 [Apache-2.0](LICENSE-APACHE) 가운데 원하는 쪽을 골라 쓸 수 있는 이중 라이선스입니다. 쓰는 문법 crate와 도구의 라이선스는 [THIRD_PARTY.md](THIRD_PARTY.md)에, 전문은 [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt)에 있습니다. 지도 화면의 글꼴 Pretendard는 SIL Open Font License 1.1입니다(`web/fonts/Pretendard-LICENSE.txt`).
