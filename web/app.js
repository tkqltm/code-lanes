// 코드 구조 지도 — 실행 흐름을 갈래(가로줄)마다 단계(세로 칸) 차례로, 줄 뒤에 '어디서 도는가' 띠, 오른쪽에 실행 자리 · 결과,
// 그 위에 Claude 작업 길(실시간). 주소: / = 프로젝트 입구, /<프로젝트 id> = 그 프로젝트의 지도.
// 자료: GET /api/map(flow · places · outputs) · /api/node · /api/trace/recent · SSE /api/trace/stream
// (계약은 README 'API(계약)'). 한 원이 여러 갈래에 들면 갈래마다 같은 원을 두고 겹고리(공통)로 표시한다.
'use strict';
(function () {
  // ── 두 언어 ──────────────────────────────────────────────────
  // 화면 글의 열쇠는 한국어 글이다. 영어가 기본이고 머리의 EN · KO 단추로 바꾼다(localStorage code-lanes.lang, 누르면 다시 연다).
  // t(열쇠, …값): {0} 은 값, {0:one:many} 는 그 값이 1 인지에 따른 낱말. '##' 뒤는 같은 한국어를 영어에서 가르는 꼬리표라 화면에 안 나온다.
  // 표에 빠진 글 · t() 밖 한글은 cargo test 의 web_text_has_english 가 잡는다(자료를 견주는 줄은 끝에 i18n:data).
  const LANG = (() => { try { return localStorage.getItem('code-lanes.lang') === 'ko' ? 'ko' : 'en'; } catch (_) { return 'en'; } })();
  const EN = { // i18n:table
    // 머리 · 입구 · index.html
    '언어': 'Language',
    '영어': 'English',
    '한국어': 'Korean',
    '프로젝트': 'Projects',
    '실행 흐름 지도': 'Execution flow map',
    '갈래 고르기': 'Choose a lane',
    '원 · 경로 찾기': 'Find node or path',
    '원 찾기': 'Find a node',
    '실행 흐름 단계에서 실행 자리와 결과까지': 'From execution flow stages to runtime and results',
    '실시간 길': 'Live trail',
    '← 실시간 길': '← Live trail',
    '실시간 연결됨': 'Live',
    '연결하는 중': 'Connecting',
    '실시간 연결이 끊겼습니다 · 다시 잇는 중': 'Live connection lost · reconnecting',
    '기준 {0}': 'Base {0}',
    '커밋 {0}': 'Commit {0}',
    '만든 때 {0}': 'Built {0}',
    '[실행 자리: {0}]': '[Runtime: {0}]',
    '단계##fact': '{0:stage:stages}',
    '갈래##fact': '{0:lane:lanes}',
    '원##fact': '{0:node:nodes}',
    '선##fact': '{0:line:lines}',
    '단계 {0} · 원 {1} · 선 {2}': '{0} {0:stage:stages} · {1} {1:node:nodes} · {2} {2:line:lines}',

    // 지도 받기
    '지도를 불러오는 중입니다': 'Loading the map',
    '이 저장소의 지도 자료가 없습니다. 그래프를 만든 뒤 다시 불러오세요.': 'No map data for this repository. Build the graph, then reload.',
    '지도 자료를 불러오지 못했습니다.': 'Could not load the map data.',
    '지도를 만들지 못했습니다. 까닭은 서버 로그에 있습니다.': 'The map could not be built. See the server log for the reason.',
    '지도를 짓는 중': 'Building the map',
    ' · {0}초': ' · {0}s',
    '실행 흐름 자료가 없습니다. 지도를 다시 만든 뒤 불러오세요.': 'No execution flow data. Rebuild the map, then reload.',
    '이 저장소의 실행 흐름에 원이 없습니다.': "This repository's execution flow has no nodes.",
    '다시 불러오기': 'Reload',

    // 지도
    '흐름 밖': 'Outside the flow',
    '흐름 밖 · 이어진 선 없음': 'Outside the flow · no lines to the map',
    '흐름 밖 · 여러 단계가 함께 쓰는 바탕': 'Outside the flow · base shared by several stages',
    '실행 자리': 'Runtime',
    '실행 자리 {0}': 'Runtime {0}',
    '코드 단계': 'Code stages',
    '결과': 'Results',
    '결과##one': 'Result',
    '결과 {0}': 'Result {0}',
    '단계 {0} {1}': 'Stage {0} {1}',
    '단계 {0} · {1}': 'Stage {0} · {1}',
    '갈래': 'Lanes',
    '갈래 {0}': 'Lane {0}',
    '통과': 'Skip',
    '통과 {0}##stage': 'Skips {0}',
    '{0}, 파일 {1}개': '{0}, {1} {1:file:files}',
    ', 흐름 선 없음': ', no flow lines',
    ', 갈래 {0}곳 공통': ', shared by {0} {0:lane:lanes}',
    ', 도는 자리 {0}': ', runs on {0}',
    '원 {0}곳': '{0} {0:node:nodes}',
    '끝 → {0}': 'Ends → {0}',
    '{0} 에서': 'in {0}',
    ' · {0}번 · {1}': ' · {0}× · {1}',
    '되돌이 {0}': 'Loop {0}',
    ' 켜짐': ' on',
    ' 꺼짐': ' off',
    ' 외 {0}칸': ' +{0} {0:field:fields}',

    // 아래 도구 · 풀이 줄, 갈래 줄
    '도구': 'Tools',
    '도구##where': 'Tool',
    '풀이': 'Key',
    '표시 풀이': 'Legend',
    '흐름': 'Flow',
    '단계 안 차례': 'Order in a stage',
    '코드에서 찾은 흐름': 'Found in code',
    '도는 자리 띠': 'Runtime band',
    '여러 갈래 공통': 'Shared by lanes',
    '{0} 길': '{0} trail',
    '{0} 서버 길': '{0} server trail',
    '다른 서버 길': 'Other server trail',
    '고친 걸음': 'Edit step',
    '읽기 · 실행으로 들름': 'Visited to read or run',
    '지나간 단계': 'Passed stage',
    '거꾸로 건너뜀': 'Backward jump',
    '다른 가지에서 고치는 중({0} 에 아직 안 합침 · {1}일 넘게 커밋 없으면 빈 마름모)': 'Changing on another branch (not merged into {0} yet · hollow diamond after {1} days without commits)',
    '같은 원(줄 바꿈)': 'Same node (row change)',
    '지금': 'Now',
    '모두': 'All',

    // 작업자 · 지금 작업 · 실시간 길
    '새 입력': 'Prompt',
    '읽음': 'Read',
    '찾음': 'Search',
    '고침': 'Edit',
    '실행': 'Run',
    '언급': 'Mention',
    '맡김': 'Delegate',
    '끝': 'Done',
    '주 세션 {0}': 'Main session {0}',
    '하위 · {0}': 'Sub · {0}',
    '하위 작업': 'Subtask',
    '하위 작업 {0}': 'Subtask {0}',
    '{0} 주 대화': '{0} main chat',
    '{0} 하위 에이전트': '{0} subagent',
    '{0} 워크플로 하위': '{0} workflow agent',
    '그 밖': 'Other',
    '{0}초 전': '{0}s ago',
    '{0}분 {1}초 전': '{0}m {1}s ago',
    '지금 작업': 'Working now',
    '지금 ': 'Now ',
    '없음': 'None',
    ' · 마지막 {0}': ' · last {0}',
    ' 외 {0}': ' +{0}',
    '원 못 찾음': 'No node found',
    '겹침': 'Overlap',
    '겹침: ': 'Overlap: ',
    ' 쉼': ' idle',
    ' 작업 중': ' working',
    ' 작업 중 · ': ' working · ',
    ' 읽음 · ': ' read · ',
    '어디인지 모르는 실행 {0}': 'Run in unknown place {0}',
    '저장소 뿌리': 'Repository root',
    '시험': 'Test',
    '시험 · 관문': 'Test · gate',
    '명령': 'Command',
    '세션 {0}': 'Session {0}',
    '일하는 AI 없음': 'No AI working',
    ' 작업자 {0} · 단계 {1} · 원 {2}곳': ' {0} {0:agent:agents} · {1} {1:step:steps} · {2} {2:node:nodes}',
    ' · 끝남': ' · done',
    ' · 하는 중': ' · working',
    ' {0}명': ' ×{0}',
    '고친 뒤 시험 {0}번': 'Tests after edits: {0}',
    ' 단계만 밝게 보는 중': ' — only this step highlighted',
    '모든 단계': 'All steps',
    '← 뒤로': '← Back',
    ' (새 사건 {0})': ' ({0} new)',

    // 시험
    '시험 실행': 'Test run',
    '{0} 시작': 'started {0}',
    '도는 중': 'running',
    '끝남 {0}': 'ended {0}',
    '통과 {0}##test': '{0} passed',
    '실패 {0}': '{0} failed',
    ' · ✕ 실패 {0}': ' · ✕ {0} failed',
    ' · 건너뜀 {0}': ' · {0} skipped',
    '시험 파일 {0}개': '{0} test {0:file:files}',
    '이름은 파일 종류로 정함: 화면 글 파일 {0}': 'Named from file types: {0} UI {0:file:files}',
    '이름은 파일 종류로 정함: SQL 파일 {0}': 'Named from file types: {0} SQL {0:file:files}',
    '이름은 HTTP 선으로 정함: 받는 부름 근거 {0}': 'Named from HTTP lines: {0} incoming {0:call:calls}',
    '이 원의 코드를 부르는 시험 파일이 없습니다.': "No test files call this node's code.",

    // 원 목록 · 옆 칸(원 · 선 · 단계 · 갈래 · 상자)
    '원': 'Nodes',
    '찾은 원': 'Matches',
    '이 원을 부르는 원 수': 'Nodes that call this one',
    '들어옴': 'In',
    '이 원이 부르는 원 수': 'Nodes this one calls',
    '나감': 'Out',
    '맞는 원 없음': 'No matching nodes',
    '불러오는 중입니다.': 'Loading.',
    '원 자세히를 불러오지 못했습니다.': 'Could not load the node details.',
    '이 선은 지금 지도에 없습니다.': 'This line is not on the current map.',
    '이 원은 지금 지도에 없습니다.': 'This node is not on the current map.',
    '이 단계는 지금 지도에 없습니다.': 'This stage is not on the current map.',
    '이 갈래는 지금 지도에 없습니다.': 'This lane is not on the current map.',
    '이 통과는 지금 지도에 없습니다.': 'This skip is not on the current map.',
    '이 상자는 지금 지도에 없습니다.': 'This box is not on the current map.',
    '이 결과 상자는 지금 지도에 없습니다.': 'This result box is not on the current map.',
    '근거': 'Evidence',
    '근거 줄이 없습니다.': 'No evidence lines.',
    '근거는 앞의 {0}줄만 싣습니다.': 'Only the first {0} evidence lines are listed.',
    '최근 거쳐 간 기록': 'Recent visits',
    '거쳐 간 기록이 없습니다.': 'No visits recorded.',
    '파일 {0}': '{0} {0:file:files}',
    '파일 {0}개': '{0} {0:file:files}',
    ' · 파일 {0}': ' · {0} {0:file:files}',
    '기호 {0}': '{0} {0:symbol:symbols}',
    '흐름 선 없음 — {0}': 'No flow lines — {0}',
    '이어진 원': 'Connected nodes',
    '도는 자리': 'Runs on',
    '도는 자리 {0}': 'Runs on ({0})',
    '쓰는 갈래': 'Used by lanes',
    '쓰는 갈래 {0}곳({1})': 'Used by {0} lanes ({1})',
    '공통 — 갈래마다 같은 원': 'shared — the same node in each lane',
    '없습니다.': 'None.',
    '경로': 'Paths',
    '정의가 많은 파일': 'Files with most definitions',
    '코드 의존': 'Code dependency',
    '코드 의존 {0}': 'Code dependencies {0}',
    '통신': 'Connection',
    '통신 {0}': 'Connections {0}',
    '보내는 선': 'Outgoing lines',
    '받는 선': 'Incoming lines',
    '{0} · 부름 또는 가져오기': '{0} · call or import',
    ' · 근거 {0}줄': ' · {0} evidence {0:line:lines}',
    '통과하는 단계': 'Skipped stages',
    '품은 흐름 선 {0}': 'Flow lines inside {0}',
    '앞 실행 자리 상자에서 나오는 결과입니다.': 'A result that comes out of the runtime box before it.',
    '이 갈래만 밝게 보기': 'Highlight only this lane',
    '이 갈래만 밝게 보기 끄기': 'Stop highlighting this lane',
    '어디서 도는가': 'Where it runs',
    '{0} — {1} 단계부터': '{0} — from the {1} stage',
    '넘어오는 통신: {0}': 'Incoming connection: {0}',
    '끝에서 닿는 곳: {0}': 'Reaches at the end: {0}',
    '흐름 가운데서 시작하는 원': 'Nodes that start mid-flow',
    '단계마다 원': 'Nodes by stage',
    '통과 — {0}': 'Skip — {0}',
    '이 갈래의 선이 이 단계를 쓰지 않고 곧게 지나갑니다.': "This lane's lines run straight past this stage without using it.",
    '까닭': 'Why',
    '선 {0}': '{0} {0:line:lines}',
    '앞 층에서 오는 선 {0}': '{0} {0:line:lines} in',
    '뒤 층으로 가는 선 {0}': '{0} {0:line:lines} out',
    '가장 많이 불리는 원 {0} ({1}곳)': 'Most called: {0} ({1} {1:caller:callers})',
    '이름은 폴더 이름으로 짐작: {0}': 'Named from folder names: {0}',
    '(자동 초안)': '(auto draft)',
    '폴더 이름으로 만든 자동 초안입니다. AI 에게 맡기면 단계와 이름이 있는 지도가 됩니다.': 'Auto draft, named after folders. Your AI can draw the real map.',
    'AI 에게 할 말 복사': 'Copy the request',
    '복사했습니다': 'Copied',
    '`code-lanes map brief` 를 실행해 끝까지 읽고, 거기 적힌 대로 이 저장소의 지도를 그려 줘. 다 그리면 `code-lanes map check` 로 확인해 줘.': 'Run `code-lanes map brief`, read it to the end, and draw the map of this repository the way it says. Then check it with `code-lanes map check`.',
    '지나가는 선 {0}': 'Lines passing {0}',
    '이 자리를 지나는 갈래': 'Lanes passing through here',
    '여기서 돌거나 닿는 원 {0}': 'Nodes that run or arrive here {0}',
    '이어지는 결과': 'Results that follow',
    '앞 실행 자리': 'Runtime before it',

    // 다른 가지 · 자료 계약
    '다른 가지에서 고치는 중 {0}': 'Changing on other branches {0}',
    '아직 {0} 에 합치지 않은 원격 가지가 이 원의 파일을 바꿨다. {1}일 넘게 커밋이 없는 가지는 흐리게 둔다.': "Remote branches not yet merged into {0} changed this node's files. Branches with no commit for more than {1} days are dimmed.",
    '기준 가지': 'the base branch',
    '{0}일 전': '{0}d ago',
    ' · 오래됨': ' · stale',
    '자료 계약': 'Data contract',
    '지도에서 계약 선 숨기기': 'Hide contract lines on the map',
    '지도에 계약 선 보이기': 'Show contract lines on the map',
    '이 저장소는 자료 계약을 찾지 않습니다.': 'Data contracts are not detected in this repository.',
    '다른 원과 오가는 자료 칸이 없습니다.': 'No data fields go to or from other nodes.',
    '상대 원 {0}곳 — 지도에는 오가는 칸이 많은 {1}곳만 선으로, 칸 이름은 {2}곳에만 단다.': '{0} partner nodes — the map draws lines for the {1} that share the most fields, and names fields on {2} of them.',
    '이 원이 쓰고 저 원이 읽음': 'written here, read there',
    '저 원이 쓰고 이 원이 읽음': 'written there, read here',
    ' · 칸 {0}: ': ' · {0} {0:field:fields}: ',
  }; // i18n:table-end
  function t(ko, ...vals) {
    const s = (LANG === 'en' && EN[ko]) || ko.split('##')[0];
    return s.replace(/\{(\d+)(?::([^{}:]*):([^{}:]*))?\}/g, (_, i, one, many) => (one === undefined ? String(vals[i]) : Number(vals[i]) === 1 ? one : many));
  }

  // ── 서버가 자료에 넣어 보내는 한국어 — 서버의 자료 · 캐시는 그대로 두고 받은 사본에서만 옮긴다.
  // 손 규칙에 사람이 적은 글과 사용자 이름(파일 · 함수 · 폴더 · 프로젝트)은 옮기지 않는다
  const AUTO = '(자동 초안)'; // i18n:data — draft.rs 가 만든 글 끝에 붙는 표시
  const SERVER = { // i18n:table — 서버 코드에 박힌 글(mapbuild · draft · links)
    '작업 사본': 'working copy',
    '커밋 없음': 'no commit',
    'git 없음': 'no git',
    '그 밖 파일': 'Other files',
    '부름': 'call',
    '읽개가 읽지 않는 파일만 있어 부름을 모른다': 'Only files that no reader reads, so calls are unknown',
    '앞 층이 부르고 뒤 층을 부른다 — 부르는 방향으로만 나눈 층 (자동 초안)': 'Called by the layer before, calls the layer after — layers split by call direction only (auto draft)',
    '앞 층이 뒤 층을 부른다 (자동 초안)': 'Each layer calls the ones after it (auto draft)',
    '이 층을 거치지 않고 바로 부른다 (자동 초안)': 'Calls straight past this layer (auto draft)',
    '여러 층이 함께 쓰는 바탕이라 흐름에서 뺐다 (자동 초안)': 'Shared by several layers, so left out of the flow (auto draft)',
    '흐름에 이어진 부름이 바탕 원과만 오간다 (자동 초안)': 'Its calls go only to or from shared base nodes (auto draft)',
    '다른 원과 주고받는 확인된 부름이 없다 (자동 초안)': 'No confirmed calls to or from other nodes (auto draft)',
    '밖에서 받아 둔 파일이라 흐름에서 뺐다 (자동 초안)': 'Files fetched from outside, left out of the flow (auto draft)',
    'build · dist · target 폴더라 흐름에서 뺐다 (자동 초안)': 'build · dist · target folders, left out of the flow (auto draft)',
    '빌드 도구가 읽는 선언이라 흐름에서 뺐다 (자동 초안)': 'Declarations read by build tools, left out of the flow (auto draft)',
    '코드가 부르지 않는 scripts · docs 폴더라 흐름에서 뺐다 (자동 초안)': 'A scripts or docs folder that no code calls, left out of the flow (auto draft)',
    '시험 · 시험 자료라 흐름에서 뺐다 (자동 초안)': 'Tests and test data, left out of the flow (auto draft)',
  }; // i18n:table-end
  const DRAFT = { // i18n:table — 자동 초안이 붙인 이름. 자동 초안 지도의 정해진 자리에서만 옮긴다
    '부름 흐름': 'Call flow',
    '받은 것': 'Fetched files',
    '빌드 폴더': 'Build folders',
    '빌드 선언': 'Build files',
    '도구 · 문서 코드': 'Tool and doc code',
    '시험': 'Tests',
    '맨 위 파일': 'Top-level files',
    '들머리': 'Entry',
    '바탕': 'Base',
    '명령줄': 'Command line',
    '요청 받기': 'Requests',
    '화면': 'UI',
    '도메인': 'Domain',
    '핵심': 'Core',
    '자료': 'Data',
    '확장': 'Plugins',
    '관리': 'Admin',
    '설정': 'Config',
    '공용': 'Shared',
    '예제': 'Examples',
    '스크립트': 'Scripts',
  }; // i18n:table-end
  // 표에서 찾는 글은 사용자 코드의 이름일 수도 있다 — 객체가 타고난 이름(toString · constructor)이 번역으로 나오지 않게 끊는다
  for (const table of [EN, SERVER, DRAFT]) Object.setPrototypeOf(table, null);
  // 503 failed 의 까닭(build.rs · mapbuild.rs 의 꼴). 모르는 꼴은 한 줄로 — 원문은 서버 로그에 있다
  const BUILD_WHY = [
    [/^(.*): 폴더가 아니다$/, '{0}: not a folder'], [/^(.*): git ls-files 실패$/, '{0}: git ls-files failed'],
    [/^(.*) 에 (.*) 규칙이 없음$/, 'No rules for {1} in {0}'], [/^(.*) 읽개의 (.*) 를 못 찾음$/, '{0} reader: {1} not found'],
    [/^그래프 풀기: (.*)$/, 'Reading the graph: {0}'], [/^(.*): 도장을 못 읽음$/, '{0}: could not read the stamp'],
    [/^(.*) 그래프 없음$/, 'No graph for {0}'],
  ];
  function serverText(s) {
    if (LANG === 'ko' || typeof s !== 'string') return s;
    if (SERVER[s]) return SERVER[s];
    const copy = /^작업 사본\((.*)\)$/.exec(s);
    return copy ? SERVER['작업 사본'] + ' (' + copy[1] + ')' : s; // i18n:data
  }
  function buildWhy(why) {
    if (LANG === 'ko' || !/[가-힣]/.test(why)) return why;
    for (const [re, en] of BUILD_WHY) {
      const m = re.exec(why);
      if (m && !/[가-힣]/.test(m.slice(1).join(''))) return en.replace(/\{(\d)\}/g, (_, i) => m[Number(i) + 1]);
    }
    return t('지도를 만들지 못했습니다. 까닭은 서버 로그에 있습니다.');
  }
  // 자동 초안의 이름: ' · ' 조각마다 서버가 붙인 말('맨 위 파일', '… 외 N')만 옮긴다 — 폴더 이름은 그대로
  function draftPart(p) {
    const more = /^(.*) 외 (\d+)$/.exec(p);
    if (more) return draftPart(more[1]) + ' +' + more[2];
    return p === '맨 위 파일' ? DRAFT[p] : p; // i18n:data
  }
  const draftName = (s) => String(s).split(' · ').map(draftPart).join(' · ');
  function localEdge(e) {
    if (e.label === '부름') { e.label = SERVER[e.label]; e.derived = true; } else e.label = serverText(e.label); // i18n:data
    for (const p of e.pass || []) p.why = serverText(p.why);
  }
  // 자동 초안의 단계 설명(draft.rs describe): 원 · 파일 · 선 · 많이 불리는 원 · 시험 파일 · 이름 근거 — 숫자와 이름은 그대로 두고 틀만 옮긴다
  const STAGE_DESC = /^원 (\d+) · 파일 (\d+) · 앞 층에서 오는 선 (\d+) · 뒤 층으로 가는 선 (\d+)(?: · 가장 많이 불리는 원 (.+) \((\d+)곳\))?(?: · 시험 파일 (\d+))?(?: · 이름은 파일 종류로 정함: 화면 글 파일 (\d+))?(?: · 이름은 HTTP 선으로 정함: 받는 부름 근거 (\d+))?(?: · 이름은 파일 종류로 정함: SQL 파일 (\d+))?(?: · 이름은 폴더 이름으로 짐작: (.+))? \(자동 초안\)$/;
  function draftStageDesc(s) {
    const m = LANG === 'ko' || typeof s !== 'string' ? null : STAGE_DESC.exec(s);
    if (!m) return serverText(s);
    const out = [t('원 {0}곳', +m[1]), t('파일 {0}', +m[2]), t('앞 층에서 오는 선 {0}', +m[3]), t('뒤 층으로 가는 선 {0}', +m[4])];
    if (m[5]) out.push(t('가장 많이 불리는 원 {0} ({1}곳)', draftName(m[5]), +m[6]));
    if (m[7]) out.push(t('시험 파일 {0}개', +m[7]));
    if (m[8]) out.push(t('이름은 파일 종류로 정함: 화면 글 파일 {0}', +m[8]));
    if (m[9]) out.push(t('이름은 HTTP 선으로 정함: 받는 부름 근거 {0}', +m[9]));
    if (m[10]) out.push(t('이름은 파일 종류로 정함: SQL 파일 {0}', +m[10]));
    if (m[11]) out.push(t('이름은 폴더 이름으로 짐작: {0}', m[11]));
    return out.join(' · ') + ' ' + t('(자동 초안)');
  }
  function localMap(map) {
    if (LANG === 'ko' || !map || !map.flow) return map;
    const F = map.flow, stages = F.stages || [];
    const draft = stages.some((s) => String(s.desc || '').endsWith(AUTO));
    map.graph_basis = serverText(map.graph_basis);
    map.graph_commit = serverText(map.graph_commit);
    stages.forEach((st, i) => {
      st.desc = draftStageDesc(st.desc);
      if (!draft) return;
      const layer = /^(\d+)층$/.exec(st.label), parts = String(st.label).split(' · ');
      const role = (i === 0 && parts[0] === '들머리') || (i === stages.length - 1 && parts[0] === '바탕'); // i18n:data
      // 첫 조각의 들머리 · 바탕은 자리를 보고, 구실 말(명령줄 · 공용 …)은 DRAFT 표에 있는 조각만 옮긴다 — 폴더 이름은 그대로
      st.label = layer ? 'Layer ' + layer[1] : parts.map((p, j) => (role && !j ? DRAFT[p] : !['들머리', '바탕'].includes(p) && DRAFT[p] ? DRAFT[p] : draftPart(p))).join(' · '); // i18n:data
    });
    for (const L of F.lanes || []) {
      L.desc = serverText(L.desc);
      const more = /^부름 흐름 (\d+)$/.exec(L.label); // 덩어리마다 갈래가 갈린 자동 초안(draft.rs split_lanes)
      if (draft && more) L.label = DRAFT['부름 흐름'] + ' ' + more[1]; // i18n:data
      else if (draft && DRAFT[L.label]) L.label = DRAFT[L.label];
      else if (draft && String(L.label).includes(' → ')) L.label = L.label.split(' → ').map(draftName).join(' → '); // 시작 원 → 끝 원
    }
    for (const n of F.nodes || []) {
      const aside = String(n.alone || '').endsWith(AUTO) && DRAFT[n.label]; // 흐름에서 뺀 파일의 원(받은 것 · 빌드 폴더 · 시험)
      n.label = serverText(n.label);
      if (aside) n.label = aside; else if (draft) n.label = draftName(n.label); // 손 지도에도 흐름에서 뺀 원(시험 · 빌드 선언)은 있다
      n.alone = serverText(n.alone);
    }
    for (const e of [...(F.edges || []), ...(F.inner || [])]) localEdge(e);
    return map;
  }
  // /api/node 의 답(이 원의 선)
  function localNode(d) {
    if (LANG !== 'ko') for (const e of [...(d.edges || []), ...(d.code || [])]) localEdge(e);
  }

  // index.html 의 고정 글: data-i18n 은 글, data-i18n-attr 은 적힌 속성. 지금 적힌 글이 열쇠다
  document.documentElement.lang = LANG;
  if (LANG === 'en') {
    for (const e of document.querySelectorAll('[data-i18n]')) e.textContent = EN[e.textContent] || e.textContent;
    for (const e of document.querySelectorAll('[data-i18n-attr]')) {
      for (const a of e.dataset.i18nAttr.split(' ')) e.setAttribute(a, EN[e.getAttribute(a)] || e.getAttribute(a));
    }
  }
  for (const b of document.querySelectorAll('#lang button')) {
    b.setAttribute('aria-pressed', String(b.dataset.lang === LANG));
    b.addEventListener('click', () => {
      if (b.dataset.lang === LANG) return;
      try { localStorage.setItem('code-lanes.lang', b.dataset.lang); } catch (_) { return; }
      location.reload();
    });
  }

  const PAGE = location.pathname.split('/').filter(Boolean)[0] || '';
  // 첫 조각이 프로젝트 id
  const isDraft = (F) => F.stages.some((st) => String(st.desc || '').endsWith(AUTO) || String(st.desc || '').endsWith(t('(자동 초안)')));
  const REPO = PAGE || null;
  const bareRepo = (repo) => repo.replace(/-[0-9a-f]{8}$/, '');
  const KIND = { prompt: t('새 입력'), read: t('읽음'), search: t('찾음'), edit: t('고침'), run: t('실행'), mention: t('언급'), agent: t('맡김'), done: t('끝') };
  const RANK = { read: 1, search: 2, run: 3, edit: 4 }; // 한 원에 여러 번 오면 센 쪽 모양을 단다
  const KEEP_EVENTS = 500;
  const LIST_ROWS = 300;
  const NS = 'http://www.w3.org/2000/svg';
  const SPEED = 230; // 빛이 흐르는 빠르기(px/초)
  const COLBG = 'hsl(228 11% 9.2%)', BANDBG = 'hsl(228 9% 14%)'; // 단계 칸 바탕(style.css --surface 보다 한 칸 밝게) · 실행 자리 띠가 덮인 칸
  const ALONE = '~'; // 흐름 밖 원의 자리 이름(갈래 대신)

  const $ = (s) => document.querySelector(s);
  const S = { q: '',
    map: null, F: null, P: null, home: 'local',
    fById: new Map(), boxById: new Map(), outById: new Map(), toolIds: new Set(), stageIx: new Map(), laneIx: new Map(),
    laneById: new Map(), laneEdges: new Map(), pair: new Map(), attachOf: new Map(), onBox: new Map(),
    events: [], seen: new Set(), syncing: null,
    trace: emptyTrace(),
    geo: new Map(), eg: new Map(), built: false, partSig: '', entry: new Map(), // 그림 자리(창 크기마다)
    view: { type: 'trace' }, stack: [], hover: null, hoverEdge: null, lane: null, step: null, missed: 0,
    nodes: new Map(), items: new Map(),
    // 시험(flow.tests): 원 → {files, count}, 시험 파일 → 원들, 실행 요약(서버 /api/trace/tests 와 같은 꼴)
    testOf: new Map(), testNodes: new Map(), tests: { seq: 0, runs: new Map() }, testLine: false, agentDesc: new Map(),
    workBurst: new Map(), // 지금 작업: 원마다 번지는 움직임을 낸 마지막 사건 때
    agentNames: new Map(), workSig: '', workComet: new Set(), flowAdj: null, flowAdjOf: null,
    // 자료 계약(/api/xref?node=): 고른 원이 쓰고 읽는 칸의 상대 원 — 원 id → 답, 지도에 선을 그리는가
    contracts: new Map(), conOn: true, conSig: '',
    // 아직 합치지 않은 다른 가지(/api/branches): 원 id → [가지], 기준 가지 · 오래됨 날수
    branches: null, branchSig: '',
  };
  function emptyTrace() { return { servers: [], by: new Map(), evStep: new Map(), loop: 0, loopAt: null, tools: new Map(), toolNow: null }; }

  // ── 작은 도움 함수 ─────────────────────────────────────────────
  function el(tag, attrs) {
    const svg = tag.startsWith('svg:');
    const e = svg ? document.createElementNS(NS, tag.slice(4)) : document.createElement(tag);
    for (const k in attrs || {}) {
      const v = attrs[k];
      if (v == null || v === false) continue;
      if (k === 'text') e.textContent = v;
      else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
      else e.setAttribute(k, v);
    }
    for (let i = 2; i < arguments.length; i++) {
      const c = arguments[i];
      if (c == null || c === false) continue;
      e.append(c.nodeType ? c : document.createTextNode(String(c)));
    }
    return e;
  }
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  // away = 상태만 전하는 끝 알림(이 화면에서 일하던 작업자가 다른 곳에서 끝났거나 새 차례로 넘어감) — 목록에 안 낸다.
  // 그 알림을 만든 사건과 seq · t 가 같아(붙잡았던 입력이 뒤에 그대로 올 수 있다) 열쇠를 가른다
  const evKey = (e) => e.server + '|' + e.session + '|' + e.seq + '|' + e.t + (e.away ? '|' + e.agent : '');
  const pad2 = (n) => String(n).padStart(2, '0');
  const f1 = (v) => (Math.round(v * 10) / 10).toString();
  function clock(ts) {
    const d = new Date(ts);
    return isNaN(d) ? '' : pad2(d.getHours()) + ':' + pad2(d.getMinutes()) + ':' + pad2(d.getSeconds());
  }
  function stamp(ts) {
    const d = new Date(ts);
    return isNaN(d) ? '' : pad2(d.getMonth() + 1) + '-' + pad2(d.getDate()) + ' ' + pad2(d.getHours()) + ':' + pad2(d.getMinutes());
  }
  const shortSession = (s) => String(s || '').slice(0, 6) || '?';
  // 저장소가 달린 사건은 그 저장소 화면의 것만. 저장소 없는 사건(입력 · 실행 · 끝)은 서버가 이 차례가 만진 저장소 화면에만 보낸 것이다.
  // 한 차례가 두 저장소를 만지면 서버는 다른 저장소 사건도 함께 보내므로(작업자가 옮겨 갔는지 알아야 한다) 목록 · 원 · 길 모두에서 여기서 거른다
  const mine = (e) => !e.repo || e.repo === REPO;
  const serverOf = (e) => String((e && e.server) || S.home);
  const stageName = (label, i) => { const m = /^\s*(\d+)\s*(?:단계)?\s*[·.:)\-]?\s*(.+)$/.exec(String(label)); return m && Number(m[1]) === i + 1 ? m[2] : String(label); };
  const stageOf = (id) => (S.F ? S.F.stages[S.stageIx.get(id)] : null);
  const laneLabel = (id) => { const l = S.laneById.get(id); return l ? l.label : id; };
  // 원 자리(갈래마다 같은 원): '<갈래>|<원 id>', 흐름 밖은 '~|<원 id>'
  const inst = (lane, id) => lane + '|' + id;
  const instNode = (iid) => String(iid).slice(String(iid).indexOf('|') + 1);
  const instLane = (iid) => String(iid).slice(0, String(iid).indexOf('|'));
  const ekey = (lane, a, b) => 'f:' + lane + '|' + a + '>' + b;
  const lanesOf = (id) => { const n = S.fById.get(id); return n ? n.lanes || [] : []; };
  // 그린 것(흐름 원)
  const dn = (id) => S.fById.get(id);
  const geoOf = (iid) => S.geo.get(iid);
  const homeInst = (id) => inst(lanesOf(id)[0] || ALONE, id);
  function nameOf(id) {
    const n = S.fById.get(id) || S.boxById.get(id) || S.outById.get(id) || S.laneById.get(id);
    return n ? n.label : String(id || '');
  }
  // 서버 이름표: 이 지도를 띄운 서버(home)가 먼저, 그 밖은 '다른 서버' 모양(점선 길 · 이름표)
  function serverRank(a, b) {
    if (a === S.home || b === S.home) return a === S.home ? (b === S.home ? 0 : -1) : 1;
    const x = Number(a), y = Number(b);
    if (!isNaN(x) && !isNaN(y)) return x - y;
    return a < b ? -1 : a > b ? 1 : 0;
  }
  const altServer = (s) => s !== S.home;

  // 글자 너비 재기(칸에 맞춰 줄 나누기 — 자르지 않는다)
  const ctx = document.createElement('canvas').getContext('2d');
  let FAMILY = 'sans-serif';
  const MONO = "ui-monospace, 'Noto Sans Mono CJK KR', monospace";
  function textW(s, px, weight, family) { ctx.font = (weight || 400) + ' ' + px + 'px ' + (family || FAMILY); return ctx.measureText(s).width; }
  function fontBox(px, weight) {
    ctx.font = (weight || 400) + ' ' + px + 'px ' + FAMILY;
    const m = ctx.measureText('가Ag'); // i18n:data — 글자 높이 재기
    return { asc: m.fontBoundingBoxAscent || px * 0.95, desc: m.fontBoundingBoxDescent || px * 0.3 };
  }
  // inName: 코드 이름을 대문자가 시작되는 자리 · 밑줄 뒤에서도 가른다(runJob|Command)
  const wordBits = (w, inName) => (inName ? w.replace(/([a-z0-9])(?=[A-Z])/g, '$1\n').replace(/_(?=\w)/g, '_\n') : w).replace(/\//g, '/\n').replace(/(\w)-(?=\w)/g, '$1-\n').replace(/(.)\(/g, '$1\n(').replace(/\.(?=[^.\s])/g, '.\n').split('\n').filter(Boolean);
  // 선에 적은 글: 낱말은 통째로 — 가장 긴 낱말이 자리보다 길면 자리를 그만큼 넓힌다. 띄어쓰기가 하나도 없는 한글만 글자 사이에서 고르게 나눈다
  function wholeLines(s, maxW, px, family, inName) {
    const w = (x) => textW(x, px, 400, family), bits = String(s || '').split(/\s+/).filter((x) => w(x) > maxW).flatMap((x) => wordBits(x, inName)), long = Math.max(0, ...bits.map(w));
    const split = long > maxW && bits.length === 1 && bits[0] === String(s).trim() && /[\uac00-\ud7a3]/.test(s);
    return breakLines(s, split ? long / Math.ceil(long / maxW / 1.25) + px / 2 : Math.max(maxW, Math.ceil(long)), px, 400, family, inName);
  }
  function breakLines(s, maxW, px, weight, family, inName) {
    const out = [];
    let cur = '';
    // 띄어쓰기에서 끊고, 한 줄에 다 안 드는 긴 낱말(경로)만 '/' · '-' · '(' 언저리에서도 끊는다(그 자리는 붙여 잇는다)
    const toks = [];
    for (const w of String(s || '').split(/\s+/).filter(Boolean)) {
      if (textW(w, px, weight, family) <= maxW) toks.push({ t: w, glue: false });
      else wordBits(w, inName).forEach((tk, i) => toks.push({ t: tk, glue: i > 0 }));
    }
    for (const { t: tk, glue } of toks) {
      const next = cur ? cur + (glue ? '' : ' ') + tk : tk;
      if (textW(next, px, weight, family) <= maxW) { cur = next; continue; }
      if (cur) out.push(cur);
      cur = '';
      for (const ch of tk) { // 조각 하나가 칸보다 길면 글자 단위로 끊는다
        if (cur && textW(cur + ch, px, weight, family) > maxW) { out.push(cur); cur = ch; } else cur += ch;
      }
    }
    if (cur) out.push(cur);
    return out.length ? out : [''];
  }
  // 원 이름 줄: [[이름 조각, 수 조각]] — 수 '(n)' 은 마지막 줄에 붙이고, 자리가 없으면 한 줄 더
  function labelLines(label, count, maxW, px) {
    if (count === 1) return breakLines(label, maxW, px).map((l) => [l, '']); // 수 없이(파일 하나짜리 원)
    const cnt = '(' + (count || 0) + ')';
    if (textW(label + ' ' + cnt, px) <= maxW) return [[label, ' ' + cnt]];
    const ls = breakLines(label, maxW, px).map((l) => [l, '']);
    const last = ls[ls.length - 1];
    if (textW(last[0] + ' ' + cnt, px) <= maxW) { last[1] = ' ' + cnt; return ls; }
    // 수만 홀로 다음 줄에 두지 않는다 — 마지막 낱말과 함께 내린다
    const cut = last[0].lastIndexOf(' ');
    if (cut > 0) { ls.push([last[0].slice(cut + 1), ' ' + cnt]); last[0] = last[0].slice(0, cut); } else ls.push(['', cnt]);
    return ls;
  }

  // 띠가 말하는 곳에서 돌지 않는 원은 이름 밑에 제 자리를 적는다 — 이름이 벌써 말하면 되풀이하지 않는다
  function awayLines(lane, v, maxW, px) {
    const own = ((S.laneById.get(lane) || {}).away || {})[v.id] || [], name = v.label.toLowerCase();
    const said = own.map((id) => (S.boxById.get(id) || {}).label).filter((label) => label && !name.includes(label.toLowerCase()));
    return said.length ? breakLines(t('{0} 에서', said.join(' · ')), maxW, px).map((l) => ['', l]) : [];
  }

  // 사건 종류 모양: 읽음 ○ · 찾음 돋보기 · 고침 ◆ · 실행 ▶ · 언급 점 고리 · 새 입력 ━ · 맡김 ●● · 끝 ■ (10x10 칸)
  function shape(kind) {
    const g = el('svg:g', { class: 'shape' });
    if (kind === 'read') g.append(el('svg:circle', { cx: 5, cy: 5, r: 3.5, class: 'ring' }));
    else if (kind === 'search') g.append(el('svg:circle', { cx: 4.2, cy: 4.2, r: 2.9, class: 'ring' }), el('svg:path', { d: 'M6.4 6.4 9.2 9.2', class: 'ring' }));
    else if (kind === 'edit') g.append(el('svg:path', { d: 'M5 .6 9.4 5 5 9.4 .6 5Z' }));
    else if (kind === 'run') g.append(el('svg:path', { d: 'M1.6 .8 9.4 5 1.6 9.2Z' }));
    else if (kind === 'mention') g.append(el('svg:circle', { cx: 5, cy: 5, r: 3.6, class: 'ring dots' }));
    else if (kind === 'prompt') g.append(el('svg:rect', { x: 0, y: 3.6, width: 10, height: 2.8 }));
    else if (kind === 'agent') g.append(el('svg:circle', { cx: 2.6, cy: 5, r: 2 }), el('svg:circle', { cx: 7.4, cy: 5, r: 2 }));
    else if (kind === 'unknown') g.append(el('svg:path', { d: 'M1.6 .8 9.4 5 1.6 9.2Z', class: 'ring' }));
    else if (kind === 'shared') g.append(el('svg:circle', { cx: 5, cy: 5, r: 2.4 }), el('svg:circle', { cx: 5, cy: 5, r: 4.3, class: 'ring' }));
    else g.append(el('svg:rect', { x: 1.2, y: 1.2, width: 7.6, height: 7.6 }));
    return g;
  }
  function glyph(kind) {
    const s = el('svg:svg', { class: 'glyph', viewBox: '0 0 10 10', width: 10, height: 10, 'aria-hidden': 'true', 'data-kind': kind });
    s.append(shape(kind));
    return s;
  }
  // 선 종류 견본(옆 칸 · 풀이 줄): 지도 위 선과 같은 모양
  const PASS_DASH = 4, PASS_GAP = 5; // 통과(건너뛴 단계) 점선 — 지도와 견본이 같은 값을 쓴다
  function lineSample(kind) {
    const s = el('svg:svg', { class: 'lsample k-' + kind, viewBox: '0 0 24 10', width: 24, height: 10, 'aria-hidden': 'true' });
    if (kind === 'pass') {
      s.append(el('svg:path', { d: 'M1 5H23', class: 'edge k-flow', 'stroke-dasharray': PASS_DASH + ' ' + PASS_GAP }));
      return s;
    }
    if (kind === 'place') {
      s.append(el('svg:rect', { x: 1, y: 0.5, width: 11, height: 9, class: 'pa' }), el('svg:rect', { x: 12, y: 0.5, width: 11, height: 9, class: 'pb' }));
      s.append(el('svg:path', { d: 'M12 0.5V9.5', class: 'pbd' }));
      return s;
    }
    if (kind === 'inner') {
      s.setAttribute('viewBox', '0 0 10 12'); s.setAttribute('width', 10); s.setAttribute('height', 12);
      s.append(el('svg:path', { d: 'M5 0.5V10', class: 'edge k-flow' }), el('svg:path', { d: 'M1.8 7.4 5 11 8.2 7.4', class: 'tipi' }));
      return s;
    }
    if (kind === 'jump') { s.append(el('svg:path', { d: 'M1 8Q12 -2 23 8', class: 'edge k-jump' })); return s; }
    if (kind === 'contract') { s.append(el('svg:path', { d: 'M1 8Q12 -2 23 8', class: 'con' })); return s; } // 자료 계약 선
    if (kind === 'wreal' || kind === 'wpass' || kind === 'wref') { s.append(el('svg:path', { d: 'M1 5H23', class: kind })); return s; } // 작업자 길: 고친 걸음 · 지나가기만 한 단계 · 읽기 · 실행 관계선
    if (kind === 'join') { s.append(el('svg:path', { d: 'M4 10V5Q4 2 9 2H21', class: 'edge k-flow' }), el('svg:path', { d: 'M18 -0.5 22.5 2 18 4.5Z', class: 'tipn' })); return s; }
    if (kind === 'twin') { s.append(el('svg:path', { d: 'M4 1.5C20 1.5 20 8.5 4 8.5', class: 'edge k-twin' })); return s; }
    s.append(el('svg:path', { d: 'M1 5H' + (kind === 'link' || kind === 'out' ? 17 : 23), class: 'edge k-' + kind }));
    if (kind === 'link' || kind === 'out') s.append(el('svg:path', { d: 'M16 2 22 5 16 8Z', class: 'tipn' }));
    return s;
  }
  // 단계 번호 표(지도 · 옆 칸 같은 모양): 이 서버는 채운 호박색, 다른 서버는 점선 테두리
  function stepChip(text, alt, jump) {
    return el('span', { class: 'no' + (alt ? ' alt' : '') + (jump ? ' jump' : ''), text });
  }

  // ── 자료 받기 ─────────────────────────────────────────────────
  const mapFacts = (m) => t('단계 {0} · 원 {1} · 선 {2}', m.flow.stages.length, m.flow.nodes.length, m.flow.edges.length);
  // 새 서버는 지도를 짓는 동안 503 {error:'building', state} 을 준다 — 3초 뒤 다시 묻는다
  let loads = 0, again = 0, building = false;
  async function loadMap(preserve) {
    const turn = ++loads, keep = preserve === true && !!S.map; // '다시 불러오기' 단추는 이벤트를 넘긴다
    clearTimeout(again);
    if (!keep && !building) notice(S.map ? null : t('지도를 불러오는 중입니다'));
    let map = null, msg = '', wait = null;
    try {
      const r = await fetch('/api/map?repo=' + encodeURIComponent(REPO), { cache: 'no-store' });
      if (r.status === 404) msg = t('이 저장소의 지도 자료가 없습니다. 그래프를 만든 뒤 다시 불러오세요.');
      else if (r.status === 503) {
        const j = await r.json();
        if (j.state === 'failed') msg = buildWhy(j.why || '');
        else if (j.error === 'building') wait = j;
        else msg = t('지도 자료를 불러오지 못했습니다.');
      } else if (!r.ok) msg = t('지도 자료를 불러오지 못했습니다.');
      else map = localMap(await r.json());
    } catch (_) { msg = t('지도 자료를 불러오지 못했습니다.'); }
    if (turn !== loads) return; // 뒤에 다시 물었다
    building = !!wait;
    if (wait) {
      if (!keep) notice(t('지도를 짓는 중') + (wait.elapsed_s ? t(' · {0}초', wait.elapsed_s) : ''));
      again = setTimeout(() => loadMap(keep), 3000);
      return;
    }
    const ok = map && map.flow && Array.isArray(map.flow.stages) && Array.isArray(map.flow.nodes) && Array.isArray(map.flow.edges);
    if (!ok) {
      if (!keep) {
        setMap(null);
        notice(msg || t('실행 흐름 자료가 없습니다. 지도를 다시 만든 뒤 불러오세요.'), true);
      }
      return;
    }
    notice(null);
    setMap(map, keep);
    if (!map.flow.nodes.length) notice(t('이 저장소의 실행 흐름에 원이 없습니다.'), true);
    const mine = document.querySelector('#projects a[aria-current="page"] .pf');
    if (mine) mine.textContent = mapFacts(map);
    loadBranches();
  }
  async function loadBranches() { // 맞추기(10분)가 새로 쓰므로 3분마다 다시 받는다
    try {
      const r = await fetch('/api/branches?repo=' + encodeURIComponent(REPO), { cache: 'no-store' });
      S.branches = r.ok ? await r.json() : null;
    } catch (_) { S.branches = null; }
    S.branchSig = '';
    paintBranches();
    renderTools();
    if (S.view.type === 'node') renderDetail();
  }

  async function fetchTests() {
    try {
      const r = await fetch('/api/trace/tests?repo=' + encodeURIComponent(REPO), { cache: 'no-store' });
      const j = r.ok ? await r.json() : null;
      return j && Array.isArray(j.runs) ? j : null;
    } catch (_) { return null; }
  }
  async function fetchRecent() {
    try {
      const r = await fetch('/api/trace/recent?n=200&repo=' + encodeURIComponent(REPO), { cache: 'no-store' });
      if (!r.ok) return null;
      const j = await r.json();
      return Array.isArray(j) ? j : null;
    } catch (_) { return null; }
  }

  // ── 시험(pytest_live_events): 실행마다 요약 — 원 '시험 N' 옆 이번 실행 통과 · 실패, 시작한 시험의 원 깜빡임, 옆 칸 요약 한 덩어리 ──
  const OUT_K = { passed: 'pass', failed: 'fail', error: 'fail', skipped: 'skip' };
  function applyTest(e, live) {
    if (!e || e.kind !== 'test' || !(Number(e.seq) > S.tests.seq)) return;
    S.tests.seq = Number(e.seq);
    const key = e.server + '|' + e.run;
    let run = S.tests.runs.get(key);
    if (!run) {
      run = { server: e.server, run: e.run, host: e.server, t0: e.t, t1: e.t, pass: 0, fail: 0, skip: 0, files: {}, now: null };
      S.tests.runs.set(key, run);
      while (S.tests.runs.size > 5) S.tests.runs.delete(S.tests.runs.keys().next().value);
    }
    run.t1 = e.t;
    if (e.phase === 'start') {
      run.now = { path: e.path, nodeid: e.nodeid, t: e.t };
      if (live) blinkTest(e.path);
    } else if (e.phase === 'end') {
      const k = OUT_K[e.outcome];
      if (k) {
        run[k]++;
        const f = run.files[e.path] || (run.files[e.path] = [0, 0, 0]);
        f[k === 'pass' ? 0 : k === 'fail' ? 1 : 2]++;
      }
      if (run.now && run.now.nodeid === e.nodeid) run.now = null;
    }
  }
  function latestRun() {
    let best = null;
    for (const r of S.tests.runs.values()) if (!best || String(r.t1) > String(best.t1)) best = r;
    return best;
  }
  // 이번 실행(가장 최근 실행)의 원마다 통과 · 실패 — 시험 파일이 붙은 원(flow.tests) 모두에
  function runCounts(run) {
    const out = new Map();
    for (const [path, c] of Object.entries((run && run.files) || {})) for (const id of S.testNodes.get(path) || []) {
      const o = out.get(id) || [0, 0, 0];
      o[0] += c[0]; o[1] += c[1]; o[2] += c[2];
      out.set(id, o);
    }
    return out;
  }
  const runAlive = (run) => !!run && (!!run.now || Date.now() - new Date(run.t1).getTime() < 15000);
  function blinkTest(path) {
    for (const id of S.testNodes.get(path) || []) {
      for (const g of document.querySelectorAll('#map .node[data-node="' + CSS.escape(id) + '"]')) {
        g.classList.remove('tblink');
        void g.getBoundingClientRect();
        g.classList.add('tblink');
        clearTimeout(g._tb);
        g._tb = setTimeout(() => g.classList.remove('tblink'), 950);
      }
    }
  }
  let testRaf = 0;
  function paintTestsSoon() { if (!testRaf) testRaf = requestAnimationFrame(() => { testRaf = 0; paintTests(); }); }
  function paintTests() {
    const run = latestRun();
    if (!!run !== S.testLine) { S.testLine = !!run; build(); drawTrace(); applyFocus(); }
    paintRun(run);
    renderTestSum(run);
  }
  function paintRun(run) {
    const counts = runCounts(run), nowIds = new Set(run && run.now && runAlive(run) ? S.testNodes.get(run.now.path) || [] : []);
    for (const node of document.querySelectorAll('#map text.trun')) {
      const c = counts.get(node.dataset.tnode);
      const tp = node.querySelector('.tp'), tf = node.querySelector('.tf');
      tp.textContent = c ? t('통과 {0}##test', c[0]) : '';
      tf.textContent = c ? ' · ' + (c[1] ? '✕ ' : '') + t('실패 {0}', c[1]) : '';
      node.classList.toggle('has-fail', !!(c && c[1]));
      node.classList.toggle('none', !c);
    }
    for (const g of document.querySelectorAll('#map .node[data-tests]')) g.classList.toggle('tnow', nowIds.has(g.dataset.node));
  }
  function renderTestSum(run) {
    const box = $('#testsum');
    if (!box) return;
    box.hidden = !run;
    if (!run) { box.replaceChildren(); return; }
    const alive = runAlive(run), fail = run.fail;
    const nowP = run.now && alive ? String(run.now.path || '') : '';
    box.replaceChildren(
      el('span', { class: 'th' }, el('span', { class: 'tk', text: t('시험 실행') }),
        el('span', { class: 'tm', text: ' ' + (altServer(run.server) ? run.server + ' · ' : '') + t('{0} 시작', clock(run.t0)) + ' · ' + (alive ? t('도는 중') : t('끝남 {0}', clock(run.t1))) })),
      el('span', { class: 'tn' + (nowP ? '' : ' idle') }, el('span', { class: 'tl', text: t('지금 ') }),
        el('span', { class: 'tp', text: nowP ? nowP.split('/').slice(-2).join('/') : '—' }), el('span', { class: 'tw', text: nowP })),
      el('span', { class: 'tc' }, el('span', { text: t('통과 {0}##test', run.pass) }),
        el('span', { class: 'f' + (fail ? ' has-fail' : ''), text: ' · ' + (fail ? '✕ ' : '') + t('실패 {0}', fail) }),
        run.skip ? el('span', { class: 'sk', text: t(' · 건너뜀 {0}', run.skip) }) : null));
  }
  setInterval(() => { if (S.tests.runs.size) paintTests(); }, 5000);

  // 사건은 서버가 이 저장소 화면에 보낸 차례 그대로 쌓는다(붙잡았던 사건이 늦게 와 seq 가 작을 수 있다 — 버리지 않는다).
  // 연결이 열릴 때마다 최근 목록으로 새로 맞추고, 맞추는 사이에 흐름으로 온 사건은 그 뒤에 잇는다.
  let es = null, retry = 0;
  function connect() {
    setStatus('wait');
    const me = es = new EventSource('/api/trace/stream?repo=' + encodeURIComponent(REPO));
    es.onopen = async () => {
      setStatus('live');
      S.syncing = [];
      let list = null;
      for (let i = 0; i < 6 && !list && es === me; i++) { // 받기가 실패하면 조금 기다렸다가 다시(지난 목록 · 되돌이가 비지 않게)
        if (i) await new Promise((ok) => setTimeout(ok, 500 * i));
        list = await fetchRecent();
      }
      if (es !== me) return;
      const tj = await fetchTests();
      await fetchAgents();
      if (es !== me) return;
      const got = (S.syncing || []).filter((e) => e && e.kind !== 'test'), gotTests = (S.syncing || []).filter((e) => e && e.kind === 'test');
      S.syncing = null;
      if (tj) S.tests = { seq: Number(tj.seq) || 0, runs: new Map(tj.runs.slice().reverse().map((r) => [r.server + '|' + r.run, r])) };
      gotTests.forEach((e) => applyTest(e, false));
      paintTests();
      if (!list) { add(got, true); return; }
      const keys = new Set(list.map(evKey));
      S.events = [];
      S.seen = new Set();
      add(list.concat(got.filter((e) => !keys.has(evKey(e)))), false);
    };
    es.onmessage = (m) => {
      let e = null;
      try { e = JSON.parse(m.data); } catch (_) { return; }
      if (S.syncing) S.syncing.push(e);
      else if (e && e.kind === 'test') { applyTest(e, true); paintTestsSoon(); } else add([e], true);
    };
    es.addEventListener('map', (m) => {
      let info = null;
      try { info = JSON.parse(m.data); } catch (_) { return; }
      if (!info || info.repo !== REPO) return;
      if (S.map && info.built_at && info.built_at === S.map.built_at) return;
      loadMap(true);
    });
    es.onerror = () => {
      setStatus('down');
      if (es.readyState === EventSource.CLOSED) { // 브라우저가 다시 잇지 않는 경우만 손으로
        clearTimeout(retry);
        retry = setTimeout(connect, 5000);
      }
    };
  }

  function add(list, live) {
    let last = null, news = false;
    for (const e of list) {
      if (!e || typeof e !== 'object' || e.kind === 'test') continue;
      const k = evKey(e);
      if (S.seen.has(k)) continue;
      S.seen.add(k);
      S.events.push(e);
      last = e;
      if (!e.away) news = true;
    }
    if (!last && live) return;
    const over = S.events.length - KEEP_EVENTS - S.events.filter((e) => e.away).length; // 끝 알림은 창 자리를 차지하지 않는다
    if (over > 0) {
      S.events.splice(0, over);
      S.seen = new Set(S.events.map(evKey));
    }
    if (live && news && S.view.type !== 'trace') S.missed++;
    refresh();
  }

  // ── 사건에서 지금 길 만들기 ────────────────────────────────────
  // 작업자(서버 · 세션 · 에이전트)마다 창: 주 대화는 마지막 새 입력 뒤(새 입력 없이 차례 끝 뒤 다시 일하면 그 뒤), 하위 에이전트는
  // 마지막 시작(SubagentStart)부터 끝(SubagentStop)까지 — 주 대화의 새 입력 · 차례 끝에 자르지 않는다. 한 서버의 살아 있는
  // 작업자 모두를 그리고, 끝난 하위 에이전트는 몇 분 흐리게 남긴다. 같은 작업자가 원 A 다음 B 를 건드리면 단계 하나. 한 원이 여러 갈래에 있으므로 에이전트마다 들른 원의 차례(잇따른 같은 원은 하나)에 갈래를 하나씩 고른다 —
  // 비용이 가장 작은 차례(비터비): 같은 갈래에서 흐름 선으로 바로 이어짐 0, 같은 원을 다른 갈래 자리로 옮김 1, 같은 갈래
  // 안 건너뜀 2, 앞 원을 B 가 있는 다른 갈래로 옮겨 선으로 이음 2.5 · 건너뜀 2.9, 갈래를 건너는 건너뜀 5, 고른 갈래(갈래 단추)
  // 밖 원마다 0.5, 같으면 설정 차례가 앞인 갈래. 그래서 B 가 앞 원의 줄에 있으면 그 줄에서 잇고(선이 없으면 그 줄 안 건너뜀 —
  // 다른 줄 선으로 둘러 가지 않음), 첫 원도 뒤 걸음과 같은 줄에 놓인다.
  // 그림: 같은 갈래에서 선으로 이어지면 그 선을 켜고, 아니면 둘러 가지 않고 두 원 사이에 '건너뜀' 곡선 하나(빛 없음). 줄을
  // 바꿀 때 A 가 새 줄에도 있으면 두 줄의 A 를 옅은 점선(같은 원)으로 잇고 새 줄에서 잇는다. 하위 에이전트의 첫 걸음은 본
  // 에이전트의 그때 원에서 잇는다. 언급(Bash 명령 글에 이름만 나온 경로)은 옅게 표시만 하고 길 · 흐름 · 번호에 넣지 않는다.
  // 역할이 여럿인 파일(also)은 앞 원과 흐름 선으로 이어진 역할을 고른다(없으면 첫째 = 규칙으로 정한 원)
  function pointOf(e, prevNode) {
    const c = mine(e) && Array.isArray(e.flow) ? e.flow.filter((id) => S.fById.has(id)) : [];
    if (prevNode && c.length > 1) {
      const hit = c.find((id) => S.pair.has(prevNode + '>' + id) || S.pair.has(id + '>' + prevNode));
      if (hit) return hit;
    }
    return c[0] || null;
  }
  const boxesOf = (e) => (mine(e) && Array.isArray(e.boxes) ? e.boxes.filter((id) => S.boxById.has(id)) : []);
  const isTool = (e) => mine(e) && !!e.node && S.toolIds.has(e.node);
  const here = (e) => e.kind !== 'mention' && (!!pointOf(e) || boxesOf(e).length > 0 || isTool(e));
  const optsOf = (id) => (lanesOf(id).length ? lanesOf(id) : [ALONE]);
  function linkIn(a, b, lane) { // 갈래 lane 에서 a · b 를 바로 잇는 흐름 선 → {key, rev} | null
    const f = S.pair.get(a + '>' + b), r = S.pair.get(b + '>' + a);
    if (f && f.lanes.includes(lane)) return { key: ekey(lane, a, b), rev: false };
    if (r && r.lanes.includes(lane)) return { key: ekey(lane, b, a), rev: true };
    return null;
  }
  function hop(a, b, la, lb) {
    if (a === b) return la === lb ? 0 : 1;
    if (la === lb) return linkIn(a, b, la) ? 0 : 2;
    if (optsOf(b).includes(la)) return 9; // B 가 앞 원의 줄에 있는데 줄을 바꾸지 않는다
    if (optsOf(a).includes(lb)) return linkIn(a, b, lb) ? 2.5 : 2.9;
    return 5;
  }
  function laneChain(chain, start) {
    if (!chain.length) return [];
    const opts = chain.map(optsOf);
    const own = (l, k) => k * 0.001 + (S.lane && l !== S.lane ? 0.5 : 0);
    let cost = opts[0].map((l, k) => own(l, k) + (start ? hop(instNode(start), chain[0], instLane(start), l) : 0));
    const back = [null];
    for (let i = 1; i < chain.length; i++) {
      const bk = [];
      cost = opts[i].map((l, k) => {
        let best = Infinity, from = 0;
        opts[i - 1].forEach((pl, j) => { const c = cost[j] + hop(chain[i - 1], chain[i], pl, l); if (c < best) { best = c; from = j; } });
        bk.push(from);
        return best + own(l, k);
      });
      back.push(bk);
    }
    let k = cost.indexOf(Math.min(...cost));
    const out = new Array(chain.length);
    for (let i = chain.length - 1; i >= 0; i--) { out[i] = opts[i][k]; if (i) k = back[i][k]; }
    return out;
  }
  // 앞 자리 prev(갈래 · 원) → 지금 자리 cur: 줄이 다르고 앞 원이 지금 줄에도 있으면 그 줄의 앞 원에서(twin = 줄 바꿈 표시)
  function stepOf(prev, cur) {
    let a = prev, twin = null;
    if (instLane(prev) !== instLane(cur) && optsOf(instNode(prev)).includes(instLane(cur))) { twin = prev; a = inst(instLane(cur), instNode(prev)); }
    const ln = instLane(a) === instLane(cur) ? linkIn(instNode(a), instNode(cur), instLane(cur)) : null;
    return { a, b: cur, twin, key: ln ? ln.key : null, rev: !!ln && ln.rev };
  }
  const STALE_MS = 900000; // 끝 사건 없이 이만큼(그 서버 가장 새 사건 기준) 조용한 작업자는 끝난 것으로 본다
  const wkeyOf = (e) => serverOf(e) + '|' + (e.session || '') + '|' + (e.agent || 'main');
  const mainKeyOf = (k) => k.slice(0, k.lastIndexOf('|') + 1) + 'main';
  const tmsOf = (e) => { const v = Date.parse(e && e.t); return isNaN(v) ? 0 : v; };
  // 끝났나: 언급이 아닌 마지막 사건이 차례 끝 · SubagentStop · 끝 알림(away) — 끝난 뒤에 온 언급 줄이 작업자를 되살리지 않는다
  function isOver(list) {
    for (let i = list.length - 1; i >= 0; i--) if (list[i].kind !== 'mention') return list[i].kind === 'done' || !!list[i].away;
    return false;
  }
  function derive() {
    const T = emptyTrace();
    S.trace = T;
    if (!S.F) return;
    agentDescs(); // 작업자 갈래(워크플로 하위 · 하위 에이전트)를 가르려면 이름표가 먼저
    const evs = S.events, now = Date.now();
    // 1) 작업자마다 사건 차례 · 서버마다 가장 새 사건 · 이 저장소 지도에 닿은 가장 최근 작업자
    const idxOf = new Map(), newest = new Map(), latestHere = new Map();
    evs.forEach((e, i) => {
      const k = wkeyOf(e), sv = serverOf(e);
      if (!idxOf.has(k)) idxOf.set(k, []);
      idxOf.get(k).push(i);
      newest.set(sv, Math.max(newest.get(sv) || 0, tmsOf(e)));
      if (here(e)) latestHere.set(sv, k);
    });
    // 2) 작업자마다 창 · 상태(live = 하는 중, ended = 끝난 하위 에이전트(흐리게), hidden = 그리지 않음)
    const W = new Map();
    for (const [k, ix] of idxOf) {
      const e0 = evs[ix[0]], sv = serverOf(e0), agent = e0.agent || 'main';
      let from = 0;
      if (agent === 'main') {
        let seen = false;
        for (let j = ix.length - 1; j >= 0; j--) {
          const e = evs[ix[j]];
          if (e.kind === 'prompt') { from = j + 1; break; }
          if (e.kind === 'done' && seen) { from = j + 1; break; }
          if (e.kind !== 'mention') seen = true; // 끝 뒤에 온 언급은 새 일이 아니다 — 창을 거기서 자르지 않는다
        }
      } else {
        for (let j = ix.length - 1; j >= 0; j--) if (evs[ix[j]].kind === 'agent' && evs[ix[j]].tool === 'SubagentStart') { from = j; break; }
      }
      const win = ix.slice(from), lastT = tmsOf(evs[ix[ix.length - 1]]), ended = isOver(ix.map((i) => evs[i]));
      const stale = !ended && lastT < (newest.get(sv) || 0) - STALE_MS;
      const state = !ended && !stale ? 'live' : 'hidden'; // 끝나면(차례 끝 · SubagentStop) 바로 끈다
      W.set(k, { k, sv, session: e0.session, agent, win, state, lastT, here: win.some((i) => here(evs[i])), kind: workerKind(e0),
        steps: [], visited: new Map(), mention: new Set(), boxes: new Set(), nowBoxes: [], now: null });
    }
    const servers = new Set();
    for (const w of W.values()) if (w.k === latestHere.get(w.sv) || (w.state !== 'hidden' && w.here)) servers.add(w.sv);
    T.servers = [...servers].sort(serverRank);
    for (const sv of T.servers) {
      const ws = [...W.values()].filter((w) => w.sv === sv && (w.k === latestHere.get(sv) || (w.state !== 'hidden' && w.here)));
      const st = { workers: new Map(ws.map((w) => [w.k, w])), steps: [], idle: !ws.some((w) => w.state === 'live'),
        focus: (W.get(latestHere.get(sv)) || {}).session || null };
      const order = [...new Set(ws.flatMap((w) => w.win))].sort((a, b) => a - b);
      const visit = (w, iid, kind) => {
        const old = w.visited.get(iid);
        w.visited.set(iid, { kind: old && (RANK[old.kind] || 0) > (RANK[kind] || 0) ? old.kind : kind, events: old ? old.events + 1 : 1 });
      };
      // 3) 사건 → 작업자마다 원 차례(잇따른 같은 원은 하나)
      const chains = new Map(), moves = [], edited = new Map();
      const lastOf = (k) => { const c = chains.get(k); return c && c.length ? c[c.length - 1] : null; };
      for (const i of order) {
        const e = evs[i], k = wkeyOf(e), w = st.workers.get(k), sess = mainKeyOf(k);
        if (e.kind === 'edit') edited.set(sess, true);
        else if (e.kind === 'run' && e.test === true && edited.get(sess)) { T.loop++; if (!T.loopAt || e.t > T.loopAt) T.loopAt = e.t; edited.set(sess, false); }
        const mk = mainKeyOf(k);
        const prevNode = lastOf(k) || (w.agent === 'main' ? null : lastOf(mk));
        const p = pointOf(e, prevNode);
        if (e.kind === 'mention') { if (p) w.mention.add(p); continue; }
        if (!p && isTool(e)) { T.tools.set(e.node, e.kind); T.toolNow = e.node; }
        const bx = boxesOf(e);
        bx.forEach((b) => w.boxes.add(b));
        if (!p) { moves.push({ e, k, bx, point: false }); continue; }
        if (!chains.has(k)) chains.set(k, []);
        const c = chains.get(k);
        const mainAt = !c.length && w.agent !== 'main' && lastOf(mk) ? chains.get(mk).length - 1 : null;
        const isNew = !c.length || c[c.length - 1] !== p;
        if (isNew) c.push(p);
        moves.push({ e, k, bx, point: true, idx: c.length - 1, isNew, mainAt });
      }
      // 4) 갈래 고르기 — 주 대화 먼저, 하위 에이전트는 이어 받은 주 대화 자리에서
      const lanesBy = new Map();
      for (const [k, c] of chains) if (st.workers.get(k).agent === 'main') lanesBy.set(k, laneChain(c, null));
      const instAt = (k, i) => inst(lanesBy.get(k)[i], chains.get(k)[i]);
      for (const [k, c] of chains) {
        if (lanesBy.has(k)) continue;
        const first = moves.find((m) => m.point && m.k === k), mk = mainKeyOf(k);
        lanesBy.set(k, laneChain(c, first && first.mainAt != null && lanesBy.has(mk) ? instAt(mk, first.mainAt) : null));
      }
      // 5) 걸음(번호는 서버 안 차례)
      for (const m of moves) {
        const w = st.workers.get(m.k);
        if (!m.point) { if (m.bx.length) w.nowBoxes = m.bx; continue; }
        const cur = instAt(m.k, m.idx), mk = mainKeyOf(m.k);
        const prev = !m.isNew ? null : m.idx > 0 ? instAt(m.k, m.idx - 1) : m.mainAt != null && lanesBy.has(mk) ? instAt(mk, m.mainAt) : null;
        if (prev && instNode(prev) !== instNode(cur)) {
          const sp = stepOf(prev, cur), n = st.steps.length + 1;
          const step = Object.assign({ n, ev: evKey(m.e), t: m.e.t, wk: m.k }, sp);
          st.steps.push(step);
          w.steps.push(step);
          T.evStep.set(evKey(m.e), { server: sv, n, jump: !sp.key && !flowPath(instNode(sp.a), instNode(sp.b)) });
          if (sp.twin) visit(w, sp.a, (w.visited.get(prev) || { kind: m.e.kind }).kind); // 같은 원의 다른 갈래 자리
        }
        visit(w, cur, m.e.kind);
        w.now = cur;
        w.nowBoxes = m.bx;
      }
      T.by.set(sv, st);
    }
    if (S.step && !(T.by.get(S.step.server) && T.by.get(S.step.server).steps.length >= S.step.n)) S.step = null;
  }
  // 그 서버를 지도에 그리나(하는 중 · 흐리게 남긴 작업자가 있거나, 그 서버의 단계를 고른 때)
  const stepping = (sv) => S.step != null && S.step.server === sv;
  const shownW = (sv, w) => w.state !== 'hidden' || stepping(sv);
  function isShown(sv) {
    const st = S.trace.by.get(sv);
    return !!st && ([...st.workers.values()].some((w) => w.state !== 'hidden') || stepping(sv));
  }

  // ── 지도 위 '지금 작업': 2분 안에 이 저장소 사건이 있는 작업자마다 한 덩어리(누가 · 어느 단계 · 원 · 무엇 · 몇 초 전),
  // 닿은 원은 강조색 채움 · 테 · '작업 중 · 누가', 방금 닿은 원은 한 번 번진다, 단계 머리에 '작업 중'. 언급(명령 글 경로)도 센다 ──
  const WORK_MS = 120000, BURST_MS = 10000;
  function whoOf(e) {
    const s = String(e.session || ''), a = e.agent || 'main';
    if (a === 'main') return t('주 세션 {0}', shortSession(s));
    const d = S.agentDesc.get(a); // 맡김 설명, 없으면 에이전트 종류 + 짧은 번호(같은 종류 여럿을 가른다)
    return d ? t('하위 · {0}', d.name) + (d.by === 'type' ? ' ' + agentShort(a) : '') : t('하위 작업 {0}', agentShort(a));
  }
  // 작업자 갈래 4 — 갈래마다 색 하나(style.css --wk-*) + 머리표 하나(색만으로 가르지 않게). 같은 갈래 안 여러 작업자는 이름표로 가른다
  const WK_ORDER = ['main', 'sub', 'wf', 'other'];
  const WK_MARK = { main: 'M', sub: 'A', wf: 'W', other: '?' };
  const wkLabel = (k) => ({ main: t('{0} 주 대화', S.home), sub: t('{0} 하위 에이전트', S.home), wf: t('{0} 워크플로 하위', S.home), other: t('그 밖') })[k];
  const WK_CLASSES = WK_ORDER.map((k) => 'wk-' + k);
  function workerKind(e) {
    const sv = serverOf(e), s = String(e.session || ''), a = e.agent || 'main';
    if (sv !== S.home || !s) return 'other';
    if (a === 'main') return 'main';
    const d = S.agentDesc.get(a);
    return d && d.by === 'type' && /workflow/i.test(d.name) ? 'wf' : 'sub';
  }
  const flowIds = (e) => (Array.isArray(e.flow) ? e.flow.filter((id) => S.fById.has(id)) : []);
  // 끝난 작업자(isOver) — 지금 작업 · 길 · 겹침에서 바로 뺀다
  function endedWorkers() {
    const of = new Map();
    for (const e of S.events) { const k = wkeyOf(e); if (!of.has(k)) of.set(k, []); of.get(k).push(e); }
    return new Set([...of].filter(([, list]) => isOver(list)).map(([k]) => k));
  }
  function deriveWork(now) {
    const ws = new Map(), nodes = new Map(), ended = endedWorkers();
    let lastT = 0;
    for (const e of S.events) {
      if (e.repo !== REPO) continue;
      if (ended.has(wkeyOf(e))) { const t0 = tmsOf(e); if (t0 > lastT) lastT = t0; continue; }
      const ms = tmsOf(e);
      if (ms > lastT) lastT = ms;
      if (now - ms > WORK_MS) continue;
      const k = wkeyOf(e), ids = flowIds(e);
      let w = ws.get(k);
      if (!w) ws.set(k, w = { k, sv: serverOf(e), e, t: ms, what: '', batch: ids.slice(), nodeT: 0, nodeBatch: [], visits: [], kind: workerKind(e) });
      else if (ms > w.t) { w.e = e; w.t = ms; w.batch = ids.slice(); } else if (ms === w.t) { if (e !== w.e) w.batch.push(...ids); if (!w.e.what && e.what) w.e = e; }
      if (e.what) w.what = e.what;
      if (ids.length && ms > w.nodeT) { w.nodeT = ms; w.nodeBatch = ids.slice(); } else if (ids.length && ms === w.nodeT) w.nodeBatch.push(...ids);
      for (const id of ids) {
        const o = nodes.get(id), edit = e.kind === 'edit', editT = edit ? ms : o ? o.editT : 0; // 작업 중 = 그 원의 파일을 고친 것뿐, 읽기 · 실행은 '읽음'
        if (!o || ms >= o.t) nodes.set(id, { t: ms, k, kind: e.kind, wk: w.kind, editT });
        const last = w.visits[w.visits.length - 1];
        if (!last || last.id !== id) w.visits.push({ id, t: ms, edit }); else { last.t = ms; last.edit = last.edit || edit; } // 들른 원 차례(잇따른 같은 원은 하나)
      }
    }
    for (const w of ws.values()) { w.batch = [...new Set(w.batch)]; w.nodeBatch = [...new Set(w.nodeBatch)]; w.who = whoOf(w.e); }
    return { workers: [...ws.values()].sort((a, b) => b.t - a.t), nodes, lastT, overlaps: deriveOverlaps(now, ended) };
  }
  // 겹침: 서로 다른 작업자가 10분 안에 같은 원 · 같은 파일을 건드림 → [{node | path, ws: [{k, who, kind, t}]}](최근 것 먼저)
  const OVERLAP_MS = 600000;
  function deriveOverlaps(now, ended) {
    const byNode = new Map(), byFile = new Map();
    const put = (m, key, e, ms) => {
      if (!m.has(key)) m.set(key, new Map());
      const k = wkeyOf(e), o = m.get(key).get(k);
      if (!o || ms > o.t) m.get(key).set(k, { k, who: whoOf(e), kind: workerKind(e), t: ms, session: e.session || '' });
    };
    for (const e of S.events) {
      if (e.repo !== REPO || ended.has(wkeyOf(e))) continue;
      const ms = tmsOf(e);
      if (now - ms > OVERLAP_MS) continue;
      for (const id of flowIds(e)) put(byNode, id, e, ms);
      if (e.path) put(byFile, String(e.path).replace(/\/+$/, ''), e, ms);
    }
    const many = (m, key) => [...m].filter(([, ws]) => ws.size > 1)
      .map(([x, ws]) => ({ [key]: x, ws: [...ws.values()].sort((a, b) => b.t - a.t) })).sort((a, b) => b.ws[0].t - a.ws[0].t);
    return { nodes: many(byNode, 'node'), files: many(byFile, 'path') };
  }
  function ageText(ms) {
    const s = Math.max(0, Math.round(ms / 1000));
    return s < 60 ? t('{0}초 전', s) : t('{0}분 {1}초 전', Math.floor(s / 60), s % 60);
  }
  function stageText(id) {
    const n = S.fById.get(id), i = n ? S.stageIx.get(n.stage) : null;
    return i == null ? '' : (i + 1) + ' ' + S.F.stages[i].label;
  }
  function renderNowBar(bar, W, now) {
    bar.hidden = !W.workers.length;
    if (bar.hidden) { bar.replaceChildren(); return; }
    const kids = [el('span', { class: 'nb-h', text: t('지금 작업') })];
    if (!W.workers.length) {
      const d = new Date(W.lastT), today = new Date(now).toDateString() === d.toDateString();
      kids.push(el('span', { class: 'nb-idle', text: t('없음') + (W.lastT ? t(' · 마지막 {0}', today ? clock(W.lastT) : stamp(W.lastT)) : '') }));
      bar.replaceChildren(...kids);
      return;
    }
    const list = el('ol', { class: 'nb-list' });
    for (const w of W.workers) {
      const id = w.batch[0] || null, e = w.e;
      const at = id ? [stageText(id), nameOf(id)].filter(Boolean).join(' › ') + (w.batch.length > 1 ? t(' 외 {0}', w.batch.length - 1) : '')
        : t('원 못 찾음') + (e.path ? ' · ' + shortPath(e) : '');
      const what = w.what || (kindLabel(e) + (e.path ? ' ' + shortPath(e) : ''));
      const open = id ? () => go({ type: 'node', id, inst: homeInst(id) }) : null;
      list.append(el('li', { class: 'nw wk-' + w.kind + (id ? '' : ' no-node') + (altServer(w.sv) ? ' alt' : ''), 'data-worker': w.k, 'data-kind': w.kind,
        tabindex: id ? 0 : null, role: id ? 'button' : null, onclick: open, onkeydown: open ? (ev) => { if (ev.key === 'Enter') open(); } : null },
      el('span', { class: 'nw-who' }, el('span', { class: 'wkb', text: WK_MARK[w.kind] }), el('span', { class: 'sv', text: w.sv }), ' ' + w.who),
      el('span', { class: 'nw-age', text: ageText(now - w.t) }),
      el('span', { class: 'nw-at' }, el('span', { class: 'mk', 'aria-hidden': 'true' }), el('span', { class: 'at', text: at }),
        el('span', { class: 'what', text: ' · ' + what }))));
    }
    // 겹침 한 줄: 같은 파일이 있으면 그 파일, 아니면 같은 원 — 누구 · 누구
    const ov = W.overlaps.files[0] || W.overlaps.nodes[0];
    if (ov) {
      const where = ov.path ? ov.path.split('/').slice(-2).join('/') : nameOf(ov.node);
      const n = W.overlaps.files.length + W.overlaps.nodes.length;
      list.append(el('li', { class: 'nwo' }, el('span', { class: 'ovk', text: t('겹침') }),
        el('span', { class: 'ovw', text: where + ' — ' + ov.ws.map((w) => WK_MARK[w.kind] + ' ' + w.who).join(' · ') +
          (n > 1 ? t(' 외 {0}', n - 1) : '') })));
    }
    kids.push(list);
    bar.replaceChildren(...kids);
  }
  // 범례 갈래: 이 저장소에서 지금 일하는 작업자(실시간 길 live · 2분 안 지금 작업)가 있는 갈래만 색 · 수, 없으면 회색 '쉼'
  function paintLegendKinds(W) {
    const live = new Map();
    const add = (kind, k) => { if (!live.has(kind)) live.set(kind, new Set()); live.get(kind).add(k); };
    for (const sv of S.trace.servers) for (const w of S.trace.by.get(sv).workers.values()) if (w.state === 'live') add(w.kind, w.k);
    for (const w of W.workers) add(w.kind, w.k);
    for (const g of document.querySelectorAll('#tools .wkl')) {
      const n = (live.get(g.getAttribute('data-kind')) || new Set()).size;
      g.classList.toggle('is-off', !n);
      const c = g.querySelector('.wkn');
      if (c) c.textContent = n ? ' ' + n : t(' 쉼');
    }
  }
  function paintWork(tick) { // tick = 1초마다 부른 것 — 그 밖(지도를 새로 그림 · 새 사건)은 늘 다시 칠한다
    const bar = $('#nowbar');
    if (!bar || !S.F) return;
    agentDescs();
    const now = Date.now(), W = deriveWork(now);
    renderNowBar(bar, W, now);
    paintLegendKinds(W);
    // 일하는 작업자도 닿은 원도 없고 지난번에도 없었으면 지도의 원을 모두 훑어 지울 것이 없다(놀고 있는 탭이 1초마다 하던 일)
    const shows = W.workers.length > 0 || W.nodes.size > 0 || W.overlaps.nodes.length > 0;
    if (tick && !shows && !S.workShown) return;
    const gW = $('#work'), gT = $('#worktags'), gB = $('#workburst');
    if (!S.built || !gW) return;
    S.workShown = shows;
    gW.replaceChildren();
    gT.replaceChildren();
    const byNode = new Map();
    for (const g of new Set(document.querySelectorAll('#map .node'))) {
      g.classList.remove('is-work', 'is-read', 'wk-old', 'is-overlap', ...WK_CLASSES);
      if (!byNode.has(g.dataset.node)) byNode.set(g.dataset.node, []);
      if (!byNode.get(g.dataset.node).includes(g)) byNode.get(g.dataset.node).push(g);
    }
    for (const g of document.querySelectorAll('#map .shead')) g.classList.remove('is-work');
    const stagesOn = new Map(), tagOn = new Map();
    // '작업 중 · 누가'는 작업자마다 마지막으로 닿은 원(지금 사건이 원에 못 닿아도 남는다)
    for (const w of W.workers) for (const id of w.nodeBatch) { if (!tagOn.has(id)) tagOn.set(id, []); tagOn.get(id).push(w); }
    paintWorkPaths(W, now);
    const placed = [];
    for (const [id, o] of W.nodes) {
      const els = byNode.get(id) || [];
      if (!els.length) continue;
      const age = now - o.t, k = clamp(1 - age / WORK_MS, 0, 1);
      const st = S.fById.get(id).stage, wkc = 'wk-' + o.wk, edit = o.editT > 0;
      if (edit && (!stagesOn.has(st) || stagesOn.get(st).t < o.t)) stagesOn.set(st, { t: o.t, wk: o.wk });
      for (const g of els) {
        g.classList.add(edit ? 'is-work' : 'is-read', wkc);
        g.classList.toggle('wk-old', age > WORK_MS / 2);
        const q = S.geo.get(g.dataset.id);
        if (!q) continue;
        gW.append(el('svg:circle', { class: 'wring ' + wkc + (edit ? '' : ' rd'), cx: f1(q.x), cy: f1(q.y), r: f1(q.r + 5), 'stroke-opacity': (0.3 + 0.7 * k).toFixed(2) }));
        if (edit && age < BURST_MS && o.t > (S.workBurst.get(id) || 0) && gB) {
          const b = el('svg:circle', { class: 'burst ' + wkc, cx: f1(q.x), cy: f1(q.y), r: f1(q.r + 4) });
          gB.append(b);
          setTimeout(() => b.remove(), 1700);
        }
      }
      if (edit && age < BURST_MS) S.workBurst.set(id, Math.max(S.workBurst.get(id) || 0, o.t));
      const ws = tagOn.get(id);
      const q = S.geo.get(els[0].dataset.id);
      if (!ws || !q) continue;
      const who = ws[0].who.length > 18 ? ws[0].who.slice(0, 17) + '…' : ws[0].who;
      const txt = WK_MARK[ws[0].kind] + (edit ? t(' 작업 중 · ') : t(' 읽음 · ')) + who + (ws.length > 1 ? t(' 외 {0}', ws.length - 1) : '');
      const tw = textW(txt, 10.5, 600) + 10, lb = q.lb;
      const below = lb ? lb.y + lb.h + (q.th || 0) + (q.pills ? q.pills.h + 3 : 0) : q.y + q.r;
      const cands = lb ? [[lb.x + lb.w + 4 + tw / 2, lb.y + 7.5], [q.x, q.y - q.r - 13], [lb.x - 4 - tw / 2, lb.y + 7.5], [q.x, below + 10],
        [q.x + q.r + 6 + tw / 2, q.y], [q.x + q.r + 6 + tw / 2, q.y - q.r - 6], [q.x - q.r - 6 - tw / 2, q.y - q.r - 6], [q.x, below + 27]]
        : [[q.x + q.r + 6 + tw / 2, q.y], [q.x, q.y - q.r - 13]];
      const MW = (S.layout && S.layout.W) || Infinity; // 지도 밖으로 잘리지 않게(왼쪽 끝 첫 칸 원)
      const inside = cands.filter(([cx]) => cx - tw / 2 >= 2 && cx + tw / 2 <= MW - 2);
      const at = freeSpot(inside.length ? inside : cands.map(([cx, cy]) => [clamp(cx, tw / 2 + 2, MW - tw / 2 - 2), cy]), tw, 15, placed);
      if (!at) continue;
      placed.push({ x: at[0] - tw / 2, y: at[1] - 7.5, w: tw, h: 15 });
      const tg = el('svg:g', { class: 'wtag wk-' + ws[0].kind + (edit ? '' : ' rd') + (altServer(ws[0].sv) ? ' alt' : '') });
      tg.append(el('svg:rect', { x: f1(at[0] - tw / 2), y: f1(at[1] - 7.5), width: f1(tw), height: 15, rx: 2 }));
      tg.append(el('svg:text', { x: f1(at[0]), y: f1(at[1] + 3.8), 'text-anchor': 'middle', text: txt }));
      gT.append(tg);
    }
    const heads = (S.layout && S.layout.heads) || new Map();
    for (const [sid, so] of stagesOn) {
      for (const g of new Set(document.querySelectorAll('#map .shead'))) if (g.dataset.stage === sid) g.classList.add('is-work');
      const h = heads.get(sid);
      if (!h) continue;
      const mg = el('svg:g', { class: 'swork wk-' + so.wk });
      mg.append(el('svg:circle', { cx: f1(h.x + h.w - 9), cy: f1(h.y + 9.5), r: 3.6 }));
      mg.append(el('svg:text', { x: f1(h.x + h.w - 16), y: f1(h.y + 13), 'text-anchor': 'end', text: WK_MARK[so.wk] + t(' 작업 중') }));
      gT.append(mg);
    }
    // 겹침: 원 둘레를 작업자 수만큼 나눈 색 테 + '겹침: 누구 · 누구'
    for (const ov of W.overlaps.nodes) {
      const els = byNode.get(ov.node) || [];
      const g0 = els[0], q = g0 && S.geo.get(g0.dataset.id);
      if (!q) continue;
      els.forEach((g) => g.classList.add('is-overlap'));
      const ws = ov.ws.slice(0, 4), r = q.r + 8.5, C = 2 * Math.PI * r, seg = C / ws.length;
      ws.forEach((w, j) => gW.append(el('svg:circle', { class: 'oarc wk-' + w.kind, cx: f1(q.x), cy: f1(q.y), r: f1(r),
        'stroke-dasharray': f1(seg - 2) + ' ' + f1(C - seg + 2), 'stroke-dashoffset': f1(-j * seg) })));
      const txt = t('겹침: ') + ws.map((w) => WK_MARK[w.kind] + ' ' + (w.who.length > 14 ? w.who.slice(0, 13) + '…' : w.who)).join(' · ');
      const tw = textW(txt, 10.5, 600) + 10, lb = q.lb, MW = (S.layout && S.layout.W) || Infinity;
      const below = lb ? lb.y + lb.h + (q.th || 0) + 10 : q.y + q.r + 12;
      const cands = [[q.x, below + 18], [q.x, q.y - q.r - 30], [q.x + q.r + 10 + tw / 2, q.y + 16], [q.x - q.r - 10 - tw / 2, q.y + 16]]
        .map(([cx, cy]) => [clamp(cx, tw / 2 + 2, MW - tw / 2 - 2), cy]);
      const at = freeSpot(cands, tw, 15, placed);
      if (!at) continue;
      placed.push({ x: at[0] - tw / 2, y: at[1] - 7.5, w: tw, h: 15 });
      const og = el('svg:g', { class: 'otag' });
      og.append(el('svg:rect', { x: f1(at[0] - tw / 2), y: f1(at[1] - 7.5), width: f1(tw), height: 15, rx: 2 }));
      og.append(el('svg:text', { x: f1(at[0]), y: f1(at[1] + 3.8), 'text-anchor': 'middle', text: txt }));
      gT.append(og);
    }
  }

  // ── 작업자 길: 걸음(앞 원 → 다음 원)마다 지도 흐름 선을 따라 가장 짧은 길(사이 단계 원을 지남)을 강조색으로. 흐름 길이 없으면
  // (거꾸로 · 다른 갈래) 그때만 강조색 건너뜀 점선. 방금(10초 안) 걸음은 선을 따라 혜성 한 번, 길은 2분 동안 옅어진다.
  // 작업자마다 같은 강조색, 가장 최근 작업자 길만 굵게 ──
  const WORK_STEPS = 8, COMET_MS = 10000;
  function flowAdj() { // 그린 흐름 선(S.eg 의 flow) → 자리마다 [{to, key}] (그림을 다시 그리면 새로)
    if (S.flowAdjOf === S.eg && S.flowAdj) return S.flowAdj;
    const adj = new Map();
    for (const eg of S.eg.values()) {
      if (eg.kind !== 'flow') continue;
      if (!adj.has(eg.source)) adj.set(eg.source, []);
      adj.get(eg.source).push({ to: eg.target, key: eg.key });
    }
    S.flowAdj = adj; S.flowAdjOf = S.eg;
    return adj;
  }
  function placesOf(id) { // 원이 그려진 자리들(집 자리 먼저)
    const out = [homeInst(id)];
    for (const l of optsOf(id)) { const x = inst(l, id); if (!out.includes(x)) out.push(x); }
    return out.filter((x) => S.geo.has(x));
  }
  function flowPath(a, b) { // 원 a → 원 b 흐름 선 열쇠 차례(가장 짧은 길) · 시작 · 끝 자리 | null (그림마다 기억)
    if (S.fpOf !== S.eg) { S.fpMemo = new Map(); S.fpOf = S.eg; }
    const mk = a + '>' + b;
    if (!S.fpMemo.has(mk)) S.fpMemo.set(mk, flowPath0(a, b));
    return S.fpMemo.get(mk);
  }
  function flowPath0(a, b) {
    const from = placesOf(a), to = new Set(placesOf(b)), adj = flowAdj();
    const prev = new Map(from.map((x) => [x, null])), q = from.slice();
    while (q.length) {
      const x = q.shift();
      if (to.has(x) && !from.includes(x)) {
        const keys = [];
        for (let y = x; prev.get(y); y = prev.get(y).from) keys.unshift(prev.get(y).key);
        return { keys, a: S.eg.get(keys[0]).source, b: x };
      }
      for (const { to: y, key } of adj.get(x) || []) if (!prev.has(y)) { prev.set(y, { from: x, key }); q.push(y); }
    }
    return null;
  }
  function paintWorkPaths(W, now) {
    const gL = $('#worklines'), gB = $('#workburst');
    if (!gL) return;
    const lead = W.workers.length ? W.workers[0].k : null;
    const steps = [];
    for (const w of W.workers) {
      const vs = w.visits.slice(-(WORK_STEPS + 1));
      for (let i = 1; i < vs.length; i++) steps.push({ k: w.k, alt: altServer(w.sv), a: vs[i - 1].id, b: vs[i].id, t: vs[i].t, main: w.k === lead, wk: w.kind, edit: !!vs[i].edit });
    }
    const sig = steps.map((s) => s.k + '|' + s.wk + '|' + s.a + '>' + s.b + '@' + s.t + (s.main ? '*' : '') + (s.edit ? 'e' : '')).join(';');
    if (sig !== S.workSig || S.workSigOf !== S.eg) {
      S.workSig = sig; S.workSigOf = S.eg;
      gL.replaceChildren();
      for (const s of steps) {
        // 실제 걸음(흐름 선 하나로 바로) = 실선 + 빛 띠, 지나가기만 한 단계(사이에 건드리지 않은 원) = 흐린 점선, 흐름 길 없음(거꾸로) = 점선 곡선 + 화살
        const fp = flowPath(s.a, s.b), pass = !!fp && fp.keys.length > 1;
        let prims = null;
        if (fp) prims = fp.keys.flatMap((k) => S.eg.get(k).prims);
        else prims = jumpPrims(homeInst(s.a), homeInst(s.b));
        if (!prims || !prims.length) continue;
        const d = primsD(prims);
        if (!s.edit) { // 읽기 · 실행으로만 들른 걸음 = 작업이 아니라 관계선 — 흐린 점선 하나(빛 · 혜성 · 화살 없음)
          gL.append(el('svg:path', { class: 'wref' + (s.alt ? ' alt' : '') + ' wk-' + s.wk, d, 'data-t': s.t, 'data-worker': s.k }));
          continue;
        }
        const cls = (pass ? 'wpass' : 'wpath' + (fp ? '' : ' wjump')) + (s.main ? ' wmain' : '') + (s.alt ? ' alt' : '') + ' wk-' + s.wk;
        const p = el('svg:path', { class: cls, d, 'data-t': s.t, 'data-worker': s.k, 'data-keys': fp ? fp.keys.join(' ') : null,
          'marker-end': fp ? null : 'url(#tipa)' });
        if (fp && !pass) gL.append(el('svg:path', { class: 'wglow wk-' + s.wk + (s.main ? ' wmain' : ''), d, 'data-t': s.t }));
        gL.append(p);
        if (pass) continue; // 지나가기만 한 단계에는 혜성 없음
        const ck = s.k + '|' + s.a + '>' + s.b + '@' + s.t;
        if (gB && now - s.t < COMET_MS && !S.workComet.has(ck) && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
          S.workComet.add(ck);
          if (S.workComet.size > 400) S.workComet = new Set([...S.workComet].slice(-200));
          let len = 300;
          try { len = p.getTotalLength() || len; } catch (_) { /* 길이를 모르면 보통 빠르기 */ }
          const dur = clamp(len / SPEED, 0.9, 3.2), style = 'animation-duration:' + dur.toFixed(2) + 's';
          const c1 = el('svg:path', { class: 'wcomet glow wk-' + s.wk, d, pathLength: 1, style }), c2 = el('svg:path', { class: 'wcomet wk-' + s.wk, d, pathLength: 1, style });
          gB.append(c1, c2);
          setTimeout(() => { c1.remove(); c2.remove(); }, dur * 1000 + 300);
        }
      }
    }
    for (const p of gL.children) { // 2분 동안 옅어짐
      const k = clamp(1 - (now - Number(p.getAttribute('data-t'))) / WORK_MS, 0, 1);
      const o = p.classList.contains('wglow') ? 0.05 + 0.2 * k : p.classList.contains('wref') ? 0.1 + 0.3 * k : p.classList.contains('wpass') ? 0.15 + 0.4 * k : 0.25 + 0.7 * k;
      p.setAttribute('stroke-opacity', o.toFixed(2));
    }
  }
  setInterval(() => paintWork(true), 1000);

  // ── 자료 계약 선: 원을 고르면 그 원의 파일이 쓰는 칸을 읽는 원(화살 → 상대) · 그 원이 읽는 칸을 쓰는 원(화살 → 이 원)으로
  // 긴 줄 · 점 섞인 선(흐름 선 · 작업자 길과 모양으로 가름) + 가운데에 칸 이름 두셋. 답은 /api/xref?node= (원마다 한 번) ──
  const CON_DRAW = 12, CON_TAGS = 6; // 지도에 그리는 상대 원 수 · 칸 이름을 다는 수(오가는 칸이 많은 차례) — 나머지는 옆 칸 목록에
  function contractsOf(id, then) {
    if (S.contracts.has(id)) return S.contracts.get(id);
    S.contracts.set(id, null);
    fetch('/api/xref?repo=' + encodeURIComponent(REPO) + '&node=' + encodeURIComponent(id) + '&n=4', { cache: 'no-store' })
      .then((r) => (r.ok ? r.json() : { partners: [] })).catch(() => ({ partners: [] }))
      .then((j) => { S.contracts.set(id, j); then(); });
    return null;
  }
  function conWords(p) { // 선이 많은 쪽의 칸 먼저
    const sides = (p.in_total || 0) > (p.out_total || 0) ? [p.in_keys, p.out_keys] : [p.out_keys, p.in_keys];
    const keys = [...new Set([...(sides[0] || []), ...(sides[1] || [])])];
    return keys.slice(0, 2).join(' · ') + (keys.length > 2 ? t(' 외 {0}칸', keys.length - 2) : '');
  }
  function paintContracts() {
    const g = $('#conlines');
    if (!g) return;
    const id = S.view.type === 'node' && S.conOn ? S.view.id : null;
    const d = id ? contractsOf(id, () => { S.conSig = ''; paintContracts(); if (S.view.type === 'node' && S.view.id === id) renderDetail(); }) : null;
    const sig = id + '|' + (d ? (d.partners || []).length : '-');
    if (sig === S.conSig && g.dataset.of === sig) return;
    S.conSig = sig; g.dataset.of = sig;
    g.replaceChildren();
    if (!d) return;
    const a = homeInst(id);
    const ps = (d.partners || []).slice(0, CON_DRAW);
    ps.forEach((p, k) => {
      const b = homeInst(p.id);
      if (!geoOf(a) || !geoOf(b) || a === b) return;
      const prims = jumpPrims(a, b);
      if (!prims) return;
      g.append(el('svg:path', { class: 'con', d: primsD(prims), 'data-node': p.id,
        'marker-end': p.out_total ? 'url(#tipc)' : null, 'marker-start': p.in_total ? 'url(#tipc)' : null }));
      if (k >= CON_TAGS) return;
      const c = prims[0].p, f = 0.8, u = 1 - f; // 상대 원 가까이(고른 원 둘레에 글이 몰리지 않게)
      const x = u * u * u * c[0][0] + 3 * u * u * f * c[1][0] + 3 * u * f * f * c[2][0] + f * f * f * c[3][0];
      const y = u * u * u * c[0][1] + 3 * u * u * f * c[1][1] + 3 * u * f * f * c[2][1] + f * f * f * c[3][1];
      const words = conWords(p), w = textW(words, 10) + 10;
      g.append(el('svg:g', { class: 'contag', transform: 'translate(' + x.toFixed(1) + ',' + y.toFixed(1) + ')' },
        el('svg:rect', { x: -w / 2, y: -8, width: w, height: 15, rx: 2 }), el('svg:text', { x: 0, y: 3.5, 'text-anchor': 'middle', text: words })));
    });
  }
  // 다른 가지에서 고치는 중: 원 오른쪽 위 작은 마름모 + 가지 수(살아 있는 가지 = 채움, 오래된 가지만 = 빈 마름모 · 흐림)
  function paintBranches() {
    const g = $('#branchmarks');
    if (!g) return;
    const nodes = (S.branches && S.branches.nodes) || {};
    const sig = Object.keys(nodes).length + '|' + (S.branches ? S.branches.at : '') + '|' + S.geo.size;
    if (sig === S.branchSig && g.dataset.of === sig) return;
    S.branchSig = sig; g.dataset.of = sig;
    g.replaceChildren();
    for (const [id, list] of Object.entries(nodes)) {
      const at = geoOf(homeInst(id));
      if (!at) continue;
      const fresh = list.filter((b) => !b.stale).length;
      const x = at.x + at.r * 0.75 + 3, y = at.y - at.r * 0.75 - 3;
      g.append(el('svg:g', { class: 'bmark' + (fresh ? '' : ' stale'), 'data-node': id, transform: 'translate(' + x.toFixed(1) + ',' + y.toFixed(1) + ')' },
        el('svg:path', { d: 'M0,-4 4,0 0,4 -4,0Z' }), el('svg:text', { x: 6, y: 3.2, text: String(fresh || list.length) })));
    }
  }
  function branchSection(n) {
    const list = (S.branches && S.branches.nodes && S.branches.nodes[n.id]) || [];
    if (!list.length) return [];
    const b = S.branches;
    const out = [el('h3', { text: t('다른 가지에서 고치는 중 {0}', list.length) }),
      el('p', { class: 'note', text: t('아직 {0} 에 합치지 않은 원격 가지가 이 원의 파일을 바꿨다. {1}일 넘게 커밋이 없는 가지는 흐리게 둔다.', b.base || t('기준 가지'), b.stale_days || 14) })];
    out.push(el('ul', { class: 'blist' }, ...list.map((x) => el('li', { class: x.stale ? 'stale' : null },
      el('span', { class: 'bn', text: x.name }),
      el('span', { class: 'bm', text: (x.days != null ? t('{0}일 전', x.days) : '') + t(' · 파일 {0}', x.files_total) + (x.stale ? t(' · 오래됨') : '') }),
      el('span', { class: 'bf', text: (x.files || []).slice(0, 3).join(', ') + (x.files_total > 3 ? ' …' : '') })))));
    return out;
  }
  function contractSection(n) {
    const known = contractsOf(n.id, () => { if (S.view.type === 'node' && S.view.id === n.id) renderDetail(); paintContracts(); });
    if (!known || known.indexed === false || !(known.partners || []).length) return [];
    const out = [el('h3', { text: t('자료 계약') })];
    out.push(el('button', { type: 'button', class: 'con-toggle', 'aria-pressed': S.conOn ? 'true' : 'false',
      onclick: () => { S.conOn = !S.conOn; S.conSig = ''; paintContracts(); renderDetail(); },
      text: S.conOn ? t('지도에서 계약 선 숨기기') : t('지도에 계약 선 보이기') }));
    const d = known;
    const ps = d.partners || [];
    if (!ps.length) { out.push(el('p', { class: 'none', text: d.indexed === false ? t('이 저장소는 자료 계약을 찾지 않습니다.') : t('다른 원과 오가는 자료 칸이 없습니다.') })); return out; }
    if (ps.length > CON_DRAW) out.push(el('p', { class: 'note', text: t('상대 원 {0}곳 — 지도에는 오가는 칸이 많은 {1}곳만 선으로, 칸 이름은 {2}곳에만 단다.', ps.length, CON_DRAW, CON_TAGS) }));
    const ul = el('ul', { class: 'elinks conlist' });
    for (const p of ps) {
      const st = S.fById.get(p.id) ? stageOf(S.fById.get(p.id).stage) : null;
      const rows = [];
      for (const [side, arrow, word] of [['out', '→', t('이 원이 쓰고 저 원이 읽음')], ['in', '←', t('저 원이 쓰고 이 원이 읽음')]]) {
        if (!p[side + '_total']) continue;
        rows.push(el('span', { class: 'lmeta', text: arrow + ' ' + word + t(' · 칸 {0}: ', p[side + '_keys'].length) + p[side + '_keys'].slice(0, 8).join(' · ') +
          (p[side + '_keys'].length > 8 ? ' …' : '') }));
        for (const ln of p[side].slice(0, 2)) {
          rows.push(el('span', { class: 'conev', text: ln.key + '  ' + ln.w.file + ':' + ln.w.line + ' → ' + ln.r.file + ':' + ln.r.line }));
        }
      }
      ul.append(linkItem('link', () => go({ type: 'node', id: p.id }), lineSample('contract'),
        el('span', { class: 'lname', text: nameOf(p.id) + (st ? ' · ' + st.label : '') }), ...rows));
    }
    out.push(ul);
    return out;
  }

  // ── 그림: 갈래 줄(단계 칸) → 실행 자리 → 결과 ─────────────────
  const RNODE = 6, PADY = 7, ROWGAP = 26;
  const TLH = 11.5, TFS = 9.5; // 원 이름 아래 '시험 N · 경우 M' · 이번 실행 통과 · 실패 줄(작은 글)

  function cub(p, q) { const m = (q[0] - p[0]) / 2; return { t: 'C', p: [p, [p[0] + m, p[1]], [q[0] - m, q[1]], q] }; }
  function lineP(p, q) { return { t: 'L', p: [p, q] }; }
  function revPrims(prims) {
    return prims.slice().reverse().map((x) => ({ t: x.t, p: x.p.slice().reverse() }));
  }
  function primsD(prims) {
    let d = '', at = null;
    for (const x of prims) {
      const a = x.p[0];
      if (!at) d += 'M' + f1(a[0]) + ',' + f1(a[1]);
      else if (Math.abs(at[0] - a[0]) > 0.05 || Math.abs(at[1] - a[1]) > 0.05) d += ' L' + f1(a[0]) + ',' + f1(a[1]);
      d += (x.t === 'C' ? ' C' : ' L') + x.p.slice(1).map((q) => f1(q[0]) + ',' + f1(q[1])).join(' ');
      at = x.p[x.p.length - 1];
    }
    return d;
  }
  const overlap = (a, b) => Math.max(0, Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x)) * Math.max(0, Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y));

  // ── 갈래 줄 하나의 그림 ─────────────────────────────────────────
  // 자리(어느 원이 몇째 줄) · 가닥(건너뛰는 선이 지나는 높이) → 높이 · 선 → 선 이름표. 자리와 가닥은 화면 크기와 상관없어 지도마다 한 번만 고른다.
  const TRACK = 8, EFS = 10.5; // 줄기 안 가닥 사이 · 선 이름표 글자 크기
  const seatsOf = new WeakMap(); // 지도(flow) → 갈래마다 고른 자리 · 칸 너비까지 같은 그림

  // 건너뛰는 선 → 가닥. 한 가닥은 원 하나의 것(그 원에서 나가는 선들이거나 그 원으로 들어가는 선들)이라, 가닥을 따라간 길은 모두 진짜 선이다.
  // 모든 선을 덮는 가장 적은 원 = 이분 그래프의 가장 작은 꼭짓점 덮개(가장 큰 짝짓기에서 바로 나온다)
  function tracksOf(skips) {
    const from = [...new Set(skips.map((e) => e.a))], out = new Map(from.map((a) => [a, []]));
    for (const e of skips) out.get(e.a).push(e.b);
    const mate = new Map(); // 받는 원 → 짝
    const seek = (a, seen) => out.get(a).some((b) => {
      if (seen.has(b)) return false;
      seen.add(b);
      if (mate.has(b) && !seek(mate.get(b), seen)) return false;
      mate.set(b, a);
      return true;
    });
    for (const a of from) seek(a, new Set());
    const paired = new Set(mate.values()), left = new Set(from.filter((a) => !paired.has(a))), right = new Set(), todo = [...left];
    while (todo.length) for (const b of out.get(todo.pop())) if (!right.has(b)) {
      right.add(b);
      if (mate.has(b) && !left.has(mate.get(b))) { left.add(mate.get(b)); todo.push(mate.get(b)); }
    }
    const tracks = new Map();
    for (const e of skips) {
      const hub = right.has(e.b) ? 'in|' + e.b : 'out|' + e.a;
      if (!tracks.has(hub)) tracks.set(hub, { id: hub, edges: [], c0: Infinity, c1: -1 });
      const T = tracks.get(hub);
      T.edges.push(e);
      T.c0 = Math.min(T.c0, e.ca); T.c1 = Math.max(T.c1, e.cb);
      e.track = T;
    }
    return [...tracks.values()];
  }

  // 단계 안 차례 → 붙여 앉힐 짝(near)과 옆으로 돌아갈 짝(far). 건너서도 이어지는 것(가 → 나 → 다 가 있으면 가 → 다)은 빼고, 붙이는 것은 한 원의
  // 위아래 두 자리까지 — 들어오는 선이 없는 원(fed 에 없는 원)이 먼저다. 돌아가는 것은 그것 없이는 들어오는 것이 하나도 없는 원과,
  // 부르는 원의 두 자리가 다 차서 밀려난 글 있는 짝뿐이다(여럿이 부르는 원은 이미 받은 화살표가 있으니 원 자세히에 남긴다)
  function linksOf(inner, nodes, lane, fed) {
    const all = inner.map((e) => ({ e, a: e.source, b: e.target })).filter((x) => nodes.has(x.a) && nodes.has(x.b));
    const next = new Map();
    for (const x of all) { if (!next.has(x.a)) next.set(x.a, []); next.get(x.a).push(x.b); }
    const around = (a, b) => { // a → b 를 거치지 않고도 b 에 닿는가
      const seen = new Set([a]), todo = (next.get(a) || []).filter((x) => x !== b);
      while (todo.length) { const at = todo.pop(); if (at === b) return true; if (!seen.has(at)) { seen.add(at); todo.push(...(next.get(at) || [])); } }
      return false;
    };
    const used = new Map(), out = [], root = new Map(), top = (x) => { while (root.has(x)) x = root.get(x); return x; };
    const own = all.filter((y) => !around(y.a, y.b)).sort((x, y) => (fed.has(x.b) ? 1 : 0) - (fed.has(y.b) ? 1 : 0) || (hasText(y.e, lane) ? 1 : 0) - (hasText(x.e, lane) ? 1 : 0) || (Number(y.e.weight) || 0) - (Number(x.e.weight) || 0));
    for (const x of own) {
      if ((used.get(x.a) || 0) > 1 || (used.get(x.b) || 0) > 1 || top(x.a) === top(x.b)) continue; // 자리가 없거나 고리가 된다
      used.set(x.a, (used.get(x.a) || 0) + 1); used.set(x.b, (used.get(x.b) || 0) + 1);
      root.set(top(x.a), top(x.b));
      out.push(x);
    }
    const got = new Set([...fed, ...out.map((x) => x.b)]);
    return { near: out, far: own.filter((x) => !out.includes(x) && ((used.get(x.a) || 0) > 1 && hasText(x.e, lane) || (!got.has(x.b) && got.add(x.b)))) };
  }
  // 사람이나 AI 가 적은 글이 있는 선인가 — 손으로 적은 선의 근거에는 그 줄의 글이 실린다(코드에서 뽑은 선에는 줄 번호만)
  // labels = 갈래마다 글이 다른 선(서버 label_by_lane) — 거기 없는 갈래에서는 코드에서만 찾은 선이다
  const byHand = (e, lane) => (e.evidence || []).some((v) => v.text) && !(e.labels && lane && !(lane in e.labels));
  const textIn = (e, lane) => (e.labels && lane ? e.labels[lane] : e.label) || '', hasText = (e, lane) => counted(e) && byHand(e, lane) && !!textIn(e, lane);

  // 사람이 적은 선과 코드에서만 찾은 선이 함께 있는 지도인가 — 그때만 뒤엣것을 한 단계 흐리게
  const told = () => S.F.edges.some((e) => byHand(e)) && !S.F.edges.every((e) => byHand(e) && !e.labels);

  // 자리 고르기: 정한 차례로 조금씩 옮겨 보며 값(엇갈림 · 오르내림 · 줄 수)이 줄어드는 것만 받는다
  function seatLane(N, nodes, direct, tracks, near, far, lane) {
    const cols = Array.from({ length: N }, () => []), passed = new Array(N).fill(false);
    for (const n of nodes.values()) cols[n.col].push(n);
    for (const T of tracks) for (const e of T.edges) for (let c = e.ca + 1; c < e.cb; c++) passed[c] = true;
    // 가닥 높이: 가로로 겹치는 가닥끼리만 다른 높이
    const clash = (s, u) => s !== u && Math.max(s.c0, u.c0) < Math.min(s.c1, u.c1);
    let deep = 0;
    for (const T of tracks.sort((s, u) => s.c0 - u.c0 || s.c1 - u.c1 || (s.id < u.id ? -1 : 1))) {
      T.lev = null;
      const taken = new Set(tracks.filter((u) => u.lev != null && clash(T, u)).map((u) => u.lev));
      for (let k = 0; T.lev == null; k++) for (const v of k ? [k, -k] : [0]) if (T.lev == null && !taken.has(v)) T.lev = v;
      deep = Math.max(deep, Math.abs(T.lev));
    }
    // 처음 차례: 이웃 칸 평균 자리
    const next = new Map([...nodes.keys()].map((id) => [id, []]));
    for (const e of direct) { next.get(e.a).push(e.b); next.get(e.b).push(e.a); }
    const pos = new Map(), setPos = (c) => c.forEach((n, k) => pos.set(n.id, (k + 1) / (c.length + 1)));
    cols.forEach((c) => { c.sort((p, q) => p.k - q.k); setPos(c); });
    for (let it = 0; it < 4; it++) for (let j = 0; j < N; j++) {
      const c = cols[it % 2 ? N - 1 - j : j], want = new Map(c.map((n) => [n, next.get(n.id).length ? next.get(n.id).reduce((s, x) => s + pos.get(x), 0) / next.get(n.id).length : pos.get(n.id)]));
      c.sort((p, q) => want.get(p) - want.get(q) || p.k - q.k); setPos(c);
    }
    const up = cols.map((c, i) => (passed[i] ? Math.floor(c.length / 2) : Math.floor((c.length - 1) / 2)));
    const seat = (i) => cols[i].forEach((n, k) => { n.row = k - up[i] + (passed[i] && k >= up[i] ? 1 : 0); });
    cols.forEach((c, i) => seat(i));
    // 칸 사이마다 지나는 토막들(같은 가닥의 겹친 토막은 하나로)
    const LV = 0.2, gaps = Array.from({ length: Math.max(0, N - 1) }, () => new Map());
    const put = (g, l, r, w) => gaps[g].set(l.id + '>' + r.id, { l, r, w });
    for (const e of direct) put(e.ca, nodes.get(e.a), nodes.get(e.b), 0.3);
    for (const T of tracks) for (const e of T.edges) {
      put(e.ca, nodes.get(e.a), T, 0.14);
      for (let c = e.ca + 1; c < e.cb - 1; c++) put(c, T, T, 0);
      put(e.cb - 1, T, nodes.get(e.b), 0.14);
    }
    const segs = gaps.map((m) => [...m.values()]), h = (x) => (x.edges ? x.lev * LV : x.row);
    const leaves = new Set([...direct.map((e) => e.a), ...tracks.flatMap((T) => T.edges.map((e) => e.a))]);
    const pairs = near.map((x) => [nodes.get(x.a), nodes.get(x.b), hasText(x.e, lane) ? 8 : 5]), rounds = far.map((x) => [nodes.get(x.a), nodes.get(x.b)]);
    const steep = 1 + Math.max(0, Math.max(0, ...segs.map((l) => l.length)) - 14) / 7; // 한 틈에 선이 몰린 지도일수록 가파른 선을 더 꺼린다
    const cost = () => {
      let v = 0, lo = 0, hi = 0;
      for (const list of segs) for (let i = 0; i < list.length; i++) {
        const s = list[i], a = h(s.l), b = h(s.r);
        v += steep * (s.w * Math.abs(a - b) + 0.02 * (a - b) * (a - b));
        for (let j = i + 1; j < list.length; j++) {
          const u = list[j], d = (a - h(u.l)) * (b - h(u.r));
          if (d < 0) v += 1;
        }
      }
      for (const n of nodes.values()) { if (n.row < lo) lo = n.row; if (n.row > hi) hi = n.row; v += 0.04 * Math.abs(n.row); }
      v += 0.8 * (hi - lo);
      for (const T of tracks) v += 0.12 * Math.abs(T.lev);
      cols.forEach((c, i) => {
        for (let k = 0; k < c.length; k++) for (let j = k + 1; j < c.length; j++) {
          if (!leaves.has(c[k].id) && leaves.has(c[j].id)) v += 0.12;
          if (c[k].k > c[j].k) v += 0.012;
        }
      });
      for (const [a, b, w] of pairs) { const d = cols[a.col].indexOf(b) - cols[a.col].indexOf(a); v += d === 1 ? 0 : d === -1 ? 1 : w; }
      for (const [a, b] of rounds) v += 1.5 * (Math.abs(cols[a.col].indexOf(b) - cols[a.col].indexOf(a)) - 1); // 돌아가는 화살표는 짧을수록
      return v;
    };
    const work = segs.reduce((s, l) => s + l.length * l.length / 2, 0) + nodes.size * 4;
    let left = Math.min(12000, Math.floor(4e7 / (work + 1))), best = cost();
    const tryIt = (go, undo) => {
      if (left-- <= 0) return false;
      go();
      const v = cost();
      if (v < best - 1e-9) { best = v; return true; }
      undo();
      return false;
    };
    const settle = () => { for (let round = 0, moved = true; moved && round < 12 && left > 0; round++) {
      moved = false;
      for (let i = 0; i < N; i++) {
        const c = cols[i], most = passed[i] ? c.length : c.length - 1;
        for (let a = 0; a <= most; a++) { const was = up[i]; if (a !== was && tryIt(() => { up[i] = a; seat(i); }, () => { up[i] = was; seat(i); })) moved = true; }
        for (let gap = 1; gap < c.length; gap++) for (let k = 0; k + gap < c.length; k++) {
          const swap = () => { const x = c[k]; c[k] = c[k + gap]; c[k + gap] = x; seat(i); };
          if (tryIt(swap, swap)) moved = true;
        }
        for (let k = 0; k < c.length; k++) for (let j = 0; j < c.length; j++) if (Math.abs(j - k) > 1) {
          const move = (p, q) => () => { c.splice(q, 0, ...c.splice(p, 1)); seat(i); };
          if (tryIt(move(k, j), move(j, k))) moved = true;
        }
        for (let k = 0; k < c.length; k++) for (let j = k + 2; j <= c.length; j++) { // 한 토막을 뒤집기(차례로 이은 원들이 함께 돈다)
          const flip = () => { c.splice(k, j - k, ...c.slice(k, j).reverse()); seat(i); };
          if (tryIt(flip, flip)) moved = true;
        }
      }
      for (const T of tracks) for (let v = -deep - 1; v <= deep + 1; v++) {
        const was = T.lev, hit = tracks.filter((u) => u.lev === v && clash(T, u));
        if (v === was || hit.some((u) => tracks.some((x) => x !== T && x.lev === was && clash(u, x)))) continue;
        if (tryIt(() => { T.lev = v; hit.forEach((u) => { u.lev = was; }); }, () => { T.lev = was; hit.forEach((u) => { u.lev = v; }); })) moved = true;
      }
    } };
    settle();
    // 막다른 골을 벗어나게: 정해 둔 수열로 몇 칸을 흔들어 다시 고르고, 더 나을 때만 갈아 든다(같은 지도는 늘 같은 그림)
    const snap = () => [cols.map((c) => c.slice()), up.slice(), tracks.map((T) => T.lev)];
    const back = ([a, b, c]) => { a.forEach((x, i) => { cols[i] = x.slice(); up[i] = b[i]; seat(i); }); tracks.forEach((T, i) => { T.lev = c[i]; }); };
    let kept = snap(), top = best, seed = 7;
    const dice = (n) => { seed = (seed * 48271) % 2147483647; return seed % n; };
    for (let turn = 0; turn < 40 && left > 0; turn++) {
      for (let k = 0; k < 3; k++) {
        const i = dice(N), c = cols[i];
        if (!c.length) continue;
        if (c.length > 1) c.splice(dice(c.length), 0, ...c.splice(dice(c.length), 1));
        up[i] = dice(passed[i] ? c.length + 1 : c.length);
        seat(i);
      }
      best = cost();
      settle();
      if (best < top - 1e-6) { top = best; kept = snap(); } else back(kept);
    }
    back(kept);
    return { rows: new Map([...nodes.values()].map((n) => [n.id, n.row])), levs: new Map(tracks.map((T) => [T.id, T.lev])), passed };
  }

  // m = { N, xOf, wOf, cw, fs, LH, FB, air } — 칸 자리와 글자 크기
  function layoutLane(lane, edges, inner, m) {
    if (!seatsOf.has(S.F)) seatsOf.set(S.F, new Map());
    const known = seatsOf.get(S.F), size = [lane, m.cw, m.fs, m.air, m.xOf(0), textW('Hamburg 0123', m.fs)].join('|'); // 글자 너비 — 글꼴이 늦게 오면 다시 그린다
    if (!known.has(size)) known.set(size, drawLane(lane, edges, inner, m, known));
    return known.get(size);
  }
  function drawLane(lane, edges, inner, m, known) {
    const { N, xOf, wOf, cw, fs, LH, FB } = m, r = RNODE, at = (id) => S.stageIx.get(dn(id).stage), mid = (i) => xOf(i) + wOf(i) / 2;
    const order = new Map(S.F.nodes.map((n, i) => [n.id, i])), nodes = new Map();
    for (const e of [...edges, ...inner]) for (const id of [e.source, e.target]) if (!nodes.has(id)) nodes.set(id, { id, col: at(id), k: order.get(id) });
    const es = edges.map((e) => ({ e, a: e.source, b: e.target, ca: at(e.source), cb: at(e.target), key: ekey(lane, e.source, e.target) }));
    const direct = es.filter((e) => e.cb - e.ca === 1), skips = es.filter((e) => e.cb - e.ca > 1);
    const tracks = tracksOf(skips), fed = new Set(es.map((e) => e.b)), { near, far } = linksOf(inner, nodes, lane, fed);
    if (!known.has(lane)) known.set(lane, seatLane(N, nodes, direct, tracks, near, far, lane));
    const { rows, levs, passed } = known.get(lane);
    for (const n of nodes.values()) n.row = rows.get(n.id);
    for (const T of tracks) T.lev = levs.get(T.id);
    const cols = Array.from({ length: N }, () => []);
    for (const n of nodes.values()) cols[n.col].push(n);
    cols.forEach((c) => c.sort((p, q) => p.row - q.row));
    const sideCol = cols[0].length > 8 ? 0 : -1; // 원이 많은 첫 칸은 이름을 원 왼쪽에
    // 왼쪽 이름의 낱말이 반 칸에 안 들면 그 칸의 원을 함께 오른쪽으로 — 낱말을 글자 사이에서 끊지 않는다
    const words = sideCol < 0 ? [] : cols[0].flatMap((n) => String(dn(n.id).label).split(/\s+/)).map((w) => textW(w, fs));
    const push = clamp(Math.ceil(Math.max(0, ...words)) - (cw / 2 - 14), 0, cw / 2 - r - 24);
    for (const n of nodes.values()) {
      const v = dn(n.id);
      n.side = n.col === sideCol;
      const room = n.side ? cw / 2 - 14 + push : cw - 8;
      n.lines = labelLines(v.label, v.files, room, fs).concat(awayLines(lane, v, room, fs));
      n.lw = Math.max(...n.lines.map((l) => textW(l[0] + l[1], fs)));
      n.lh = (n.lines.length - 1) * LH + FB.asc + FB.desc;
      n.up = !n.side && n.row < 0;
      n.x = mid(n.col) + (n.side ? push : 0);
    }
    const apart = (x) => Math.abs(cols[at(x.a)].indexOf(nodes.get(x.a)) - cols[at(x.a)].indexOf(nodes.get(x.b)));
    const drawn = near.concat(far).filter((x) => apart(x) === 1 || ((far.includes(x) || !fed.has(x.b) || hasText(x.e, lane)) && at(x.a) !== sideCol)) // 이름이 왼쪽에 있는 첫 칸에는 돌아갈 자리가 없다
      .map((x) => { const a = nodes.get(x.a), b = nodes.get(x.b); return { x, a, b, hi: a.row < b.row ? a : b, lo: a.row < b.row ? b : a, round: apart(x) > 1, label: hasText(x.e, lane) ? wholeLines(textIn(x.e, lane), cw / 2 - 12, EFS) : [] }; });
    const above = (n) => (n.side ? Math.max(r, n.lines.length * LH / 2) : n.up ? r + 3 + n.lh : r), below = (n) => (n.side ? above(n) : n.up ? r : r + 3 + n.lh);
    const busUp = Math.max(0, ...tracks.map((T) => -T.lev)) * TRACK, busDown = Math.max(0, ...tracks.map((T) => T.lev)) * TRACK;
    const EB = fontBox(EFS), ELH = EFS + 2, half = (i) => (mid(i) + mid(i + 1)) / 2;

    // 줄 높이: 이웃한 줄마다, 두 줄에 다 원이 있는 칸이 바라는 만큼. grow = 선 이름표 자리를 내려고 더 벌린 만큼
    const heights = (grow) => {
      const all = [...nodes.values()].map((n) => n.row), lo = Math.min(0, ...all), hi = Math.max(0, ...all), y = new Map([[0, 0]]);
      const between = (k) => {
        let v = 2 * r + 24;
        for (const c of cols) for (let j = 0; j < c.length; j++) {
          const n = c[j], next = c[j + 1];
          if (n.row === k && next && next.row === k + 1) {
            const link = drawn.find((l) => !l.round && l.hi === n && l.lo === next);
            v = Math.max(v, below(n) + above(next) + (link ? Math.max(16, link.label.length * ELH + 6) : 6));
          }
          if (passed[n.col] && k === 0 && n.row === 1) v = Math.max(v, busDown + 9 + above(n));
          if (passed[n.col] && k === -1 && n.row === -1) {
            v = Math.max(v, busUp + 9 + below(n));
            // 줄기를 건너는 단계 안 화살표의 글은 줄기 위나 아래에 — 가닥 위에 얹으면 가닥의 글로 읽힌다
            const link = drawn.find((l) => !l.round && l.hi === n && l.label.length), h = link ? link.label.length * ELH + 8 : 0;
            if (link && y.get(1) - above(link.lo) - 2 - busDown < h) v = Math.max(v, busUp + h + below(n) + 2);
          }
        }
        return v + grow + (m.air || 0);
      };
      for (let k = 0; k < hi; k++) y.set(k + 1, y.get(k) + between(k));
      for (let k = 0; k > lo; k--) y.set(k - 1, y.get(k) - between(k - 1));
      for (const n of nodes.values()) n.y = y.get(n.row);
      let top = -Math.max(15, busUp + 8), bottom = Math.max(15, busDown + 8);
      for (const n of nodes.values()) { top = Math.min(top, n.y - above(n)); bottom = Math.max(bottom, n.y + below(n)); }
      return { top, bottom };
    };
    // 선: 옆 칸은 원에서 원까지 한 번에, 건너뛰는 선은 넓게 휘어 제 가닥에 들고 나온다
    const route = (e) => {
      const a = nodes.get(e.a), b = nodes.get(e.b), p = [a.x + r, a.y], q = [b.x - r, b.y], out = [];
      const bend = (from, to, k0, k1) => {
        const w = to[0] - from[0];
        out.push(Math.abs(from[1] - to[1]) < 0.5 ? lineP(from, to) : { t: 'C', p: [from, [from[0] + w * k0, from[1]], [to[0] - w * k1, to[1]], to] });
      };
      e.flat = null;
      if (!e.track) bend(p, q, 0.5, 0.5);
      else {
        const T = e.track.lev * TRACK, h0 = half(e.ca), h1 = half(e.cb - 1), ease = Math.min(cw * 0.22, (h1 - h0) * 0.3);
        e.flat = [Math.abs(p[1] - T) < 0.5 ? h0 : h0 + ease, Math.abs(q[1] - T) < 0.5 ? h1 : h1 - ease, T]; // 점선으로 긋는 토막 — 곧은 선은 칸 사이 가운데부터
        bend(p, [h0 + ease, T], 0.55, 0.45);
        out.push(lineP([h0 + ease, T], [h1 - ease, T]));
        bend([h1 - ease, T], q, 0.45, 0.55);
      }
      return out;
    };
    // 가로 STEP 마다 선의 높이 — 이름표가 어느 선을 가리는지 셀 때 쓴다(모든 선은 왼쪽에서 오른쪽으로만 간다)
    const STEP = 4;
    const trace = (e) => {
      const i0 = Math.ceil(e.prims[0].p[0][0] / STEP), last = e.prims[e.prims.length - 1].p, i1 = Math.floor(last[last.length - 1][0] / STEP);
      e.i0 = i0; e.ys = new Float64Array(Math.max(0, i1 - i0 + 1));
      for (const s of e.prims) {
        const P = s.p, A = P[0], Z = P[P.length - 1], n = s.t === 'C' ? 24 : 1;
        let px = A[0], py = A[1];
        for (let k = 1; k <= n; k++) {
          const u = k / n, v = 1 - u;
          const [x, y] = s.t === 'C' ? [0, 1].map((d) => v * v * v * P[0][d] + 3 * v * v * u * P[1][d] + 3 * v * u * u * P[2][d] + u * u * u * P[3][d]) : Z;
          for (let i = Math.max(i0, Math.ceil(px / STEP)); i <= i1 && i * STEP <= x; i++) e.ys[i - i0] = x > px ? py + (y - py) * (i * STEP - px) / (x - px) : y;
          px = x; py = y;
        }
      }
    };
    const inside = (e, b) => { // 선 하나가 상자 안을 지나는 가로 토막 수
      let c = 0;
      for (let i = Math.max(e.i0, Math.ceil(b.x / STEP)), end = Math.min(e.i0 + e.ys.length - 1, Math.floor((b.x + b.w) / STEP)); i <= end; i++) { const y = Math.floor(e.ys[i - e.i0]); if (y >= Math.floor(b.y) && y < Math.floor(b.y + b.h)) c++; }
      return c;
    };
    // 모든 선을 한 장에 찍은 누적 셈판: 상자 안을 지나는 토막 수를 한 번에 읽는다
    let sums = null, sw = 0, sh = 0, sy = 0;
    const ink = (span) => {
      sw = Math.ceil(xOf(N - 1) / STEP + wOf(N - 1) / STEP) + 2; sy = Math.floor(span.top) - 30; sh = Math.ceil(span.bottom) + 30 - sy;
      sums = new Int32Array((sw + 1) * (sh + 1));
      for (const e of es) for (let k = 0; k < e.ys.length; k++) { const y = Math.floor(e.ys[k]) - sy; if (y >= 0 && y < sh) sums[(e.i0 + k + 1) * (sh + 1) + y + 1]++; }
      for (let i = 1; i <= sw; i++) for (let y = 1, run = 0; y <= sh; y++) { run += sums[i * (sh + 1) + y]; sums[i * (sh + 1) + y] = sums[(i - 1) * (sh + 1) + y] + run; }
    };
    const inked = (b) => {
      const x0 = clamp(Math.ceil(b.x / STEP), 0, sw), x1 = clamp(Math.floor((b.x + b.w) / STEP) + 1, x0, sw), y0 = clamp(Math.floor(b.y) - sy, 0, sh), y1 = clamp(Math.floor(b.y + b.h) - sy, y0, sh), H = sh + 1;
      return sums[x1 * H + y1] - sums[x0 * H + y1] - sums[x1 * H + y0] + sums[x0 * H + y0];
    };
    const nameBox = (n) => (n.side ? { x: n.x - r - 5 - n.lw, y: n.y - n.lines.length * LH / 2, w: n.lw, h: n.lines.length * LH } : { x: n.x - n.lw / 2, y: n.up ? n.y - r - 3 - n.lh : n.y + r + 3, w: n.lw, h: n.lh });
    const place = (grow) => { const span = heights(grow); for (const e of es) { e.prims = route(e); trace(e); } ink(span); return span; };

    // 이름 자리: 원 위 · 아래 가운데 선이 덜 끊기는 쪽. 줄을 벌려야 하면 그만큼 값을 치른다
    const cut = () => { let c = 0; for (const n of nodes.values()) c += inked(nameBox(n)); return c; };
    let span = place(0);
    if (nodes.size <= 60) {
      let was = cut() * STEP + 2.2 * (span.bottom - span.top);
      for (const n of [...nodes.values()].sort((p, q) => p.col - q.col || p.row - q.row)) {
        if (n.side) continue;
        n.up = !n.up;
        span = place(0);
        const now = cut() * STEP + 2.2 * (span.bottom - span.top);
        if (now < was - 1) was = now; else n.up = !n.up;
      }
      span = place(0);
    }

    // 글 상자가 다른 것을 덮거나(크게) 몇 픽셀 안에 붙는(조금) 값
    const crowd = (b, f, mx, my) => {
      const w = Math.min(b.x + b.w + mx, f.x + f.w) - Math.max(b.x - mx, f.x), h = w > 0 ? Math.min(b.y + b.h + my, f.y + f.h) - Math.max(b.y - my, f.y) : 0;
      if (h <= 0) return 0;
      const on = overlap(b, f);
      return on ? 400 + on : 12 + 0.15 * w * h;
    };
    // 선 이름표: 한 원으로 모이거나 한 원에서 갈라지는 선 셋 넘게 글이 같으면 그 원 곁에 하나만
    const said = es.filter((e) => hasText(e.e, lane)), fans = new Map(), once = new Set(), texts = [];
    for (const e of said) for (const end of ['a', 'b']) {
      const text = textIn(e.e, lane), k = end + '|' + e[end] + '|' + text;
      if (!fans.has(k)) fans.set(k, { end, text, es: [] });
      fans.get(k).es.push(e);
    }
    for (const x of [...fans.values()].sort((p, q) => q.es.length - p.es.length)) {
      const own = x.es.filter((e) => !once.has(e));
      if (own.length > 2) { own.forEach((e) => once.add(e)); texts.push({ es: own, end: x.end, text: x.text }); }
    }
    for (const e of said) if (!once.has(e)) texts.push({ es: [e], text: textIn(e.e, lane) });
    // 같은 글이 이 갈래에 열두 번 넘게 되풀이되면 말해 주는 것이 없다(칸마다 붙인 틀 글)
    const times = new Map();
    for (const x of texts) times.set(x.text, (times.get(x.text) || 0) + 1);
    const labels = texts.filter((x) => times.get(x.text) <= 12).map((x) => {
      const room = Math.min(...x.es.map((e) => nodes.get(e.b).x - nodes.get(e.a).x)) - 2 * r - 26, wide = x.es[0].track ? cw * 0.8 : room;
      const form = (lines) => ({ lines, w: Math.max(...lines.map((l) => textW(l, EFS))) + 6, h: (lines.length - 1) * ELH + EB.asc + EB.desc + 1 });
      const forms = new Map(); // 넓게 한 줄 · 좁게 두세 줄
      for (const k of [1, 0.7, 0.5]) { const f = form(wholeLines(x.text, Math.max(48, wide * k), EFS)); if (!forms.has(f.lines.length)) forms.set(f.lines.length, f); }
      return Object.assign(x, { forms: [...forms.values()].slice(0, 3), bits: form(wholeLines(x.text, room + 10, EFS, FAMILY, true)) }); // bits: 두 원 사이에 드는 낱말이 없을 때, 코드 이름을 그 안의 낱말 자리에서 나눈 꼴
    });
    // 단계 안 화살표의 글: 화살표 오른쪽이 먼저, 왼쪽이 비면 왼쪽 — 선과 이름을 가장 덜 가리는 높이
    const pin = (taken) => {
      // 돌아가는 화살표: 사이 이름의 왼쪽 밖으로 곧게 지나, 다른 선처럼 왼쪽에서 원에 든다. 한 원에서 나가거나 한 원으로 들어가는 것끼리는 한 줄을 함께 쓴다
      const rounds = drawn.filter((l) => l.round), rails = new Map(), many = (end, n) => rounds.filter((l) => l[end] === n).length;
      for (const l of rounds) {
        const hub = many('a', l.a) >= many('b', l.b) ? l.a : l.b, wide = Math.max(12, ...cols[hub.col].map(nameBox).filter((f) => f.y + f.h > l.hi.y + r && f.y < l.lo.y - r).map((f) => f.w / 2)) + 7;
        l.rail = rails.get(hub) || { col: hub.col, wide: 0 }; l.rail.wide = Math.max(l.rail.wide, wide); rails.set(hub, l.rail);
      }
      for (const l of rounds) {
        const a = l.a, b = l.b, d = l.hi === a ? 1 : -1, y0 = l.hi.y, y1 = l.lo.y, wide = l.rail.wide + 7 * [...rails.values()].filter((o) => o.col === a.col).indexOf(l.rail);
        const x = l.x0 = a.x - wide, k = Math.min(24, (y1 - y0) / 2.5), p = [a.x - r * 0.72, a.y + d * r * 0.72], q = [b.x - r - 1.5, b.y], clear = a.up === d > 0; // clear: 나가는 쪽에 제 이름이 없다
        l.prims = [{ t: 'C', p: [p, clear ? [p[0] - wide * 0.4, p[1] + d * k * 0.5] : [p[0] - wide * 0.4, p[1] + d * 4], [x, a.y + d * k * (clear ? 0.8 : 0.5)], [x, a.y + d * k * (clear ? 1.4 : 1)]] }, lineP([x, a.y + d * k * (clear ? 1.4 : 1)], [x, b.y - d * k]),
          { t: 'C', p: [[x, b.y - d * k], [x, b.y - d * k * 0.25], [x + wide * 0.3, b.y], q] }];
        taken.push({ x: x - 4, y: y0 + r, w: 8, h: y1 - y0 - r });
      }
      for (const l of drawn) {
        l.y0 = l.round ? l.hi.y + 8 : l.hi.y + below(l.hi) + 2; l.y1 = l.round ? l.lo.y - 8 : l.lo.y - above(l.lo) - 2; l.box = null;
        if (!l.label.length) continue;
        const x0 = l.round ? l.x0 : l.hi.x;
        const w = Math.max(...l.label.map((s) => textW(s, EFS))), h = l.label.length * ELH, aim = !l.round ? (l.y0 + l.y1 - h) / 2 : l.hi === l.a ? l.y1 - h - 6 : l.y0 + 6, end = xOf(N - 1) + wOf(N - 1);
        const near = taken.filter((f) => f.y < l.y1 + 4 && f.y + f.h > l.y0 - 4 && Math.abs(f.x + f.w / 2 - x0) < 1.6 * cw);
        let best = Infinity;
        for (const side of [1, -1]) for (let y = Math.min(l.y0, aim); y <= Math.max(l.y1 - h, aim); y++) {
          const b = { x: side > 0 ? x0 + 8 : x0 - 8 - w, y, w, h };
          let c = 7 * inked({ x: b.x - 1, y: y - 3, w: w + 2, h: h + 6 }) + Math.abs(y - aim) * 0.4 + (side > 0 ? 0 : 12) + (b.x < xOf(0) || b.x + w > end ? 400 : 0);
          for (const f of near) { const o = overlap({ x: b.x - 3, y, w: w + 6, h }, f); if (o) c += 200 + o; }
          if (c < best) { best = c; l.box = b; l.side = side; }
        }
        taken.push(l.box);
      }
    };
    const setLabels = () => {
      const fixed = [...nodes.values()].flatMap((n) => [nameBox(n), { x: n.x - r - 2, y: n.y - r - 2, w: 2 * r + 4, h: 2 * r + 4, dot: true }]);
      pin(fixed);
      for (const l of drawn) if (!l.round) fixed.push({ x: l.hi.x - 4, y: l.hi.y, w: 8, h: l.lo.y - l.hi.y });
      for (const x of labels) {
        const e = x.es[0], own = x.end ? es.filter((o) => o[x.end] === e[x.end]) : x.es, left = nodes.get(e.a).x + r + 5, right = nodes.get(e.b).x - r - 5, len = right - left, out = [];
        const yAt = (px) => { const i = Math.round(px / STEP); let s = 0; for (const o of x.es) s += o.ys[clamp(i - o.i0, 0, o.ys.length - 1)]; return s / x.es.length; };
        const tall = 1.3 * Math.max(...x.forms.map((s) => s.h)) + 5, lo = Math.min(...x.es.map((o) => Math.min(...o.ys))) - tall, hi = Math.max(...x.es.map((o) => Math.max(...o.ys))) + tall;
        const near = fixed.filter((f) => f.x < right + 5 && f.x + f.w > left - 5 && f.y < hi && f.y + f.h > lo); // 이 글이 닿을 수 있는 것만
        let most = Infinity;
        const seat = (s, cx, y, dy, far, near) => { // far: 제 선에서 비켜난 만큼(글 높이의 반이 1)
          const slope = Math.abs(yAt(cx + 8) - yAt(cx - 8)) / 16, aim = s.w > len ? (left + right) / 2 : x.end === 'b' ? right - s.w / 2 : x.end === 'a' ? left + s.w / 2 : (left + right) / 2;
          const b = { x: cx - s.w / 2, y: y + dy - s.h / 2, w: s.w, h: s.h, lines: s.lines };
          let c = (Math.abs(cx - aim) / len) * (x.end ? 60 : 9) + slope * 14 + far + (s.lines.length - x.forms[0].lines.length) * 12 + Math.max(0, s.lines.length - 2) * 30;
          if (c >= most) return;
          for (const f of near) c += crowd(b, f, 4, 1);
          if (c >= most) return;
          // 다른 선을 가리는 만큼, 그리고 다른 선과 한 줄로 겹친 자리(누구의 글인지 모른다)만큼 값을 치른다. 한 원에 모이는 글은 그 원의 다른 선 위여도 된다
          const on = { x: Math.round(cx / STEP) * STEP, y: y - 2, w: 0, h: 4 };
          let same = inked(on), end = 0, hide = 0;
          for (const o of own) same -= inside(o, on);
          if (c + 60 * same > most) return;
          // 제 선에서 비켜난 글의 끝에 다른 선이 닿으면 그 선의 글로 읽힌다
          for (const q of dy ? [{ x: b.x - 16, y: y + dy - 4, w: 16, h: 8 }, { x: b.x + b.w, y: y + dy - 4, w: 16, h: 8 }] : []) { end += inked(q); for (const o of own) end -= inside(o, q); }
          if (c + 60 * same + 12 * end > most) return;
          for (const q of [b, { x: b.x - 6, y: b.y, w: b.w + 12, h: b.h }]) { hide += inked(q); for (const o of own) hide -= inside(o, q); }
          c += 8 * hide + 60 * same + 12 * end;
          out.push({ b, c });
          if (out.length > 165) { out.sort((p, q) => p.c - q.c).length = 80; most = out[79].c; } // 여든 자리만 남긴다 — 그보다 비싼 자리는 끝까지 셈하지 않는다
        };
        const between = (s, more) => { for (let cx = left + s.w / 2; cx <= right - s.w / 2 + 0.01; cx += STEP) for (const k of [0, -1, 1, -1.6, 1.6]) seat(s, cx, yAt(cx), k * (s.h / 2 + 2), k * k * 14 + more, near); };
        for (const s of x.forms) between(s, 0);
        // 낱말 하나가 두 원 사이보다 길어 어느 꼴도 안 들면(글을 빼지 않는다), 또는 사이 어디에 놓아도 다른 글을 덮으면: 옆으로 뻗되 원과 이름의 바로 위나 아래로 비켜난 자리까지 본다
        const reach = !out.length ? 60 : out.every((p) => p.c > 460) ? 14 : 0;
        if (reach) for (const s of x.forms) {
          const mid = (left + right) / 2, wide = Math.max(4, s.w / 2 - 12), around = fixed.filter((f) => f.x < mid + wide + s.w / 2 + 5 && f.x + f.w > mid - wide - s.w / 2 - 5 && f.y < hi + 60 && f.y + f.h > lo - 60);
          for (let at = mid - wide; at <= mid + wide + 0.01; at += STEP) {
            const cx = clamp(at, xOf(0) + s.w / 2, xOf(N - 1) + wOf(N - 1) - s.w / 2); // 지도 밖으로 나가지 않는다 — 자리가 하나도 없는 글은 생기지 않는다
            const y = yAt(cx), beside = around.filter((f) => f.x < cx + s.w / 2 + 4 && f.x + f.w > cx - s.w / 2 - 4), dys = new Set([0, -1, 1].map((k) => k * (s.h / 2 + 2)));
            for (const f of beside) { dys.add(f.y - 1.5 - s.h / 2 - y); dys.add(f.y + f.h + 1.5 + s.h / 2 - y); }
            for (const dy of dys) {
              const k = Math.abs(dy) / (s.h / 2 + 2);
              if (Math.abs(dy) > s.h / 2 + reach) continue;
              // 제 선과 글 사이에 다른 선이나 이름이 끼면 그것의 글로 읽힌다
              const gap = { x: cx - s.w / 2, y: dy < 0 ? y + dy + s.h / 2 : y, w: s.w, h: Math.max(0, Math.abs(dy) - s.h / 2) };
              let far = k < 1.6 ? k * k * 14 : 36 + 5 * (Math.abs(dy) - 1.6 * (s.h / 2 + 2));
              for (const f of beside) if (f.dot && overlap({ x: gap.x, y: y + dy - s.h / 2, w: s.w, h: s.h }, f)) far += 300; // 원은 이름보다 더 덮지 않는다
              if (gap.h > 2) { far += 12 * inked(gap); for (const o of own) far -= 12 * inside(o, gap); for (const f of beside) if (overlap(gap, f)) far += 60; }
              seat(s, cx, y, dy, far, beside);
            }
          }
        }
        if (reach === 60 && x.bits.w <= len) between(x.bits, 90);
        x.spots = out.sort((p, q) => p.c - q.c).slice(0, 80);
        x.at = null;
        x.zone = [Math.min(...x.spots.map((s) => s.b.x)), Math.max(...x.spots.map((s) => s.b.x + s.b.w)), Math.min(...x.spots.map((s) => s.b.y)), Math.max(...x.spots.map((s) => s.b.y + s.b.h))];
      }
      for (const x of labels) x.near = labels.filter((o) => o !== x && o.zone[0] < x.zone[1] + 12 && o.zone[1] > x.zone[0] - 12 && o.zone[2] < x.zone[3] + 2 && o.zone[3] > x.zone[2] - 2);
      let total = 0;
      const turn = labels.slice().sort((p, q) => (p.spots.length ? p.spots[Math.min(5, p.spots.length - 1)].c : 1e6) - (q.spots.length ? q.spots[Math.min(5, q.spots.length - 1)].c : 1e6)).reverse();
      for (let pass = 0; pass < 4; pass++) {
        let moved = false;
        total = 0;
        for (const x of turn) {
          let best = null;
          for (const s of x.spots) {
            if (best && s.c >= best.c) break;
            let c = s.c;
            for (const o of x.near) if (o.at) c += crowd(s.b, o.at, 12, 2);
            if (!best || c < best.c) best = { c, b: s.b };
          }
          if (best && best.b !== x.at) moved = true;
          x.at = best && best.b; x.bad = best ? best.c : 1e4;
          total += x.bad;
        }
        if (!moved) break; // 아무도 옮기지 않았으면 다음 바퀴도 같다
      }
      return total;
    };
    if (labels.length) {
      const worth = () => setLabels() + 0.3 * cut() * STEP + 4 * (span.bottom - span.top);
      let best = null, grow = 0;
      for (const g of [0, 6, 12, 18]) {
        span = place(g);
        const v = worth();
        if (!best || v < best.v - 1) best = { v, g };
        if (!labels.some((x) => x.bad > 60)) break;
      }
      grow = best.g;
      span = place(grow);
      setLabels();
      // 글 자리가 마땅찮은 선은 두 끝 원의 이름을 반대쪽으로 넘겨 본다
      const tried = new Set();
      for (let k = 0; k < 20; k++) { // 여덟 번을 넘기면 다른 글이나 원을 덮은 것만
        const x = labels.filter((y) => y.bad > (k < 8 ? 45 : 400) && !tried.has(y)).sort((p, q) => q.bad - p.bad)[0];
        if (!x) break;
        tried.add(x);
        for (const id of [x.es[0].a, x.es[0].b]) {
          const n = nodes.get(id);
          if (n.side) continue;
          n.up = !n.up;
          span = place(grow);
          const v = worth();
          if (v < best.v - 1) best.v = v; else n.up = !n.up;
        }
      }
      span = place(grow);
      setLabels();
    }
    if (!labels.length) pin([...nodes.values()].map(nameBox));
    const boxes = [...labels.map((x) => x.at), ...drawn.map((l) => l.box)].filter(Boolean); // 맨 위 · 맨 아래 글이 갈래 이름이나 다음 갈래를 덮지 않게
    return { nodes, cols, es, tracks, passed, links: drawn, labels, top: Math.min(span.top, ...boxes.map((b) => b.y + 8)), bottom: Math.max(span.bottom, ...boxes.map((b) => b.y + b.h - 8)), busUp, busDown, half };
  }

  function build(up, air = 0, gapV = ROWGAP) { // up: 그림이 칸보다 낮을 때 한 번 더 그리며 키우는 배율(1 초과) · air: 그래도 남는 높이를 줄 사이에 나눈 값 · gapV: 갈래 사이
    const svg = $('#map');
    svg.replaceChildren();
    S.geo = new Map();
    S.eg = new Map();
    S.entry = new Map();
    S.built = false;
    S.partSig = '';
    if (!S.F || !S.F.nodes.length) { svg.style.height = ''; svg.style.width = ''; return; }
    const mb = $('#mapbox');
    const BW = mb.clientWidth, VH = mb.clientHeight;
    if (BW < 300 || VH < 120) return;
    const F = S.F, P = S.P, stages = F.stages, N = stages.length, allOuts = S.map.outputs || [];

    // 가로: 단계 칸 · 실행 자리 칸(한 줄) · 결과 칸. 단계 칸이 60 아래면 넓게 그린 뒤 창 너비에 맞춰 줄인다
    const pad = clamp(BW * 0.006, 6, 12), gap = 2;
    const boxOrder = P.boxes.map((b) => b.id);
    const bix = new Map(boxOrder.map((id, i) => [id, i]));
    const hops = [];
    for (const l of P.links) {
      if (!bix.has(l.source) || !bix.has(l.target) || l.source === l.target) continue;
      const p = bix.get(l.source), q = bix.get(l.target), a = Math.min(p, q), b = Math.max(p, q);
      let h = hops.find((x) => x.a === a && x.b === b);
      if (!h) hops.push(h = { a, b, down: [], up: [] });
      h[p < q ? 'down' : 'up'].push(l.short || l.label);
    }
    const nextHop = new Map(hops.filter((h) => h.b === h.a + 1).map((h) => [h.a, h]));
    // 옆길은 긴 것일수록 바깥 — 한 상자에 드나드는 옆길끼리 엇갈리지 않는다(rail 0 = 상자에 가장 가까운 길)
    const sideHops = hops.filter((h) => h.b > h.a + 1).sort((p, q) => (p.b - p.a) - (q.b - q.a) || p.a - q.a), passes = (h, i) => h.a <= i && i < h.b;
    for (const [k, h] of sideHops.entries()) h.rail = Math.max(-1, ...sideHops.slice(0, k).filter((o) => o.a <= h.b && h.a <= o.b).map((o) => o.rail)) + 1;
    const rails = Math.max(0, ...sideHops.map((h) => h.rail + 1));
    const SG = rails ? 8 + 6 * rails : 0; // 옆길이 차지하는 폭
    // 상자는 이름의 가장 긴 낱말이 통째로 드는 폭까지 넓힌다 — 이름이 낱말 가운데서 끊기면 다른 이름으로 읽힌다
    const longest = (labels, px, weight) => Math.ceil(Math.max(0, ...labels.flatMap((x) => String(x || '').split(/\s+/)).map((w) => textW(w, px, weight))));
    const pw = P.boxes.length ? Math.max(clamp(BW * 0.085, 112, 150), Math.min(190, SG + 13 + longest(P.boxes.map((b) => b.label), 11.5, 600))) : 0, placeGap = P.boxes.length ? clamp(BW * 0.014, 16, 26) : 0;
    // 결과는 오른쪽 칸
    const outs = allOuts;
    const outW = outs.length ? Math.max(clamp(BW * 0.058, 78, 112), Math.min(140, 13 + longest(outs.flatMap((o) => wordBits(o.label)), 11.5))) : 0, outGap = outs.length ? clamp(BW * 0.014, 16, 24) : 0;
    const fixed = 2 * pad + gap * (N - 1) + placeGap + pw + outGap + outW;
    // 흐름에 원이 하나도 없는 단계(파일이 모두 흐름 밖)는 이름만큼 좁게 — 남는 폭은 선이 꺾일 칸 사이 틈으로
    const thin = stages.map((st, i) => (F.nodes.some((n) => n.alone == null && n.stage === st.id) ? 0 : Math.max(56, textW(stageName(st.label, i), 13.5, 600) + 24)));
    const thinW = thin.reduce((a, v) => a + v, 0), nWide = thin.filter((v) => !v).length || 1;
    let W = BW / (up || 1), cw = (W - fixed - thinW) / nWide;
    if (cw < 60) { cw = 60; W = Math.ceil(fixed + thinW + nWide * cw); }
    const wOf = (i) => thin[i] || cw;
    const zoom = BW / W > 1 ? BW / W : Math.min(1, BW / W), VHL = VH / zoom;
    const x0s = pad;
    const xOf = (i) => x0s + i * gap + thin.slice(0, i).reduce((a, v) => a + (v || cw), 0);
    const sx1 = xOf(N - 1) + wOf(N - 1); // 단계 칸 끝
    const px = sx1 + placeGap, ox = px + pw + outGap;
    const fs = cw < 80 ? 10.5 : cw < 150 ? 11.5 : 12.5, LH = fs + 2.5, FB = fontBox(fs);
    const F10 = fontBox(10);
    const coll = [];

    // 세로 머리: 묶음 괄호 줄 → 단계 머리(번호 · 이름 — 풀이는 머리를 누르면 옆 칸)
    const GH = pw || outs.length ? 22 : 0, y0 = pad + GH; // 묶음 괄호가 없으면 그 줄도 없다
    // 좁은 칸에서 낱말이 끊기면(differen|ce) 옆 여백을 줄이고, 그래도 모자라면 단계 이름을 모두 같은 크기로 줄인다(11px 까지)
    const headFit = (room) => Math.min(1, ...stages.map((s, i) => (wOf(i) - room) / longest(wordBits(stageName(s.label, i)), 13.5, 600)));
    const headPad = headFit(22) < 1 ? 7 : 12, headPx = clamp(13.5 * headFit(headPad + 5), 11, 13.5);
    const heads = stages.map((s, i) => breakLines(stageName(s.label, i), wOf(i) - (headPad < 12 ? headPad + 4 : 22), headPx, 600));
    const headH = 24 + Math.max(...heads.map((h) => h.length)) * 17 + 12;
    const areaTop = y0 + headH + 4;
    const LOOPH = S.map.loop ? 46 : 0;

    // 공통 크기

    const G = (cls) => el('svg:g', { class: cls });
    const gBg = G('bgs'), gBand = G('bands'), gRowT = G('rowtext'), gTop = G('groups'), gHead = G('heads'), gSlot = G('slots'),
      gEdge = G('edges'), gSaid = G('flabs'), gOutL = G('olines'), gLit = el('svg:g', { class: 'lit', id: 'lit' }), gNode = G('nodes'),
      gBox = G('pboxes'), gOut = G('outs'), gHit = G('ehits'), gPart = el('svg:g', { class: 'parts', id: 'parts' }),
      gBadge = el('svg:g', { class: 'badges', id: 'badges' }), gLab = G('elabels'),
      gWork = el('svg:g', { class: 'work', id: 'work' }), gWorkB = el('svg:g', { class: 'workburst', id: 'workburst' }),
      gWorkL = el('svg:g', { class: 'worklines', id: 'worklines' }),
      gWorkT = el('svg:g', { class: 'worktags', id: 'worktags' });
    const fills = stages.map(() => COLBG);

    const chainsAll = [], innerAll = [], labelsAll = [];
    // 갈래 줄 하나를 그 높이에 앉힌다
    function seatRow(Rw, top) {
      const lane = Rw.id, G0 = layoutLane(lane, Rw.edges, Rw.inner, { N, xOf, wOf, cw, fs, LH, FB, air });
      const y0 = top + PADY - G0.top, H = G0.bottom - G0.top + 2 * PADY;
      const shift = (prims) => prims.map((x) => ({ t: x.t, p: x.p.map((q) => [q[0], q[1] + y0]) }));
      // 통과 자리(건너뛴 단계): 누르면 까닭
      const slots = new Map();
      for (const ch of G0.es) {
        const path = [inst(lane, ch.a)];
        for (const p of (ch.e.pass || []).slice().sort((a, b) => S.stageIx.get(a.stage) - S.stageIx.get(b.stage))) {
          const sid = lane + '|slot:' + p.stage;
          if (!slots.has(sid)) slots.set(sid, { id: sid, lane, stage: p.stage, whys: new Map(), edges: [] });
          const sl = slots.get(sid);
          sl.edges.push(ch.key);
          sl.whys.set(p.why, (sl.whys.get(p.why) || 0) + 1);
          path.push(sid);
        }
        path.push(inst(lane, ch.b));
        chainsAll.push({ key: ch.key, ids: path, e: ch.e, lane, prims: shift(ch.prims), flat: ch.flat && [ch.flat[0], ch.flat[1], ch.flat[2] + y0] });
      }
      for (const sl of slots.values()) {
        const i = S.stageIx.get(sl.stage), x0 = xOf(i), levs = G0.tracks.filter((T) => T.c0 < i && T.c1 > i).map((T) => T.lev * TRACK);
        S.geo.set(sl.id, { type: 'slot', id: sl.id, lane, col: i, x0: x0 + 3, x1: x0 + wOf(i) - 3, y0: y0 + Math.min(...levs) - 3, y1: y0 + Math.max(...levs) + 3, cx: x0 + wOf(i) / 2, slot: sl });
      }
      for (const n of G0.nodes.values()) {
        const id = inst(lane, n.id);
        S.geo.set(id, { type: 'node', id, node: n.id, lane, col: n.col, x: n.x, y: n.y + y0, r: RNODE, lines: n.lines, up: n.up, side: n.side, alone: false, pills: null });
      }
      for (const l of G0.links) innerAll.push({ lane, l, y0 });
      for (const x of G0.labels) if (x.at) labelsAll.push({ lane, keys: x.es.map((e) => e.key), lines: x.at.lines, x: x.at.x + x.at.w / 2, y: x.at.y + y0 });
      return { H };
    }

    // ── 줄 쌓기: 갈래마다 [이름 · 한 줄 설명] [띠 머리: 통신 → 띠 이름] [원] ──
    const stageW = sx1 - xOf(0);
    let y = areaTop;
    const rows = [];
    const rowList = F.lanes.map((L) => ({ id: L.id, L, edges: S.laneEdges.get(L.id) || [], inner: (F.inner || []).filter((e) => (e.lanes || []).includes(L.id)) }));
    for (const Rw of rowList) {
      const L = Rw.L;
      const titleW = textW(L.label, 13.5, 650), dash = '   ';
      const rowW = stageW;
      const descL = textW(L.label + dash + L.desc, 13.5) + 24 <= rowW ? [] : breakLines(L.desc, rowW - 24, 11.5);
      const TH = 30 + descL.length * 14;
      // 띠: 그 갈래가 쓰는 단계 범위 안에서 띠마다 [시작 단계, 다음 띠 시작 앞]. 이름 · 경계 통신은 원 바로 위 띠 머리에
      const used = (S.laneEdges.get(L.id) || []).flatMap((e) => [e.source, e.target]).map((id) => S.stageIx.get(S.fById.get(id).stage));
      const rf = used.length ? Math.min(...used) : 0, rl = used.length ? Math.max(...used) : N - 1;
      const segs = [];
      (L.bands || []).forEach((b, i) => {
        const s0 = Math.max(S.stageIx.get(b.stage), rf);
        const next = (L.bands || [])[i + 1];
        const e0 = Math.min(next ? S.stageIx.get(next.stage) - 1 : N - 1, rl);
        if (s0 <= e0) segs.push({ b, s: s0, e: e0, x0: xOf(s0) - (s0 ? 1 : 0), x1: xOf(e0) + wOf(e0) + (e0 < N - 1 ? 1 : 0), first: segs.length === 0, k: segs.length });
      });
      const exitT = (L.exit || []).length ? t('끝 → {0}', L.exit.map((x) => x.link).join(' · ')) : '';
      let BH = 0;
      for (const sg of segs) {
        const w = sg.x1 - sg.x0 - 8;
        sg.linkL = !sg.first && sg.b.link ? breakLines(sg.b.link + ' →', w, 10) : [];
        sg.nameL = breakLines(sg.b.label, w, 10.5, 600);
        sg.exitL = sg === segs[segs.length - 1] && exitT ? breakLines(exitT, w, 10) : [];
        BH = Math.max(BH, (sg.linkL.length + sg.nameL.length + sg.exitL.length) * 12.5 + 9);
      }
      const row = seatRow(Rw, y + TH + BH);
      rows.push({ L, Rw, top: y, TH, row, segs, BH, descL, titleW });
      y += TH + BH + row.H + gapV;
    }
    const rowsBottom = y - gapV;
    // 갈래들이 조금 넘칠 때만 갈래 사이를 좁혀 한 화면에 넣는다
    const over = rowsBottom + 4 - VHL, gaps = rows.length - 1;
    if (gapV === ROWGAP && gaps > 0 && over > 0 && over <= 16 * gaps) return build(up, air, ROWGAP - Math.ceil(over / gaps));
    // 흐름 밖(다음 단계로 넘기는 선이 없는 원): 맨 아래 한 줄 — 까닭은 누르면 옆 칸
    const hasAlone = F.nodes.some((n) => n.alone != null);
    // 두 줄로 가른다: 따로 도는 것(빌드 · 배포처럼 주고받는 부름이 없음) / 바탕(모두가 쓰는 코드 — 부름을 흐름에서 뺌)
    const aloneRows = [];
    if (hasAlone) {
      let at = rowsBottom + ROWGAP + 6;
      const order0 = new Map(F.nodes.map((n, i) => [n.id, i]));
      for (const [kind, text] of [['apart', t('흐름 밖 · 이어진 선 없음')], ['base', t('흐름 밖 · 여러 단계가 함께 쓰는 바탕')]]) {
        const ns = F.nodes.filter((n) => n.alone != null && !!n.base === (kind === 'base'))
          .sort((p, q) => S.stageIx.get(p.stage) - S.stageIx.get(q.stage) || order0.get(p.id) - order0.get(q.id));
        if (!ns.length) continue;
        const r = RNODE, x0 = xOf(0) + 12 + r, lineH = LH + 12;
        let x = x0, yy = at + 18 + 14 + lineH / 2;
        for (const n of ns) {
          const lines = [[n.label, n.files === 1 ? '' : ' (' + (n.files || 0) + ')']], w = 2 * r + 7 + textW(lines[0][0] + lines[0][1], fs);
          if (x > x0 && x - r + w > sx1 - 12) { x = x0; yy += lineH; }
          const id = inst(ALONE, n.id);
          S.geo.set(id, { type: 'node', id, node: n.id, lane: ALONE, col: 0, x, y: yy, r, lines, alone: kind, right: true, pills: null, tests: null });
          x += w + 30;
        }
        aloneRows.push({ top: at, text });
        at = yy + lineH / 2 + 12;
      }
      y = at - 4;
    }
    const contentBottom = y;

    // 실행 자리: 데이터가 흐르는 차례(layers.json places.boxes 차례)로 위 → 아래 한 줄기.
    // 이웃 상자 사이 통신은 가운데 아래 화살표 + 통신 글, 사이 상자를 건너는 통신은 왼쪽 옆길.
    // 화살표는 데이터가 가는 쪽이다(요청 방향과 다를 수 있다). 두 상자가 서로 보내면 선 하나에 촉 둘
    // 옆길마다 상자에 닿는 높이가 따로다: 위에서 내려와 닿는 것은 위쪽에 안쪽 길부터, 아래로 떠나는 것은 아래쪽에 바깥 길부터
    const PORT = 9, ends = (i) => ({ into: sideHops.filter((h) => h.b === i).sort((p, q) => p.rail - q.rail), from: sideHops.filter((h) => h.a === i).sort((p, q) => p.rail - q.rail) });
    // 옆길의 글은 옆길이 지나는 틈 하나에. 제 길이 상자에 가장 가깝고 이웃 통신도 다른 글도 없는 틈이면 글만 적고, 그런 틈이 없으면 어느 상자의 것인지 화살촉과 이름을 붙인다
    const bare = (h, i) => !nextHop.has(i) && !sideHops.some((o) => o.at === i && o !== h) && !sideHops.some((o) => passes(o, i) && o.rail < h.rail);
    for (const h of sideHops) {
      const gaps = Array.from({ length: h.b - h.a }, (_, k) => h.b - 1 - k), worth = (i) => (bare(h, i) ? 0 : sideHops.some((o) => o.at === i) ? 3 : nextHop.has(i) ? 2 : 1);
      h.at = gaps.reduce((best, i) => (worth(i) < worth(best) ? i : best));
    }
    // 글 뒤에 붙이는 상자: 아래 상자. 아래가 같은 옆길이 또 있으면 위 상자, 둘 다 다른 것과 겹치면 둘 다
    for (const h of sideHops) {
      const lo = sideHops.some((o) => o !== h && o.b === h.b), hi = sideHops.some((o) => o !== h && o.a === h.a), A = nameOf(boxOrder[h.a]), B = nameOf(boxOrder[h.b]);
      h.tag = bare(h, h.at) ? null : lo && hi ? { down: ': ' + A + ' → ' + B, up: ': ' + B + ' → ' + A } : lo ? { down: ' ← ' + A, up: ' → ' + A } : { down: ' → ' + B, up: ' ← ' + B };
    }
    const arrowW = textW('↓ ', 10, 400, MONO);
    const saidOf = (h, w) => ['down', 'up'].flatMap((k) => h[k].flatMap((text) => {
      const arrow = (h.down.length && h.up.length) || h.tag ? (k === 'down' ? '↓ ' : '↑ ') : '', dx = arrow ? arrowW : 0;
      return wholeLines(text + (h.tag ? h.tag[k] : ''), w - dx, 10, MONO).map((ln, j) => (j ? { t: ln, dx } : { t: arrow + ln, dx: 0 })); // 둘째 줄부터는 화살촉만큼 들여 쓴다
    }));
    const tips = (h) => ({ 'marker-end': h.down.length ? 'url(#tipn)' : null, 'marker-start': h.up.length ? 'url(#tipn)' : null });
    let by = areaTop;
    const bw = pw - SG, hopL = [], sideL = [];
    boxOrder.forEach((id, i) => {
      const b = S.boxById.get(id);
      const lines = breakLines(b.label, bw - 12, 11.5, 600);
      const { into, from } = ends(i), h = Math.max(8 + lines.length * 14 + 14, into.length || from.length ? 16 + PORT * (into.length + from.length - 1) : 0);
      into.forEach((x, k) => { x.y1 = by + 9 + PORT * k; });
      from.forEach((x, k) => { x.y0 = by + h - 7 - PORT * k; });
      S.geo.set(id, { type: 'box', id, x: px + SG, y: by + h / 2, w: bw, h, lines, linkL: [], top: by });
      by += h;
      if (i === boxOrder.length - 1) return;
      // 틈 안 글: 옆길 통신 글(옆길 바로 곁) 다음 이웃 통신 글(화살표 오른쪽) — 겹치지 않게 쌓는다
      const hp = nextHop.get(i), lab = hp ? saidOf(hp, bw - 20) : [], free = !hp, sides = sideHops.filter((x) => x.at === i).map((x) => ({ hop: x, lab: saidOf(x, x.tag ? (free ? bw : bw - 20) : bw - 7) }));
      const sh = sides.reduce((sum, x) => sum + x.lab.length * 12, 0), gh = Math.max(hp ? 22 : 10, sh + lab.length * 12 + 8);
      let sy = by + 4 + 8.5;
      for (const x of sides) { sideL.push(Object.assign(x, { x: px + SG + (x.hop.tag ? (free ? 0 : 22) : 7), ly: sy })); sy += x.lab.length * 12; }
      if (hp) hopL.push({ x: px + SG + 16, y1: by, y2: by + gh, lab, tips: tips(hp), ly: sh ? sy : by + gh / 2 - (lab.length - 1) * 6 + 3.5 });
      by += gh;
    });
    // 결과 상자: 앞 실행 자리 상자 높이에 맞추고 겹치면 민다
    const outL = outs.map((o) => breakLines(o.label, outW - 12, 11.5));
    const outH = outL.map((ls) => (ls.length - 1) * 14 + F10.asc + F10.desc + 14);
    const og = outs.map((o, j) => ({ o, j, want: S.geo.has(o.after) && !S.geo.get(o.after).strip ? S.geo.get(o.after).y : areaTop, h: outH[j] }));
    og.sort((a, b) => a.want - b.want || a.j - b.j);
    let oy = areaTop - 12;
    for (const it of og) { it.y = Math.max(it.want - it.h / 2, oy + 10); oy = it.y + it.h; }
    for (const it of og) S.geo.set(it.o.id, { type: 'out', id: it.o.id, x: ox, y: it.y + it.h / 2, w: outW, h: it.h, lines: outL[it.j] });
    const sideBottom = Math.max(by, oy);

    // 그림이 칸 높이를 한참 못 채우면 그만큼(1.45배까지) 키워 다시 놓는다 — 빈 칸 위에 작은 그림이 떠 있지 않게
    const need = Math.max(contentBottom, sideBottom) + LOOPH + pad + 4;
    if (!up && !air && W === BW) { const k = Math.min(1.3, (VH - 6) / need); if (k > 1.08) return build(k); }
    if (!air && VHL - need > 60 && zoom >= 1) {
      const gaps = rows.reduce((s, R) => s + new Set([...S.geo.values()].filter((g) => g.type === 'node' && g.lane === R.L.id).map((g) => Math.round(g.y))).size, 0) - rows.length;
      const more = Math.min(40, (VHL - need) * 0.6 / Math.max(1, gaps));
      if (more > 4) return build(up, more);
    }
    const H = Math.ceil(Math.max(need, VHL));
    svg.setAttribute('viewBox', '0 0 ' + W + ' ' + H);
    svg.style.height = (H * zoom).toFixed(1) + 'px';

    // ── 그리기 ──
    const defs = el('svg:defs', null,
      el('svg:marker', { id: 'tipn', viewBox: '0 0 8 8', refX: 7, refY: 4, markerWidth: 6, markerHeight: 6, markerUnits: 'userSpaceOnUse', orient: 'auto-start-reverse' },
        el('svg:path', { d: 'M0,0 8,4 0,8Z', class: 'tipn' })),
      el('svg:marker', { id: 'tipa', viewBox: '0 0 8 8', refX: 7, refY: 4, markerWidth: 8, markerHeight: 8, markerUnits: 'userSpaceOnUse', orient: 'auto' },
        el('svg:path', { d: 'M0,0 8,4 0,8Z', class: 'tipa' })),
      el('svg:marker', { id: 'tipj', viewBox: '0 0 8 8', refX: 7, refY: 4, markerWidth: 6, markerHeight: 6, markerUnits: 'userSpaceOnUse', orient: 'auto' },
        el('svg:path', { d: 'M0,0 8,4 0,8Z', class: 'tipj' })),
      el('svg:marker', { id: 'tipc', viewBox: '0 0 8 8', refX: 7, refY: 4, markerWidth: 7, markerHeight: 7, markerUnits: 'userSpaceOnUse', orient: 'auto-start-reverse' },
        el('svg:path', { d: 'M0,0 8,4 0,8Z', class: 'tipa' })));
    const colH = (hasAlone ? rowsBottom + gapV / 2 : contentBottom) - y0; // 흐름 밖 목록은 단계 칸에 매이지 않는다
    const key = (fn) => (ev) => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); fn(); } };

    // 단계 칸 바탕 · 머리(번호 · 이름)
    stages.forEach((st, i) => {
      const x0 = xOf(i);
      gBg.append(el('svg:rect', { x: x0, y: y0, width: wOf(i), height: colH, fill: fills[i] }));
      const open = () => go({ type: 'stage', id: st.id });
      const hg = el('svg:g', { class: 'shead', 'data-stage': st.id, tabindex: 0, role: 'button', 'aria-label': t('단계 {0} {1}', i + 1, st.label), onclick: open, onkeydown: key(open) });
      hg.append(el('svg:rect', { class: 'hit', x: x0, y: y0, width: wOf(i), height: headH }));
      hg.append(el('svg:text', { class: 'lr', x: x0 + headPad, y: y0 + 19, text: pad2(i + 1) }));
      heads[i].forEach((d, j) => hg.append(el('svg:text', { class: 'lh', x: x0 + headPad, y: y0 + 39 + j * 17, style: headPx < 13.5 ? 'font-size:' + f1(headPx) + 'px' : null, text: d })));
      gHead.append(hg);
      coll.push({ x: x0, y: y0, w: wOf(i), h: headH });
    });
    // 묶음 괄호(맨 위)
    const bracket = (a, b, label) => {
      const mid = (a + b) / 2, yb = pad + 9, tw = textW(label, 12, 600);
      const gg = el('svg:g', { class: 'group' });
      if (b - a > tw + 30) gg.append(el('svg:path', { d: 'M' + a + ',' + (yb + 7) + ' V' + yb + ' H' + (mid - tw / 2 - 7) + ' M' + (mid + tw / 2 + 7) + ',' + yb + ' H' + b + ' V' + (yb + 7) }));
      gg.append(el('svg:text', { x: mid, y: yb + 4, 'text-anchor': 'middle', text: label }));
      gTop.append(gg);
    };
    if (pw || outs.length) bracket(xOf(0) + 3, sx1 - 3, t('코드 단계'));
    if (pw) bracket(px, px + pw, t('실행 자리'));
    if (outs.length) bracket(ox, ox + outW, t('결과'));

    // 갈래 줄: 이름 · 설명, 띠(어디서 도는가 — 한 줄 안에서 번갈아 옅은 밝기, 경계는 점선) · 띠 머리(경계의 통신 → 띠 이름)
    rows.forEach((R, ri) => {
      const L = R.L, top = R.top, bTop = top + R.TH, cTop = bTop + R.BH, cBot = cTop + R.row.H;
      const rg = el('svg:g', { class: 'lanerow', 'data-lane': L.id });
      rg.append(el('svg:path', { class: 'rowsep', d: 'M' + (xOf(0)) + ',' + (top - gapV / 2) + 'H' + sx1 }));
      R.segs.forEach((sg) => {
        const open = () => go({ type: 'box', id: sg.b.box });
        const bg = el('svg:g', { class: 'band' + (sg.k % 2 ? ' odd' : ''), 'data-box': sg.b.box, onclick: open });
        bg.append(el('svg:rect', { class: 'bfill', x: sg.x0, y: bTop, width: sg.x1 - sg.x0, height: cBot - bTop }));
        if (!sg.first) bg.append(el('svg:path', { class: 'bedge', d: 'M' + sg.x0 + ',' + bTop + 'V' + cBot }));
        gBand.append(bg);
        let ly = bTop + 5 + F10.asc;
        const tg = el('svg:g', { class: 'btext', 'data-box': sg.b.box, onclick: open });
        for (const ln of sg.linkL) { tg.append(el('svg:text', { class: 'blink', x: sg.x0 + 4, y: ly, text: ln })); ly += 12.5; }
        for (const ln of sg.nameL) { tg.append(el('svg:text', { class: 'bname', x: sg.x0 + 4, y: ly, text: ln })); ly += 12.5; }
        for (const ln of sg.exitL) { tg.append(el('svg:text', { class: 'blink', x: sg.x0 + 4, y: ly, text: ln })); ly += 12.5; }
        gRowT.append(tg);
        coll.push({ x: sg.x0, y: bTop, w: sg.x1 - sg.x0, h: R.BH });
      });
      const open = () => go({ type: 'lane', id: L.id });
      const tg = el('svg:g', { class: 'ltitle', 'data-lane': L.id, tabindex: 0, role: 'button',
        'aria-label': t('갈래 {0}', L.label), onclick: open, onkeydown: key(open) });
      const cap = el('svg:text', { x: xOf(0) + 12, y: top + 19 });
      cap.append(el('svg:tspan', { class: 'ln', text: L.label }));
      if (!R.descL.length) cap.append(el('svg:tspan', { class: 'ld', dx: 10, text: L.desc }));
      tg.append(cap);
      R.descL.forEach((d, j) => tg.append(el('svg:text', { class: 'ld', x: xOf(0) + 12, y: top + 19 + 14 * (j + 1), text: d })));
      tg.append(el('svg:rect', { class: 'hit', x: xOf(0), y: top, width: stageW, height: R.TH }));
      gRowT.append(tg);
      coll.push({ x: xOf(0), y: top, w: stageW, h: R.TH });
      gBg.append(rg);
      void ri;
    });
    for (const { top, text } of aloneRows) {
      gRowT.append(el('svg:text', { class: 'ah', x: xOf(0) + 12, y: top + 14, text }));
    }

    // 통과(그 단계를 쓰지 않고 곧게 지나는 자리): 짧은 이름표만, 까닭은 누르면 옆 칸
    for (const [id, g] of S.geo) {
      if (g.type !== 'slot') continue;
      const open = () => go({ type: 'slot', id });
      const sg = el('svg:g', { class: 'slot', 'data-id': id, 'data-lane': g.lane, tabindex: 0, role: 'button', 'aria-label': t('통과 {0}##stage', (stageOf(g.slot.stage) || {}).label), onclick: open, onkeydown: key(open) });
      sg.append(el('svg:rect', { class: 'band', x: g.x0, y: g.y0, width: g.x1 - g.x0, height: g.y1 - g.y0 }));
      sg.append(el('svg:text', { class: 'sh', x: g.cx, y: g.y0 - 3, 'text-anchor': 'middle', text: t('통과') }));
      gSlot.append(sg);
      coll.push({ x: g.x0, y: g.y0 - 13, w: g.x1 - g.x0, h: g.y1 - g.y0 + 13 });
    }

    // 흐름 선(갈래마다)
    gEdge.classList.add('flat');
    const mixed = told();
    // 단계를 건너뛰는 선은 건너뛰는 토막만 점선. 겹친 선끼리 점선 자리가 어긋나면 실선처럼 보이므로 화면 가로 좌표에 맞춰 선마다 틈을 놓는다
    const passDash = (ch, prims) => {
      const [x0, x1, T] = ch.flat, P = PASS_DASH + PASS_GAP;
      const len = (m) => {
        if (m.t === 'L') return Math.hypot(m.p[1][0] - m.p[0][0], m.p[1][1] - m.p[0][1]);
        const [p0, p1, p2, p3] = m.p;
        let L = 0, q = p0;
        for (let i = 1; i <= 48; i++) {
          const u = i / 48, v = 1 - u, r = [0, 1].map((k) => v * v * v * p0[k] + 3 * v * v * u * p1[k] + 3 * v * u * u * p2[k] + u * u * u * p3[k]);
          L += Math.hypot(r[0] - q[0], r[1] - q[1]); q = r;
        }
        return L;
      };
      let head = 0; // 원에서 건너뛰는 토막이 시작되는 자리까지의 길이
      for (const m of prims) {
        const s0 = m.p[0], e0 = m.p[m.p.length - 1];
        if (m.t === 'L' && Math.abs(s0[1] - T) < 1 && Math.abs(e0[1] - T) < 1 && s0[0] <= x0 + 0.5 && e0[0] > x0) { head += x0 - s0[0]; break; }
        head += len(m);
      }
      let x = Math.ceil((x0 - PASS_DASH) / P) * P + PASS_DASH;
      const arr = [head + x - x0];
      for (; x + PASS_GAP <= x1; x += P) arr.push(PASS_GAP, PASS_DASH);
      if (arr.length === 1) return null;
      arr[arr.length - 1] = 99999;
      return arr.concat(0).map((v) => v.toFixed(1)).join(' ');
    };
    for (const ch of chainsAll) {
      const prims = ch.prims;
      const e = ch.e;
      const d = primsD(prims), a = ch.ids[0], b = ch.ids[ch.ids.length - 1];
      S.eg.set(ch.key, { key: ch.key, kind: 'flow', lane: ch.lane, source: a, target: b, data: e, prims, d });
      gEdge.append(el('svg:path', { class: 'edge k-flow' + (mixed && !byHand(e, ch.lane) ? ' k-found' : ''), d, 'data-key': ch.key, 'data-a': a, 'data-b': b, 'data-chain': ch.ids.join(' '),
        'data-lane': ch.lane,
        // 겹치는 선이 굵고 밝아지지 않게: 굵기는 하나, 밝기는 선마다가 아니라 묶음(.edges.flat)에 한 번만 준다
        'stroke-width': 1.3,
        'stroke-dasharray': ch.flat ? passDash(ch, prims) : null }));
      gHit.append(el('svg:path', { class: 'ehit', d, 'data-key': ch.key, onclick: () => go({ type: 'edge', key: ch.key }),
        onmouseenter: () => { S.hoverEdge = ch.key; applyFocus(); }, onmouseleave: () => { S.hoverEdge = null; applyFocus(); } }));
    }

    // 단계 안의 차례: 위아래로 붙은 두 원 사이 짧은 세로 화살표. 이름이 사이에 있으면 이름 밖에서 시작한다
    for (const { lane, l, y0 } of innerAll) {
      const e = l.x.e, a = inst(lane, l.a.id), b = inst(lane, l.b.id), key = ekey(lane, l.a.id, l.b.id);
      const top = y0 + l.y0, bottom = y0 + l.y1, down = l.hi === l.a, x = l.hi.x;
      const prims = l.round ? l.prims.map((m) => ({ t: m.t, p: m.p.map((q) => [q[0], q[1] + y0]) })) : [down ? lineP([x, top], [x, bottom]) : lineP([x, bottom], [x, top])], d = primsD(prims);
      const [tx, ty] = l.round ? [l.b.x - RNODE - 1.5, y0 + l.b.y] : [x, down ? bottom : top], back = down ? -4 : 4;
      const tip = l.round ? [[tx - 4, ty - 3.4], [tx, ty], [tx - 4, ty + 3.4]] : [[tx - 3.4, ty + back], [tx, ty], [tx + 3.4, ty + back]];
      S.eg.set(key, { key, kind: 'flow', lane, source: a, target: b, data: e, prims, d });
      gEdge.append(el('svg:path', { class: 'edge k-flow k-inner', d: d + ' M' + tip.map((q) => q.join(',')).join(' L'), 'data-key': key, 'data-a': a, 'data-b': b, 'data-chain': a + ' ' + b, 'data-lane': lane, 'stroke-width': 1.3 }));
      gHit.append(el('svg:path', { class: 'ehit', d, 'data-key': key, onclick: () => go({ type: 'edge', key }),
        onmouseenter: () => { S.hoverEdge = key; applyFocus(); }, onmouseleave: () => { S.hoverEdge = null; applyFocus(); } }));
      if (l.label.length) labelsAll.push({ lane, keys: [key], lines: l.label, x: l.side > 0 ? l.box.x : l.box.x + l.box.w, y: y0 + l.box.y, side: l.side });
    }
    // 글 바탕: 실행 자리 띠 위에서는 띠의 밝기로
    const bgAt = (lane, x) => (rows.some((R) => R.L.id === lane && R.segs.some((sg) => sg.k % 2 && sg.x0 <= x && x < sg.x1)) ? BANDBG : COLBG);
    // 선 이름표
    const EB = fontBox(EFS);
    for (const s of labelsAll) {
      const g = el('svg:g', { class: 'flab', 'data-keys': s.keys.join('\n'), 'data-lane': s.lane, style: '--colbg: ' + bgAt(s.lane, s.x) });
      const ws = s.lines.map((line) => textW(line, EFS)), LEAD = EFS + 2, base = (j) => s.y + EB.asc + j * LEAD + 0.5;
      const mask = (w, top, height) => g.append(el('svg:rect', { x: f1(s.side > 0 ? s.x : s.side ? s.x - w : s.x - w / 2), y: f1(top), width: f1(w), height: f1(height) }));
      ws.forEach((w, j) => {
        mask(w, base(j) - 7, 8); // 낱말 사이로 선이 비치지 않게
        if (j) mask(Math.max(ws[j - 1], w), base(j - 1), LEAD - 6); // 줄 사이로 지나는 선은 글에 그은 줄로 읽힌다
      });
      s.lines.forEach((line, j) => g.append(el('svg:text', { x: f1(s.x), y: f1(base(j)), 'text-anchor': s.side > 0 ? 'start' : s.side ? 'end' : 'middle', text: line })));
      gSaid.append(g);
    }

    // 원(갈래마다 같은 원 — 여러 갈래에 들면 겹고리)
    for (const [id, g] of S.geo) {
      if (g.type === 'node' && g.lines.length) {
        const w = Math.max(...g.lines.map((ln) => textW(ln[0] + ln[1], fs)));
        g.lb = g.right ? { x: g.x + g.r + 7, y: g.y - LH / 2, w, h: LH } : g.side ? { x: g.x - g.r - 5 - w, y: g.y - g.lines.length * LH / 2, w, h: g.lines.length * LH }
          : { x: g.x - w / 2, y: g.up ? g.y - g.r - 3 - (g.lines.length - 1) * LH - FB.asc - FB.desc : g.y + g.r + 3, w, h: (g.lines.length - 1) * LH + FB.asc + FB.desc };
        coll.push({ x: g.x - g.r - 1, y: g.y - g.r - 1, w: 2 * g.r + 2, h: 2 * g.r + 2, k: 4 }, g.lb); // 원은 글보다 덮지 않게
        g.th = g.tests && !g.side ? g.tests.length * TLH + 1 : 0;
        if (g.th) coll.push({ x: g.x - (cw - 8) / 2, y: g.lb.y + g.lb.h, w: cw - 8, h: g.th });
        if (g.pills) coll.push({ x: g.x - g.pills.w / 2, y: g.lb.y + g.lb.h + g.th + 2, w: g.pills.w, h: g.pills.h });
      } else if (g.type === 'node') coll.push({ x: g.x - g.r - 1, y: g.y - g.r - 1, w: 2 * g.r + 2, h: 2 * g.r + 2, k: 4 });
      if (g.type === 'node') gNode.append(nodeEl(dn(g.node), g, fs, LH, FB, g.alone ? fills[g.col] : bgAt(g.lane, g.x)));
      void id;
    }

    // 실행 자리 상자(이름은 띠와 같은 이름으로 시작) · 나가는 통신 줄
    for (const id of boxOrder) {
      const b = S.boxById.get(id), g = S.geo.get(id), n = runsOn(id);
      const open = () => go({ type: 'box', id });
      const bg = el('svg:g', { class: 'pbox', 'data-id': id, tabindex: 0, role: 'button', 'aria-label': t('실행 자리 {0}', b.label), onclick: open, onkeydown: key(open),
        onmouseenter: () => { S.hover = id; applyFocus(); }, onmouseleave: () => { S.hover = null; applyFocus(); } });
      bg.append(el('svg:rect', { class: 'bx', x: g.x, y: g.top, width: g.w, height: g.h, rx: 2 }));
      g.lines.forEach((ln, j) => bg.append(el('svg:text', { class: 'bl', x: g.x + 6, y: g.top + 6 + 12 + j * 14, text: ln })));
      bg.append(el('svg:text', { class: 'bc', x: g.x + 6, y: g.top + g.h - 5, text: n ? t('원 {0}곳', n) : '' }));
      g.linkL.forEach((ln, j) => bg.append(el('svg:text', { class: 'bk', x: g.x + 2, y: g.top + g.h + 11 + j * 12.5, text: ln })));
      gBox.append(bg);
    }
    // 자리 사이 통신: 이웃은 가운데 아래 화살표 + 글(화살표 오른쪽), 건너뛰는 통신은 왼쪽 옆길(앞 상자 왼쪽 → 아래 → 뒤 상자 왼쪽)
    const saidAt = (lab, x, y) => lab.forEach((ln, j) => gBox.append(el('svg:text', { class: 'hopl', x: f1(x + ln.dx), y: f1(y + j * 12), text: ln.t })));
    for (const hp of hopL) {
      gBox.append(el('svg:path', Object.assign({ class: 'edge k-link hop', d: 'M' + hp.x + ',' + (hp.y1 + 1.5) + ' V' + (hp.y2 - 1.5) }, hp.tips)));
      saidAt(hp.lab, hp.x + 6, hp.ly);
    }
    for (const h of sideHops) {
      const x = px + SG - 1.5, lx = px + 3 + 6 * (rails - 1 - h.rail);
      gBox.append(el('svg:path', Object.assign({ class: 'edge k-link hop', d: 'M' + x + ',' + h.y0 + ' H' + lx + ' V' + h.y1 + ' H' + x }, tips(h))));
    }
    for (const sl of sideL) {
      saidAt(sl.lab, sl.x, sl.ly);
      if (sl.hop.tag) continue;
      // 제 길에 점을 찍고 글까지 짧게 잇는다 — 그냥 두면 위아래 두 상자 사이의 통신으로 읽힌다
      const rx = px + 3 + 6 * (rails - 1 - sl.hop.rail), ry = f1(sl.ly - 3.5);
      gBox.append(el('svg:path', { class: 'edge k-link hop', d: 'M' + rx + ',' + ry + ' H' + (sl.x - 3) }), el('svg:circle', { class: 'hopdot', cx: rx, cy: ry, r: 1.9 }));
    }
    // 결과 상자 · 앞 상자 → 결과 선
    outs.forEach((o) => {
      const g = S.geo.get(o.id);
      const open = () => go({ type: 'out', id: o.id });
      const og2 = el('svg:g', { class: 'outbox', 'data-id': o.id, tabindex: 0, role: 'button', 'aria-label': t('결과 {0}', o.label), onclick: open, onkeydown: key(open) });
      og2.append(el('svg:rect', { x: g.x, y: g.y - g.h / 2, width: g.w, height: g.h, rx: 2 }));
      g.lines.forEach((ln, j) => og2.append(el('svg:text', { x: g.x + g.w / 2, y: g.y - g.h / 2 + 7 + F10.asc + j * 14, 'text-anchor': 'middle', text: ln })));
      gOut.append(og2);
      const a = S.geo.get(o.after);
      if (!a || a.strip) return; // 띠 안 상자에서는 결과 칸으로 선을 긋지 않는다
      const prims = [cub([a.x + a.w, a.y], [g.x, g.y])], k = 'o:' + o.after + '>' + o.id, d = primsD(prims);
      S.eg.set(k, { key: k, kind: 'out', source: o.after, target: o.id, data: { source: o.after, target: o.id, label: o.label, kind: 'out', evidence: [] }, prims, d });
      gOutL.append(el('svg:path', { class: 'edge k-out', d, 'data-key': k, 'data-a': o.after, 'data-b': o.id, 'marker-end': 'url(#tipn)' }));
    });

    // 되돌이 화살표: 결과에서 아래로 내려가 첫 단계로 돌아온다(고침 → 시험 → 다시 고침)
    let loopG = null;
    if (S.map.loop) {
      const yA = Math.max(contentBottom, sideBottom) + 6, yL = yA + 22, rr = 9;
      const lastOut = outs.length ? Math.max(...outs.map((o) => S.geo.get(o.id).y + S.geo.get(o.id).h / 2)) : yA;
      const xs = outs.length ? ox + outW / 2 : sx1 - wOf(N - 1) / 2, xe = xOf(0) + wOf(0) / 2;
      const d = 'M' + xs + ',' + (lastOut + 4) + ' V' + (yL - rr) + ' Q' + xs + ',' + yL + ' ' + (xs - rr) + ',' + yL +
        ' H' + (xe + rr) + ' Q' + xe + ',' + yL + ' ' + xe + ',' + (yL - rr) + ' V' + (yA + 1);
      loopG = el('svg:g', { class: 'loop', id: 'loop', role: 'img' });
      loopG.append(el('svg:path', { d, 'marker-end': 'url(#tipn)' }));
      loopG.append(el('svg:rect', { class: 'lbg', x: 0, y: yL - 9, width: 0, height: 18 }));
      loopG.append(el('svg:text', { x: (xs + xe) / 2, y: yL + 4, 'text-anchor': 'middle' }));
    }

    const gCon = el('svg:g', { class: 'conlines', id: 'conlines' }), gBr = el('svg:g', { class: 'branchmarks', id: 'branchmarks' });
    S.conSig = ''; S.branchSig = '';
    svg.append(defs, gBg, gBand, gTop, gHead, gRowT, gSlot, gEdge, gSaid, gOutL, gLit, gWorkL, gWork, gHit, gNode, gBr, gCon, gWorkB, gBox, gOut, gPart, gBadge, gLab, gWorkT);
    if (loopG) svg.append(loopG);
    S.built = true;
    S.layout = { cw, fs, LH, FB, F10, W, H, coll, heads: new Map(stages.map((st, i) => [st.id, { x: xOf(i), y: y0, w: wOf(i) }])) };
    paintRun(latestRun());
  }

  function nodeEl(n, g, fs, LH, FB, fill) {
    const open = () => go({ type: 'node', id: n.id, inst: g.id });
    const shared = (n.lanes || []).length > 1;
    const aria = t('{0}, 파일 {1}개', n.label, n.files || 0) + (g.alone ? t(', 흐름 선 없음') : shared ? t(', 갈래 {0}곳 공통', n.lanes.length) : '') +
        (g.pills ? t(', 도는 자리 {0}', g.pills.labels.join(' · ')) : '') + (g.tests ? ', ' + g.tests.filter((x) => x.k === 't').map((x) => x.text).join(' ') : '');
    const tinfo = g.tests ? S.testOf.get(n.id) : null;
    const ng = el('svg:g', {
      class: 'node' + (g.alone ? ' is-alone' : '') + (shared ? ' is-shared' : ''),
      'data-id': g.id, 'data-node': n.id, 'data-lane': g.lane,
      'data-tests': tinfo && tinfo.count ? tinfo.count : null,
      tabindex: 0, role: 'button', style: '--colbg: ' + fill,
      'aria-label': aria,
      onclick: open,
      onkeydown: (ev) => { if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); open(); } },
      onmouseenter: () => { S.hover = g.id; applyFocus(); },
      onmouseleave: () => { S.hover = null; applyFocus(); },
    });
    ng.append(el('svg:circle', { class: 'hit', cx: g.x, cy: g.y, r: g.r + 5 }));
    ng.append(el('svg:circle', { class: 'sel', cx: g.x, cy: g.y, r: g.r + 4.5 }));
    ng.append(el('svg:circle', { class: 'mring', cx: g.x, cy: g.y, r: g.r + 3.2 }));
    if (tinfo && tinfo.count) ng.append(el('svg:circle', { class: 'tring', cx: g.x, cy: g.y, r: g.r + 2.5 })); // 시험이 돌면 깜빡
    ng.append(el('svg:circle', { class: 'dot', cx: g.x, cy: g.y, r: g.r }));
    if (shared) ng.append(el('svg:circle', { class: 'twin', cx: g.x, cy: g.y, r: 2.4 })); // 공통: 안쪽 점(바깥 크기는 모든 원이 같다)
    if (g.lines.length) ng.append(labelEl(g, fs, LH, FB));
    if (g.tests && g.lb && g.th) { // 시험 줄: 이름 바로 아래 작게
      const tg = el('svg:g', { class: 'tests' });
      let ty = g.lb.y + g.lb.h + 1 + TFS * 0.95;
      for (const tc of g.tests) {
        const tx = el('svg:text', { class: tc.k === 'r' ? 'trun none' : 'tcnt', x: g.x, y: f1(ty), 'text-anchor': 'middle', 'data-tnode': tc.k === 'r' ? n.id : null });
        if (tc.k === 'r') tx.append(el('svg:tspan', { class: 'tp', text: '' }), el('svg:tspan', { class: 'tf', text: '' }));
        else tx.textContent = tc.text;
        tg.append(tx);
        ty += TLH;
      }
      ng.append(tg);
    }
    if (g.pills && g.lb) { // 도는 자리 알약(두 곳 이상): 이름 아래 가운데
      let py = g.lb.y + g.lb.h + (g.th || 0) + 2;
      const pg = el('svg:g', { class: 'pills' });
      g.pills.rows.forEach((row, j) => {
        let px = g.x - g.pills.ws[j] / 2;
        for (const it of row) {
          pg.append(el('svg:rect', { x: f1(px), y: f1(py), width: f1(it.w), height: 11, rx: 5.5 }));
          pg.append(el('svg:text', { x: f1(px + it.w / 2), y: f1(py + 8.4), 'text-anchor': 'middle', text: it.t }));
          px += it.w + 3;
        }
        py += 12;
      });
      ng.append(pg);
    }
    return ng;
  }
  function labelEl(g, fs, LH, FB) {
    const frag = el('svg:g', { class: 'lab' });
    // 이름: 원 아래 가운데(보통) · 원 위 가운데 · 원 왼쪽 오른 맞춤(원이 많은 첫 칸)
    const tx = g.right ? g.x + g.r + 7 : g.side ? g.x - g.r - 5 : g.x;
    const baseline = g.side || g.right ? g.y - g.lines.length * LH / 2 + (LH + FB.asc - FB.desc) / 2
      : g.up ? g.y - g.r - 3 - FB.desc - (g.lines.length - 1) * LH : g.y + g.r + 3 + FB.asc;
    g.lines.forEach((ln, j) => { // 줄마다 글자 너비만큼만 — 짧은 줄 옆을 지나는 선까지 가리지 않는다
      const lw = textW(ln[0] + ln[1], fs), bx = g.right ? tx : g.side ? tx - lw : g.x - lw / 2;
      frag.append(el('svg:rect', { class: 'nlbg', x: f1(bx - 2), y: f1(baseline - FB.asc + j * LH), width: f1(lw + 4), height: f1(FB.asc + FB.desc + (j ? 0 : 1)) }));
    });
    const txt = el('svg:text', { class: 'nl', x: tx, y: baseline, 'text-anchor': g.right ? 'start' : g.side ? 'end' : 'middle', style: 'font-size:' + fs + 'px' });
    g.lines.forEach((ln, j) => {
      const sp = el('svg:tspan', { x: tx, dy: j ? LH : null });
      if (ln[0]) sp.append(el('svg:tspan', { class: 'nm', text: ln[0] }));
      if (ln[1]) sp.append(el('svg:tspan', { class: 'cnt', text: ln[1] }));
      txt.append(sp);
    });
    frag.append(txt);
    return frag;
  }

  // ── 길 그리기(사건마다): 지나온 선 · 지금 구간의 흐르는 빛 · 단계 번호 · 건너뜀 곡선 ──────────
  // 걸음 그림: 흐름 선 하나로 바로 이어지면 그 선, 아니면 흐름 선을 따라 가장 짧은 길(s.via = 지나는 선 열쇠들), 그것도 없을 때만 건너뜀 곡선
  function stepPrims(s) {
    if (s.key) {
      const eg = S.eg.get(s.key);
      return eg ? (s.rev ? revPrims(eg.prims) : eg.prims) : null;
    }
    const fp = flowPath(instNode(s.a), instNode(s.b));
    s.via = fp ? fp.keys : null;
    if (fp && fp.keys.length) return fp.keys.flatMap((k) => S.eg.get(k).prims);
    return jumpPrims(s.a, s.b);
  }
  // 지도 선으로 바로 이어지지 않는 두 원: 둘러 가지 않고 두 원 사이 곡선 하나(가운데가 옆으로 부푼 활 — 흐름 선과 겹치지 않게)
  function jumpPrims(a, b) {
    const p = geoOf(a), q = geoOf(b);
    if (!p || !q) return null;
    const dx = q.x - p.x, dy = q.y - p.y, len = Math.hypot(dx, dy) || 1;
    const bulge = clamp(len * 0.22, 22, 90), nx = -dy / len, ny = dx / len;
    const anchor = (g, dirX, dirY, padOut) => {
      if (!g.card) return [g.x + dirX * (g.r + padOut), g.y + dirY * (g.r + padOut)];
      if (Math.abs(dirX) >= Math.abs(dirY)) return [(dirX >= 0 ? g.bx + g.bw : g.bx) + (padOut ? dirX * padOut : 0), g.y];
      return [g.x, (dirY >= 0 ? g.by + g.bh : g.by) + (padOut ? dirY * padOut : 0)];
    };
    const s = anchor(p, dx / len, dy / len, 0), e = anchor(q, -dx / len, -dy / len, 2);
    return [{ t: 'C', p: [s, [s[0] + dx * 0.25 + nx * bulge, s[1] + dy * 0.25 + ny * bulge], [e[0] - dx * 0.25 + nx * bulge, e[1] - dy * 0.25 + ny * bulge], e] }];
  }

  // 같은 원의 두 갈래 자리(줄 바꿈): 칸 오른쪽 가로 부푼 옅은 점선 — 번호 없음
  function twinPrims(a, b) {
    const p = geoOf(a), q = geoOf(b);
    if (!p || !q) return null;
    const xe = Math.max(p.x, q.x) + Math.max(p.r, q.r) + clamp(Math.abs(q.y - p.y) * 0.08, 10, 26);
    return [{ t: 'C', p: [[p.x + p.r, p.y], [xe, p.y], [xe, q.y], [q.x + q.r + 2, q.y]] }];
  }

  function drawTrace() {
    const svg = $('#map'), gLit = $('#lit'), gPart = $('#parts'), gBadge = $('#badges');
    if (!S.built || !gLit) return;
    gLit.replaceChildren();
    gBadge.replaceChildren();
    const T = S.trace, still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const anyShown = T.servers.some(isShown);
    const anyWorking = T.servers.some((sv) => { const st = T.by.get(sv); return !!st && !st.idle; });
    const visited = new Map(), nows = new Map(), ment = new Set(), boxes = new Set(), nowBoxes = new Set();
    let anim = false;
    const partKeys = [], partTasks = [];
    const placed = []; // 단계 번호 · 서버 이름표 · 들름 표시 자리(번호는 이것들을 피한다)
    T.servers.forEach((sv) => {
      if (!isShown(sv)) return;
      for (const w of T.by.get(sv).workers.values()) {
        if (!shownW(sv, w)) continue;
        const faded = w.state !== 'live'; // 끝난 하위 에이전트 · 고른 단계로만 보이는 작업자: 흐리게
        w.visited.forEach((v, id0) => {
          const id = id0, o = visited.get(id);
          visited.set(id, { kind: o && (RANK[o.kind] || 0) > (RANK[v.kind] || 0) ? o.kind : v.kind, faded: o ? o.faded && faded : faded,
            wk: o && o.wk && !faded ? o.wk : w.kind });
        });
        w.mention.forEach((id) => ment.add(id));
        if (w.state === 'live') {
          w.boxes.forEach((b) => boxes.add(b));
          if (w.now) nows.set(w.now, w.kind);
          w.nowBoxes.forEach((b) => nowBoxes.add(b));
        }
      }
    });
    visited.forEach((v, id) => { const q = S.geo.get(id); if (q && RANK[v.kind]) placed.push(q.card ? { x: q.bx + q.bw - 10, y: q.by - 5, w: 14, h: 14 } : { x: q.x + q.r - 1, y: q.y - q.r - 9, w: 14, h: 14 }); });
    if (anyShown) {
    }
    T.servers.forEach((sv) => {
      if (!isShown(sv)) return;
      const st = T.by.get(sv), alt = altServer(sv);
      const focusN = S.step && S.step.server === sv ? S.step.n : null;
      const dimAll = S.step != null;
      const wOf = (s) => st.workers.get(s.wk);
      const steps = st.steps.filter((s) => shownW(sv, wOf(s)));
      const lives = [...st.workers.values()].filter((w) => w.state === 'live');
      const curs = new Set(lives.map((w) => w.steps[w.steps.length - 1]).filter(Boolean)); // 하는 중인 작업자마다 지금 구간
      // 지나온 흐름 선(옅은 호박색) — 같은 선을 자주 지나면 굵게, 끝난 작업자만 지난 선은 흐리게. 지금 구간은 아래에서 따로
      const cnt = new Map(), liveKey = new Set(), keyKind = new Map();
      steps.forEach((s) => { if (s.key) { cnt.set(s.key, (cnt.get(s.key) || 0) + 1); keyKind.set(s.key, wOf(s).kind); if (wOf(s).state === 'live') liveKey.add(s.key); } });
      cnt.forEach((c, k) => {
        const eg = S.eg.get(k);
        if (!eg) return;
        gLit.append(el('svg:path', { class: 'past wk-' + (keyKind.get(k) || 'main') + (alt ? ' alt' : '') + (dimAll ? ' dim' : '') + (liveKey.has(k) ? '' : ' faded'), d: eg.d, 'data-key': k, 'data-server': sv,
          'stroke-width': (1.5 + Math.min(3.2, (c - 1) * 0.8)).toFixed(2) }));
      });
      const byRoute = new Map();
      for (const s of steps) {
        const fd = (wOf(s).state !== 'live' ? ' faded' : '') + ' wk-' + wOf(s).kind;
        if (s.twin) {
          const tp = twinPrims(s.twin, s.a);
          if (tp) gLit.append(el('svg:path', { class: 'twinline' + (alt ? ' alt' : '') + (dimAll && focusN !== s.n ? ' dim' : '') + fd, d: primsD(tp), 'data-step': s.n, 'data-server': sv }));
        }
        const prims = stepPrims(s);
        if (!prims) continue;
        const d = primsD(prims), jump = !s.key && !(s.via && s.via.length);
        const sig = s.key ? s.key : jump ? 'j:' + [s.a, s.b].sort().join('|') : 'v:' + s.via.join(',');
        if (!s.key && !curs.has(s)) gLit.append(el('svg:path', { class: (jump ? 'jump' : 'past pass') + (alt ? ' alt' : '') + (dimAll && focusN !== s.n ? ' dim' : '') + fd, d,
          'marker-end': jump ? 'url(#tipj)' : null, 'data-step': s.n, 'data-server': sv }));
        if (focusN === s.n) gLit.append(el('svg:path', { class: 'focus wk-' + wOf(s).kind + (alt ? ' alt' : ''), d, 'marker-end': 'url(#tipa)', 'data-step': s.n, 'data-server': sv }));
        if (!byRoute.has(sig)) byRoute.set(sig, { d, ns: [], jump });
        byRoute.get(sig).ns.push(s.n);
      }
      // 지금 구간(하는 중인 작업자마다): 흐름 선 · 건너뜀 모두 빛(알갱이 · 짧은 빛 줄기)이 A 에서 B 로, 닿으면 B 원 맥박
      for (const w of lives) {
        const cur = w.steps[w.steps.length - 1];
        const prims = cur ? stepPrims(cur) : null;
        if (prims && !cur.key && cur.via && cur.via.length) { // 지나가기만 한 단계: 흐린 점선, 혜성 없이 닿은 원 맥박만
          gLit.append(el('svg:path', { class: 'cur pass wk-' + w.kind + (alt ? ' alt' : '') + (dimAll && focusN !== cur.n ? ' dim' : ''), d: primsD(prims), 'data-step': cur.n, 'data-server': sv }));
          const q = geoOf(cur.b);
          if (q && !still && !dimAll) { partKeys.push(sv + '|n|' + cur.b); partTasks.push({ kind: 'now', q }); }
        } else if (prims) {
          const d = primsD(prims);
          const p = el('svg:path', { class: 'cur wk-' + w.kind + (cur.key || (cur.via && cur.via.length) ? '' : ' is-jump') + (alt ? ' alt' : '') + (dimAll && focusN !== cur.n ? ' dim' : ''), d, 'data-step': cur.n, 'data-server': sv, 'marker-end': 'url(#tipa)' });
          gLit.append(p);
          if (!(dimAll && focusN !== cur.n)) {
            const c = cur.key ? (cnt.get(cur.key) || 1) : 1;
            partKeys.push(sv + '|f|' + cur.n + '|' + d + '|' + (still ? 1 : 0) + '|' + c + '|' + w.kind);
            partTasks.push({ kind: 'flow', d, p, b: cur.b, c, wk: w.kind });
          }
        } else if (w.now && !still && !dimAll) { // 아직 옮겨 가지 않은 첫 원: 지금 원 맥박
          const q = geoOf(w.now);
          if (q) {
            partKeys.push(sv + '|n|' + w.now);
            partTasks.push({ kind: 'now', q });
          }
        }
      }
      for (const it of byRoute.values()) badge(gBadge, it, alt, focusN, placed);
      // 다른 서버의 지금 원 옆에 서버 이름표(원 왼쪽 위) — 가장 최근에 움직인 하는 중 작업자
      const lastLive = lives.slice().sort((a, b) => b.lastT - a.lastT)[0];
      if (alt && lastLive && lastLive.now && geoOf(lastLive.now)) {
        const q = geoOf(lastLive.now), tw = textW(sv, 10.5, 600) + 8, dx = q.r + tw / 2 + 4, dy = q.r + 9;
        const at = freeSpot([[q.x - dx, q.y - dy], [q.x + dx, q.y - dy], [q.x - dx, q.y + dy], [q.x + dx, q.y + dy], [q.x - dx - 4, q.y], [q.x + dx + 4, q.y],
          [q.x, q.y - dy - 6], [q.x, q.y + dy + 6]], tw, 15, placed);
        const x = at[0] - tw / 2, yy = at[1] - 7.5;
        const tg = el('svg:g', { class: 'stag' });
        tg.append(el('svg:rect', { x: f1(x), y: f1(yy), width: f1(tw), height: 15, rx: 2 }));
        tg.append(el('svg:text', { x: f1(x + tw / 2), y: f1(yy + 11.5), 'text-anchor': 'middle', text: sv }));
        gBadge.append(tg);
        placed.push({ x, y: yy, w: tw, h: 15 });
      }
    });
    const nextPartSig = partKeys.join(';');
    if (nextPartSig !== S.partSig) {
      S.partSig = nextPartSig;
      gPart.replaceChildren();
      for (const pt of partTasks) {
        if (pt.kind === 'flow') {
          const len = pt.p.getTotalLength();
          if (still) {
            for (let at = 26; at < len - 12; at += 64) {
              const a = pt.p.getPointAtLength(at), b = pt.p.getPointAtLength(Math.min(len, at + 1));
              const deg = Math.atan2(b.y - a.y, b.x - a.x) * 180 / Math.PI;
              gPart.append(el('svg:path', { class: 'dir', d: 'M-4.5,-3.8 4.5,0 -4.5,3.8Z', transform: 'translate(' + f1(a.x) + ',' + f1(a.y) + ') rotate(' + f1(deg) + ')' }));
            }
          } else {
            const dur = clamp(len / SPEED, 0.9, 3.2);
            const k = clamp(1 + pt.c, 2, 5); // 자주 오간 길일수록 알갱이가 잦게
            gPart.append(el('svg:path', { class: 'comet wk-' + pt.wk, d: pt.d, pathLength: 1, style: 'animation-duration:' + dur.toFixed(2) + 's' }));
            for (let j = 0; j < k; j++) {
              const b = (j * dur / k).toFixed(3) + 's';
              const c = el('svg:g', { class: 'spark wk-' + pt.wk, opacity: 0 }, el('svg:circle', { class: 'halo', r: 7.5 }), el('svg:circle', { class: 'core', r: 3.1 }));
              c.append(el('svg:animateMotion', { dur: dur.toFixed(3) + 's', begin: b, repeatCount: 'indefinite', path: pt.d }));
              c.append(el('svg:animate', { attributeName: 'opacity', values: '0;1;1;0', keyTimes: '0;0.06;0.9;1', dur: dur.toFixed(3) + 's', begin: b, repeatCount: 'indefinite' }));
              gPart.append(c);
            }
            const q = geoOf(pt.b);
            if (q) gPart.append(q.card
              ? el('svg:rect', { class: 'pulse-rect', x: f1(q.bx), y: f1(q.by), width: f1(q.bw), height: f1(q.bh), rx: 4, style: 'animation-delay:' + dur.toFixed(2) + 's;animation-duration:' + Math.max(0.7, dur / k).toFixed(2) + 's' })
              : el('svg:circle', { class: 'pulse', cx: q.x, cy: q.y, r: q.r, style: 'animation-delay:' + dur.toFixed(2) + 's;animation-duration:' + Math.max(0.7, dur / k).toFixed(2) + 's' }));
            anim = true;
          }
        } else if (pt.kind === 'now') {
          const q = pt.q;
          gPart.append(q.card
            ? el('svg:rect', { class: 'pulse-rect', x: f1(q.bx), y: f1(q.by), width: f1(q.bw), height: f1(q.bh), rx: 4, style: 'animation-duration:1.6s' })
            : el('svg:circle', { class: 'pulse', cx: q.x, cy: q.y, r: q.r, style: 'animation-duration:1.6s' }));
          anim = true;
        }
      }
      if (anim && svg.setCurrentTime) { try { svg.setCurrentTime(0); svg.unpauseAnimations(); } catch (_) { /* 시계 없음 */ } }
    }
    // 원 · 상자 상태
    for (const g of document.querySelectorAll('#map .node')) {
      const id = g.dataset.id, v = visited.get(id);
      g.classList.toggle('is-visited', !!v);
      g.classList.toggle('faded', !!v && v.faded);
      const vk = nows.get(id) || (v && v.wk) || null; // 들른 작업자 갈래 색(지금 원이면 그 작업자) — 클래스는 지금 작업 칠하기가 쓰므로 속성으로
      g.setAttribute('data-vk', vk || '');
      g.classList.toggle('is-now', nows.has(id));
      g.classList.toggle('is-mention', ment.has(g.dataset.node) && !v);
      if (v && RANK[v.kind]) markBadge(gBadge, S.geo.get(id), v.kind);
    }
    for (const g of document.querySelectorAll('#map .pbox')) {
      g.classList.toggle('is-lit', boxes.has(g.dataset.id));
      g.classList.toggle('is-now', nowBoxes.has(g.dataset.id));
    }
    const loop = $('#loop');
    if (loop) {
      const hasLoop = anyShown && T.loop > 0, on = anyWorking && T.loop > 0, label = S.map.loop.label + (hasLoop ? t(' · {0}번 · {1}', T.loop, clock(T.loopAt)) : '');
      loop.classList.toggle('is-on', on);
      loop.setAttribute('aria-label', t('되돌이 {0}', label) + (on ? t(' 켜짐') : t(' 꺼짐')));
      loop.querySelector('path').setAttribute('marker-end', on ? 'url(#tipa)' : 'url(#tipn)');
      const lt = loop.querySelector('text');
      lt.textContent = label;
      const lw = textW(label, 12, on ? 600 : 400), x = Number(lt.getAttribute('x'));
      const r = loop.querySelector('.lbg');
      r.setAttribute('x', f1(x - lw / 2 - 8));
      r.setAttribute('width', f1(lw + 16));
    }
    svg.classList.toggle('stepping', S.step != null);
  }
  function markBadge(gBadge, q, kind) { // 들른 원 오른쪽 위에 가장 센 사건의 모양
    if (!q) return;
    const bx = q.card ? q.bx + q.bw - 3 : q.x + q.r + 6, by = q.card ? q.by + 3 : q.y - q.r - 2;
    gBadge.append(el('svg:circle', { class: 'badge-bg', cx: f1(bx), cy: f1(by), r: 6.5 }));
    const b = shape(kind);
    b.setAttribute('class', 'badge');
    b.setAttribute('transform', 'translate(' + f1(bx - 5) + ',' + f1(by - 5) + ')');
    gBadge.append(b);
  }
  function freeSpot(cands, w, h, placed) {
    const coll = (S.layout && S.layout.coll) || [];
    let best = null, least = Infinity;
    for (const [x, y] of cands) {
      const bb = { x: x - w / 2, y: y - h / 2, w, h };
      let hit = 0;
      for (const c of coll) hit += (c.k || 1) * overlap(bb, c);
      for (const c of placed) hit += 4 * overlap(bb, c);
      if (hit < least) { least = hit; best = [x, y]; }
      if (!hit) break;
    }
    return best;
  }
  function badge(g, it, alt, focusN, placed) {
    const ns = it.ns, txt = ns.length > 3 ? ns[0] + '·…·' + ns[ns.length - 1] : ns.join('·');
    const w = textW(txt, 10.5, 700) + 9;
    const p = el('svg:path', { d: it.d });
    g.append(p);
    let pt = null;
    try {
      const L = p.getTotalLength(), cands = [];
      for (const at of [0.5, 0.42, 0.58, 0.34, 0.66, 0.26, 0.74, 0.18, 0.82, 0.1, 0.9]) {
        const q = p.getPointAtLength(L * at);
        const dx = w / 2 + 8;
        cands.push([q.x, q.y], [q.x, q.y - 13], [q.x, q.y + 13], [q.x - dx, q.y], [q.x + dx, q.y], [q.x - dx, q.y - 13], [q.x + dx, q.y - 13],
          [q.x - dx, q.y + 13], [q.x + dx, q.y + 13], [q.x - dx - 12, q.y], [q.x + dx + 12, q.y]);
      }
      const got = freeSpot(cands, w + 4, 18, placed);
      pt = got && { x: got[0], y: got[1] };
    } catch (_) { pt = null; }
    p.remove();
    if (!pt) return;
    placed.push({ x: pt.x - w / 2, y: pt.y - 8, w, h: 16 });
    const on = focusN != null && ns.includes(focusN);
    const bg = el('svg:g', { class: 'stepno' + (alt ? ' alt' : '') + (it.jump ? ' jumpno' : '') + (on ? ' on' : '') + (focusN != null && !on ? ' dim' : ''), 'data-steps': ns.join(' ') });
    bg.append(el('svg:rect', { x: f1(pt.x - w / 2), y: f1(pt.y - 8), width: f1(w), height: 16, rx: 3 }));
    bg.append(el('svg:text', { x: f1(pt.x), y: f1(pt.y + 3.8), 'text-anchor': 'middle', text: txt }));
    g.append(bg);
  }

  function applyFocus() {
    const sel = S.view.type === 'node' ? (S.view.inst || null) : S.view.type === 'box' ? S.view.id : null;
    // 선으로 그려 두지 않은 의존(코드 의존 · 키 없는 선): 두 끝 원을 켜고 그 사이에 점선 하나를 잠깐 긋는다
    const pair = S.hover ? null : S.hoverPair || (S.view.type === 'edge' && !S.view.key && S.view.edges ? S.view.edges[0] : null);
    const ends = pair ? new Set([pair.source, pair.target]) : null;
    const f = pair ? null : S.hover || sel;
    const fNode = f && f.includes('|') ? instNode(f) : null;
    const ek = pair ? null : S.hoverEdge || (S.view.type === 'edge' ? S.view.key : null);
    const lane = S.lane;
    const onBox = f && S.boxById.has(f) ? S.onBox.get(f) || new Set() : null; // 상자를 가리키면 거기서 도는 원
    const boxesHl = fNode ? S.attachOf.get(fNode) || new Set() : null; // 원을 가리키면 그 원이 도는 상자
    // 갈래 단추: 그 갈래 줄의 원 · 선만 밝게
    const inLane = (x) => x.dataset.lane === lane;
    const twinOf = (g) => !!fNode && g.dataset.id !== f && g.dataset.node === fNode;
    for (const grp of document.querySelectorAll('#map .edges')) {
      grp.classList.toggle('has-focus', !!(f || ek || lane || S.q || pair));
      for (const p of [...grp.children]) {
        const byNode = !!f && (p.dataset.a === f || p.dataset.b === f || (p.dataset.chain || '').split(' ').includes(f));
        const byLane = !pair && !f && !ek && !!lane && inLane(p);
        p.classList.toggle('hl', byNode || (!!ek && p.dataset.key === ek) || byLane);
        if (p.classList.contains('hl')) grp.append(p);
      }
    }
    const lit = new Set([...document.querySelectorAll('#map .edges .edge.hl')].map((p) => p.dataset.key));
    const said = document.querySelector('#map .flabs');
    if (said) {
      said.classList.toggle('has-focus', !!(f || ek || lane || S.q || pair));
      for (const g of said.children) g.classList.toggle('hl', g.dataset.keys.split('\n').some((k) => lit.has(k)));
    }
    const near = new Set(); // 고른 원과 선으로 바로 이어진 자리
    if (fNode) for (const p of document.querySelectorAll('#map .edges .edge.hl')) { near.add(p.dataset.a); near.add(p.dataset.b); }
    for (const g of document.querySelectorAll('#map .node')) {
      g.classList.toggle('is-selected', !!sel && g.dataset.id === sel);
      g.classList.toggle('is-twin', twinOf(g));
      g.classList.toggle('on-box', !!onBox && onBox.has(g.dataset.node));
      g.classList.toggle('is-pair', !!ends && ends.has(g.dataset.node));
      if (ends) {
        g.classList.toggle('dim', !ends.has(g.dataset.node));
      } else {
        const offLane = !!lane && (g.dataset.lanes != null ? !inLane(g) : !!g.dataset.lane && g.dataset.lane !== lane);
        const n = S.fById.get(g.dataset.node);
        const offFind = !fNode && !!S.q && !(n && matches(n));
        const offNear = !!fNode && near.size > 0 && g.dataset.id !== f && !near.has(g.dataset.id) && !twinOf(g);
        g.classList.toggle('dim', offLane || offFind || offNear);
      }
    }
    for (const g of document.querySelectorAll('#map .slot')) {
      g.classList.toggle('dim', !!lane && !inLane(g));
    }
    for (const g of document.querySelectorAll('#map .lanerow, #map .ltitle')) {
      g.classList.toggle('dim', !!lane && !inLane(g));
    }
    for (const g of document.querySelectorAll('#map .pbox')) {
      g.classList.toggle('is-selected', g.dataset.id === sel);
      g.classList.toggle('hl', !!boxesHl && boxesHl.has(g.dataset.id));
    }
    paintContracts();
    paintBranches();
    paintPair(pair);
  }
  // 두 끝 가운데 같은 갈래 줄에 있는 것을 먼저, 그다음 가까운 것
  function pairSpots(pair) {
    const at = (id) => [...S.geo.values()].filter((g) => g.type === 'node' && g.node === id);
    let best = null;
    for (const a of at(pair.source)) for (const b of at(pair.target)) {
      const d = Math.hypot(a.x - b.x, a.y - b.y) + (a.lane === b.lane ? 0 : 1e5);
      if (!best || d < best.d) best = { a, b, d };
    }
    return best;
  }
  function paintPair(pair) {
    const old = document.getElementById('pairline');
    if (old) old.remove();
    const nodes = document.querySelector('#map .nodes');
    const s = pair && nodes ? pairSpots(pair) : null;
    if (!s) return;
    const { a, b } = s, side = Math.abs(a.x - b.x) < 24 ? 1 : 0, dir = side ? 1 : Math.sign(b.x - a.x);
    const p = [a.x + dir * (a.r + 3), a.y], q = [b.x + (side ? 1 : -dir) * (b.r + 5), b.y];
    const m = side ? 46 : (q[0] - p[0]) / 2;
    const c1 = [p[0] + m, p[1]], c2 = [side ? q[0] + 46 : q[0] - m, q[1]];
    const tip = side ? -1 : dir;
    const g = el('svg:g', { id: 'pairline' },
      el('svg:path', { class: 'pl', d: 'M' + p.map(f1) + ' C' + c1.map(f1) + ' ' + c2.map(f1) + ' ' + q.map(f1) }),
      el('svg:path', { class: 'tip', d: 'M' + [f1(q[0] + tip * 3), f1(q[1])] + ' l' + (-tip * 8) + ',-4 v8 z' }));
    nodes.parentNode.insertBefore(g, nodes);
  }
  // 누른 항목의 상대 원이 화면 밖이면 지도만 굴려 보이게 한다
  function revealPair(e, me) {
    const s = pairSpots(e), box = $('#mapbox');
    if (!s || !box) return;
    const other = e.source === me ? s.b : s.a;
    const node = [...document.querySelectorAll('#map .node')].find((g) => g.dataset.id === other.id);
    if (!node) return;
    const r = node.getBoundingClientRect(), v = box.getBoundingClientRect();
    if (r.top < v.top + 40 || r.bottom > v.bottom - 20) box.scrollTop += r.top - v.top - v.height / 2;
  }

  // 고른 갈래의 원이 화면 밖이면 지도를 그 줄로 굴린다
  function revealLane(id) {
    const box = $('#mapbox');
    if (!id || !box) return;
    const at = [...document.querySelectorAll('#map .node')].filter((g) => (S.geo.get(g.dataset.id) || {}).lane === id).map((g) => g.getBoundingClientRect());
    if (!at.length) return;
    const top = Math.min(...at.map((r) => r.top)), bottom = Math.max(...at.map((r) => r.bottom)), v = box.getBoundingClientRect();
    if (top < v.top + 90 || bottom > v.bottom - 20) box.scrollTop += top - v.top - 130; // 단계 이름 줄과 갈래 이름 아래로
  }

  // ── 아래 도구 · 풀이 줄, 위 갈래 줄 ─────────────────
  // 자동 초안에서 읽을 만한 지도로 가는 길 — AI 에게 그대로 붙여 넣을 말을 복사해 준다
  function draftNote() {
    const ask = t('`code-lanes map brief` 를 실행해 끝까지 읽고, 거기 적힌 대로 이 저장소의 지도를 그려 줘. 다 그리면 `code-lanes map check` 로 확인해 줘.');
    const btn = el('button', { type: 'button', class: 'dcopy', title: ask, text: t('AI 에게 할 말 복사') });
    btn.addEventListener('click', async () => {
      let ok = true;
      try { await navigator.clipboard.writeText(ask); } catch (_) { // 127.0.0.1 이 아닌 주소로 열면 clipboard 가 없다
        const box = el('textarea', { class: 'dcopy-box', 'aria-hidden': 'true' });
        box.value = ask; document.body.append(box); box.select(); ok = document.execCommand('copy'); box.remove();
      }
      if (!ok) { btn.replaceWith(el('span', { class: 'dask', text: ask })); return; } // 못 복사하면 글을 그대로 보인다
      btn.textContent = t('복사했습니다');
      setTimeout(() => { btn.textContent = t('AI 에게 할 말 복사'); }, 1600);
    });
    return el('span', { class: 'dnote' }, el('span', { text: t('폴더 이름으로 만든 자동 초안입니다. AI 에게 맡기면 단계와 이름이 있는 지도가 됩니다.') }), btn);
  }
  function renderTools() {
    const box = $('#tools');
    box.replaceChildren();
    if (!S.map) { box.hidden = true; return; }
    box.hidden = false;
    const tools = S.map.tools || [];
    if (tools.length) box.append(el('span', { class: 'tools-h', text: t('도구') }));
    for (const tool of tools) {
      box.append(el('span', { class: 'tool', 'data-id': tool.id },
        el('span', { class: 'sq', 'aria-hidden': 'true' }), tool.label, el('span', { class: 'cnt', text: ' (' + (tool.files || 0) + ')' })));
    }
    // 아무도 이름을 붙이지 않은 지도 — 새 방식 서버의 프로젝트(id 끝이 해시)에만 그 명령이 있다
    if (isDraft(S.F) && /-[0-9a-f]{8}$/.test(REPO || '')) box.append(draftNote());
    const legend = el('span', { class: 'legend', 'aria-label': t('풀이') });
    {
      for (const [k, name] of [['flow', t('흐름')]].concat(told() ? [['found', t('코드에서 찾은 흐름')]] : [], [['pass', t('통과')]], S.F && (S.F.inner || []).length ? [['inner', t('단계 안 차례')]] : []).concat(S.P && S.P.boxes.length ? [['place', t('도는 자리 띠')]] : [])) legend.append(el('span', { class: 'lg' }, lineSample(k), name));
      if (S.F && S.F.nodes.some((n) => (n.lanes || []).length > 1)) legend.append(el('span', { class: 'lg' }, glyph('shared'), t('여러 갈래 공통')));
    }
    const more = el('div', { class: 'lgmore-body' });
    more.append(el('span', { class: 'lg' }, stepChip('1', false), t('{0} 길', S.home)));
    more.append(el('span', { class: 'lg lg-alt', hidden: true }, stepChip('1', true), el('span', { class: 'altname', text: t('다른 서버 길') })));
    for (const k of WK_ORDER) legend.append(el('span', { class: 'lg wkl wk-' + k + ' is-off', 'data-kind': k },
      el('span', { class: 'wkb', text: WK_MARK[k] }), ' ' + wkLabel(k), el('span', { class: 'wkn', text: t(' 쉼') })));
    more.append(el('span', { class: 'lg' }, lineSample('wreal'), t('고친 걸음')));
    more.append(el('span', { class: 'lg' }, lineSample('wref'), t('읽기 · 실행으로 들름')));
    more.append(el('span', { class: 'lg' }, lineSample('wpass'), t('지나간 단계')));
    more.append(el('span', { class: 'lg' }, lineSample('jump'), t('거꾸로 건너뜀')));
    if (S.branches && S.branches.base) more.append(el('span', { class: 'lg lg-branch' }, el('span', { class: 'bsample', 'aria-hidden': 'true' }),
      t('다른 가지에서 고치는 중({0} 에 아직 안 합침 · {1}일 넘게 커밋 없으면 빈 마름모)', S.branches.base, S.branches.stale_days || 14)));
    more.append(el('span', { class: 'lg' }, lineSample('twin'), t('같은 원(줄 바꿈)')));
    for (const k of ['read', 'search', 'run', 'edit', 'mention']) more.append(el('span', { class: 'lg' }, glyph(k), KIND[k]));
    more.append(el('span', { class: 'lg' }, el('span', { class: 'now-dot', 'aria-hidden': 'true' }), t('지금')));
    legend.append(el('details', { class: 'lgmore' }, el('summary', { text: t('표시 풀이') }), more));
    box.append(legend);
  }
  function markTools() {
    const anyShown = S.trace.servers.some(isShown);
    const anyWorking = S.trace.servers.some((sv) => { const st = S.trace.by.get(sv); return !!st && !st.idle; });
    for (const tool of document.querySelectorAll('#tools .tool')) {
      tool.classList.toggle('is-visited', anyShown && S.trace.tools.has(tool.dataset.id));
      tool.classList.toggle('is-now', anyWorking && S.trace.toolNow === tool.dataset.id);
    }
    const alt = S.trace.servers.filter(altServer);
    const lg = document.querySelector('#tools .lg-alt');
    if (lg) { lg.hidden = !alt.length; lg.querySelector('.altname').textContent = t('{0} 서버 길', alt.join(' · ')); }
  }
  function renderLanes() {
    const bar = $('#lanes');
    bar.replaceChildren();
    if (!S.F || !S.F.lanes.length) { bar.hidden = true; return; }
    bar.hidden = false;
    bar.append(el('span', { class: 'lanes-h', text: t('갈래') }));
    const pick = (id) => {
      S.lane = S.lane === id ? null : id;
      renderLanes(); applyFocus();
      revealLane(S.lane);
    };
    bar.append(el('button', { type: 'button', class: 'lane', 'aria-pressed': String(S.lane == null), onclick: () => pick(null), text: t('모두') }));
    for (const l of S.F.lanes) bar.append(el('button', { type: 'button', class: 'lane', 'aria-pressed': String(S.lane === l.id), onclick: () => pick(l.id), text: l.label }));
  }

  // ── 옆 칸: 실시간 길 ─────────────────────────────────────────
  function shortPath(e) {
    if (e.place === 'unknown') return t('어디인지 모르는 실행 {0}', e.unknown_n || '');
    if (e.path) {
      const p = String(e.path).replace(/\/+$/, '').split('/');
      return p.slice(-2).join('/') + (/\/$/.test(e.path) ? '/' : '');
    }
    if (e.kind === 'run' && (e.place === 'cd' || e.place === 'cwd')) return t('저장소 뿌리');
    if (e.kind === 'agent') return t('하위 작업');
    if (e.kind === 'run') return e.test ? t('시험 · 관문') : t('명령');
    return e.kind === 'prompt' || e.kind === 'done' ? t('세션 {0}', shortSession(e.session)) : '—';
  }
  // 경로 칸: 앞 폴더는 줄어들고(…), 파일 이름은 끝까지 남는다
  function pathCell(e, prefix) {
    const cell = el('span', { class: 'path' });
    if (prefix) cell.append(el('span', { class: 'pre', text: prefix }));
    const p = e.path && e.place !== 'unknown' ? String(e.path).replace(/\/+$/, '').split('/') : null;
    if (p && p.length > 1) cell.append(el('span', { class: 'd', text: p[p.length - 2] + '/' }));
    cell.append(el('span', { class: 'f', text: p ? p[p.length - 1] + (/\/$/.test(e.path) ? '/' : '') : shortPath(e) }));
    return cell;
  }
  // 하위 에이전트 이름: 띄운 맡김(Agent)의 설명, 없으면 SubagentStart 의 종류
  const agentShort = (a) => String(a || '').replace(/^sub:/, '').slice(0, 6);
  // 받은 최근 사건 밖에서 띄운 에이전트는 서버 이름표(/api/trace/agents — 서버가 사건 파일 전체에서 모음)로
  function agentDescs() {
    const m = new Map();
    for (const e of S.events) if (e.spawn && e.what) m.set(e.spawn, { name: e.what, by: 'spawn' });
    for (const [id, v] of S.agentNames) if (!m.has(id) && v.by === 'spawn') m.set(id, v);
    for (const e of S.events) if (e.tool === 'SubagentStart' && e.what && !m.has(e.agent)) m.set(e.agent, { name: e.what, by: 'type' });
    for (const [id, v] of S.agentNames) if (!m.has(id)) m.set(id, v);
    S.agentDesc = m;
  }
  async function fetchAgents() {
    try {
      const r = await fetch('/api/trace/agents', { cache: 'no-store' });
      const j = r.ok ? await r.json() : null;
      if (j && j.agents && typeof j.agents === 'object') {
        S.agentNames = new Map(Object.entries(j.agents).filter(([, v]) => v && typeof v.name === 'string'));
      }
    } catch (_) { /* 이름표 없이도 짧은 번호로 보인다 */ }
  }
  // 줄 글: [다른 서버] [↳] 설명(what) · 경로(앞 폴더가 먼저 줄어듦) — 한 줄 말줄임, 올리면(·초점) 줄을 펴서 전체 + 자리 · 종류
  function textCell(e, sub) {
    const cell = el('span', { class: 'path' });
    const sv = serverOf(e);
    if (altServer(sv)) cell.append(el('span', { class: 'tag', text: sv }));
    if (sub && e.kind !== 'agent') cell.append(el('span', { class: 'pre', text: '↳' }));
    let what = e.what || '';
    if (e.kind === 'agent') {
      const who = e.tool === 'SubagentStart' ? e.agent : e.spawn;
      const desc = (who && S.agentDesc.get(who) && S.agentDesc.get(who).name) || what;
      what = t('하위 작업 {0}', who ? agentShort(who) : '') + (desc ? ' · ' + desc : '');
    }
    if (what) cell.append(el('span', { class: 'w', text: what }));
    const full = e.path && e.place !== 'unknown' ? String(e.path) : '';
    if (full) {
      const p = full.replace(/\/+$/, '').split('/'), tail = p[p.length - 1] + (/\/$/.test(full) ? '/' : '');
      if (p.length > 1) {
        cell.append(el('span', { class: 'd' + (what ? ' sub' : ''), text: p[p.length - 2] + '/' }));
        cell.append(el('span', { class: 'dfull' + (what ? ' sub' : ''), text: p.slice(0, -1).join('/') + '/' }));
      }
      cell.append(el('span', { class: 'f' + (what ? ' sub' : ''), text: tail }));
    } else if (!what) cell.append(el('span', { class: 'f', text: shortPath(e) }));
    const more = [kindLabel(e), where(e), e.agent && e.agent !== 'main' ? t('하위 작업 {0}', agentShort(e.agent)) : '', e.session ? t('세션 {0}', shortSession(e.session)) : '']
      .filter(Boolean).join(' · ');
    cell.append(el('span', { class: 'more', text: more }));
    return cell;
  }
  function where(e) {
    const p = pointOf(e);
    if (p) { const st = stageOf(S.fById.get(p).stage); return st ? st.label : ''; }
    const bx = boxesOf(e);
    if (bx.length) return nameOf(bx[0]);
    if (isTool(e)) return t('도구##where');
    return '';
  }
  const kindLabel = (e) => (e.kind === 'run' && e.test ? t('시험') : KIND[e.kind] || e.kind || '');
  function row(e, nowKeys) {
    const sub = !!e.agent && e.agent !== 'main';
    const sv = serverOf(e), st = S.trace.by.get(sv);
    const other = !st || !st.workers.has(wkeyOf(e)); // 지도에 길을 켜지 않은 작업자
    const step = S.trace.evStep.get(evKey(e));
    const unknown = e.place === 'unknown';
    const on = step && S.step && S.step.server === step.server && S.step.n === step.n;
    const li = el('li', {
      class: 'ev wk-' + workerKind(e) + ' k-' + e.kind + (other ? ' is-other-session' : '') + (sub ? ' is-sub' : '') + (nowKeys.has(evKey(e)) ? ' is-now' : '') +
        (unknown ? ' is-unknown' : '') + (on ? ' is-step' : '') + (e.what ? ' has-what' : ''),
      'data-server': sv, tabindex: 0,
    },
    step ? stepChip(String(step.n), altServer(step.server), step.jump) : el('span', { class: 'no-none' }),
    el('span', { class: 'wkm', text: WK_MARK[workerKind(e)], 'aria-label': wkLabel(workerKind(e)) }),
    el('span', { class: 'time', text: clock(e.t) }),
    el('span', { class: 'kind', 'aria-label': kindLabel(e) }, glyph(unknown && !e.what ? 'unknown' : e.kind)),
    textCell(e, sub));
    if (step) {
      const toggle = () => { S.step = on ? null : { server: step.server, n: step.n }; drawTrace(); renderList(); };
      li.classList.add('go');
      li.tabIndex = 0;
      li.addEventListener('click', toggle);
      li.addEventListener('keydown', (ev) => { if (ev.key === 'Enter') toggle(); });
    } else if (pointOf(e) && e.kind !== 'mention') {
      const id = pointOf(e), open = () => go({ type: 'node', id });
      li.classList.add('go');
      li.tabIndex = 0;
      li.addEventListener('click', open);
      li.addEventListener('keydown', (ev) => { if (ev.key === 'Enter') open(); });
    }
    return li;
  }
  // 목록에 낼 사건 — 이 프로젝트 것만. 어디인지 모르는 실행은 (서버, 세션, 차례)마다 마지막 한 줄만 — 'N' 이 그 차례의 수
  function visibleEvents() {
    const turn = new Map(), lastU = new Map(), tOf = new Map();
    for (const e of S.events) {
      const sk = serverOf(e) + '|' + e.session;
      if (e.kind === 'prompt') turn.set(sk, (turn.get(sk) || 0) + 1);
      const k = sk + '|' + (turn.get(sk) || 0);
      tOf.set(evKey(e), k);
      if (e.place === 'unknown' && !e.what) lastU.set(k, evKey(e));
    }
    return S.events.filter((e) => mine(e) && !e.away && (e.place !== 'unknown' || !!e.what || lastU.get(tOf.get(evKey(e))) === evKey(e))); // 설명 붙은 실행은 모두. 다른 프로젝트 사건 · 끝 알림은 목록에 안 낸다
  }
  // ── 원 목록(일하는 AI 가 없을 때 · 찾는 중일 때): 지도 자료의 원을 단계 차례로 ──────────
  const matches = (n) => !S.q || [n.label, ...(n.prefixes || [])].some((s) => String(s).toLowerCase().includes(S.q));
  function degree() {
    const into = new Map(), out = new Map();
    const add = (m, k, v) => { if (!m.has(k)) m.set(k, new Set()); m.get(k).add(v); };
    for (const e of [...S.F.edges, ...(S.F.inner || [])]) { add(out, e.source, e.target); add(into, e.target, e.source); } // 단계 안의 차례 화살표도 부름이다
    return { into, out };
  }
  function openNode(id) { go({ type: 'node', id, inst: homeInst(id) }); }
  function renderIndex(show) {
    const box = $('#index');
    box.hidden = !show || !S.F;
    if (box.hidden) { box.replaceChildren(); return; }
    const { into, out } = degree();
    const hits = S.F.nodes.filter(matches);
    const kids = [el('p', { class: 'ix-h' }, el('span', { text: S.q ? t('찾은 원') : t('원') }), el('span', { class: 'ix-n', text: String(hits.length) }),
      el('span', { class: 'ix-col', title: t('이 원을 부르는 원 수'), text: t('들어옴') }), el('span', { class: 'ix-col', title: t('이 원이 부르는 원 수'), text: t('나감') }))];
    const group = (title, no, list) => {
      if (!list.length) return;
      kids.push(el('h3', null, no ? el('span', { class: 'ix-no', text: no }) : null, el('span', { text: title })));
      kids.push(el('ul', null, ...list.map((n) => {
        const li = linkItem('ix', () => openNode(n.id),
          el('span', { class: 'ix-name', text: n.label }),
          el('span', { class: 'ix-col', text: into.has(n.id) ? String(into.get(n.id).size) : '' }),
          el('span', { class: 'ix-col', text: out.has(n.id) ? String(out.get(n.id).size) : '' }));
        const on = () => { S.hover = homeInst(n.id); applyFocus(); }, off = () => { S.hover = null; applyFocus(); };
        li.addEventListener('mouseenter', on); li.addEventListener('mouseleave', off);
        li.addEventListener('focus', on); li.addEventListener('blur', off);
        return li;
      })));
    };
    S.F.stages.forEach((st, i) => group(st.label, String(i + 1).padStart(2, '0'), hits.filter((n) => n.stage === st.id && n.alone == null)));
    group(t('흐름 밖'), '', hits.filter((n) => n.alone != null || !S.stageIx.has(n.stage)));
    if (!hits.length) kids.push(el('p', { class: 'ix-none', text: t('맞는 원 없음') }));
    box.replaceChildren(...kids);
  }
  function setQuery(q) {
    S.q = q.trim().toLowerCase();
    if (S.q && S.view.type !== 'trace') { S.view = { type: 'trace' }; S.stack = []; renderSide(); return; }
    renderList(); applyFocus();
  }
  function bindFind() {
    const input = $('#find');
    if (!input) return;
    input.addEventListener('input', () => setQuery(input.value));
    input.addEventListener('keydown', (ev) => {
      if (ev.key === 'Enter' && !ev.isComposing) { const hit = S.F && S.F.nodes.find(matches); if (hit && S.q) openNode(hit.id); }
      if (ev.key === 'Escape') { ev.stopPropagation(); input.value = ''; setQuery(''); input.blur(); }
    });
    document.addEventListener('keydown', (ev) => {
      const typing = /^(INPUT|TEXTAREA|SELECT)$/.test((ev.target && ev.target.tagName) || '');
      if (ev.key === '/' && !typing && !$('#body').hidden) { ev.preventDefault(); input.focus(); input.select(); }
      else if (ev.key === 'Escape' && !typing && S.view.type !== 'trace') { S.view = { type: 'trace' }; S.stack = []; renderSide(); }
    });
  }

  function renderList() {
    agentDescs();
    const evs = visibleEvents().slice(-LIST_ROWS).reverse();
    const nowKeys = new Set();
    for (const sv of S.trace.servers) { // 하는 중인 작업자마다 마지막 사건
      for (const w of S.trace.by.get(sv).workers.values()) {
        if (w.state !== 'live') continue;
        const e = evs.find((x) => wkeyOf(x) === w.k);
        if (e) nowKeys.add(evKey(e));
      }
    }
    const frag = document.createDocumentFragment();
    if (!evs.length && !S.q) frag.append(el('li', { class: 'empty', text: t('일하는 AI 없음') }));
    for (const e of evs) frag.append(row(e, nowKeys));
    $('#events').replaceChildren(frag);
    $('#events').hidden = !!S.q;
    renderIndex(!!S.q || !evs.length);
    if (!$('#trace').hidden) { // 앞 폴더 자리가 거의 없으면 '…' 조각 대신 뺀다(보일 때만 잴 수 있다)
      for (const d of document.querySelectorAll('#events .path .d')) if (d.scrollWidth > d.clientWidth && d.clientWidth < 28) d.hidden = true;
    }
    const T = S.trace, sum = $('#tracesum');
    const nodesOf = (st) => new Set([...st.workers.values()].flatMap((w) => [...w.visited.keys()].map(instNode)));
    const live = (st) => [...st.workers.values()].filter((w) => w.state === 'live').length;
    sum.replaceChildren();
    for (const sv of T.servers) {
      const st = T.by.get(sv);
      sum.append(el('span', { class: 'line' }, el('span', { class: 'svn' + (altServer(sv) ? ' alt' : ''), text: sv || '?' }),
        t(' 작업자 {0} · 단계 {1} · 원 {2}곳', st.workers.size, st.steps.length, nodesOf(st).size) + (st.idle ? t(' · 끝남')
          : t(' · 하는 중') + (live(st) > 1 ? t(' {0}명', live(st)) : ''))));
    }
    if (T.loop) sum.append(el('span', { class: 'line', text: t('고친 뒤 시험 {0}번', T.loop) }));
    const stepBar = $('#stepbar');
    stepBar.replaceChildren();
    stepBar.hidden = !S.step;
    if (S.step) {
      stepBar.append(stepChip(String(S.step.n), altServer(S.step.server)), el('span', { text: t(' 단계만 밝게 보는 중') }),
        el('button', { type: 'button', class: 'back', text: t('모든 단계'), onclick: () => { S.step = null; drawTrace(); renderList(); } }));
    }
  }

  // ── 옆 칸: 자세히(원 · 갈래 · 통과 · 상자 · 결과 · 단계 · 선) ──────────────
  function go(v) {
    const body = $('#detailBody');
    if (S.view.type !== 'trace') { S.view.scroll = body.scrollTop; S.stack.push(S.view); } else S.stack = [];
    S.view = v;
    S.missed = 0;
    S.hoverPair = S.hoverEdge = null; // 가리키던 목록 항목이 사라지면 mouseleave 가 오지 않는다
    renderSide();
    body.scrollTop = 0;
  }
  function back() {
    S.view = S.stack.pop() || { type: 'trace' };
    S.hoverPair = S.hoverEdge = null;
    renderSide();
    if (S.view.scroll) $('#detailBody').scrollTop = S.view.scroll;
  }
  function renderSide() {
    const trace = S.view.type === 'trace';
    $('#side').dataset.view = S.view.type;
    $('#trace').hidden = !trace;
    $('#detail').hidden = trace;
    if (trace) renderList(); else renderDetail();
    applyFocus();
  }
  function markBack() {
    const prev = S.stack[S.stack.length - 1];
    $('#back').textContent = (prev ? t('← 뒤로') : t('← 실시간 길')) + (S.missed ? t(' (새 사건 {0})', S.missed) : '');
  }

  async function fetchJSON(url, cache, k, fix) {
    if (cache.has(k)) return cache.get(k);
    try {
      const r = await fetch(url, { cache: 'no-store' });
      const j = r.ok ? await r.json() : null;
      if (j) { if (fix) fix(j); cache.set(k, j); }
      return j;
    } catch (_) { return null; }
  }
  function renderDetail() {
    markBack();
    const body = $('#detailBody'), v = S.view;
    if (v.type === 'edge') {
      const eg = v.key ? S.eg.get(v.key) : null;
      const edges = v.edges || (eg ? (Array.isArray(eg.data) ? eg.data : [eg.data]) : []);
      body.replaceChildren(...(edges.length ? edgeDetail(edges, eg ? eg.kind : null) : [el('p', { class: 'none', text: t('이 선은 지금 지도에 없습니다.') })]));
      return;
    }
    if (v.type === 'stage') { body.replaceChildren(...stageDetail(v.id)); return; }
    if (v.type === 'lane') { body.replaceChildren(...laneDetail(v.id)); return; }
    if (v.type === 'slot') { body.replaceChildren(...slotDetail(v.id)); return; }
    if (v.type === 'box') { body.replaceChildren(...boxDetail(v.id)); return; }
    if (v.type === 'out') { body.replaceChildren(...outDetail(v.id)); return; }
    if (v.type === 'node') {
      const n = S.fById.get(v.id);
      if (!n) { body.replaceChildren(el('p', { class: 'none', text: t('이 원은 지금 지도에 없습니다.') })); return; }
      const render = (d) => nodeDetail(n, d);
      const d = S.nodes.get(v.id);
      body.replaceChildren(...render(d));
      if (!d) fetchJSON('/api/node?repo=' + encodeURIComponent(REPO) + '&id=' + encodeURIComponent(v.id), S.nodes, v.id, localNode).then((j) => {
        if (S.view !== v) return;
        body.replaceChildren(...(j ? render(j) : [el('p', { class: 'none', text: t('원 자세히를 불러오지 못했습니다.') })]));
      });
      return;
    }
  }

  function linkItem(cls, open, ...kids) {
    return el('li', { class: cls, tabindex: 0, role: 'button', onclick: open, onkeydown: (ev) => { if (ev.key === 'Enter') open(); } }, ...kids);
  }
  // HTTP 근거 글의 꼬리 ' (경로 까지)' — links.rs 가 자료에 붙인다. 영어 화면에서 이 꼴인 글만 옮긴다(소스 줄은 그대로)
  const evText = (s) => (LANG === 'en' ? String(s).replace(/^((?:[A-Z]+ )?[^ ]*) \(([^ ()]+) 까지\)$/, '$1 (up to $2)') : s); // i18n:data
  function evidList(ev) {
    return ev.length ? el('ul', { class: 'evid' }, ...ev.map((x) => el('li', null,
      el('span', { class: 'loc', text: x.file + ':' + x.line }),
      x.text ? el('span', { class: 'txt', text: evText(x.text) }) : null,
      x.to ? el('span', { class: 'to', text: '→ ' + x.to }) : null))) : el('p', { class: 'none', text: t('근거 줄이 없습니다.') });
  }
  function laneLinks(ids) {
    return el('ul', { class: 'elinks' }, ...ids.map((l) => linkItem('link lanelink', () => go({ type: 'lane', id: l }), el('span', { class: 'lname', text: laneLabel(l) }),
      el('span', { class: 'lmeta', text: (S.laneById.get(l) || {}).desc || '' }))));
  }
  function recentOf(test) {
    const seen = S.events.filter((e) => mine(e) && test(e)).slice(-8).reverse(); // 다른 프로젝트 사건의 흐름 원 · 상자 번호는 이 지도의 것이 아니다
    return [el('h3', { text: t('최근 거쳐 간 기록') }), seen.length
      ? el('ul', { class: 'visits' }, ...seen.map((e) => el('li', null,
        el('span', { class: 'time', text: clock(e.t) }), el('span', { class: 'kind' }, glyph(e.kind), el('span', { text: kindLabel(e) })),
        el('span', { class: 'path', text: shortPath(e) }))))
      : el('p', { class: 'none', text: t('거쳐 간 기록이 없습니다.') })];
  }
  const TOP_FILES = 5; // 접지 않고 바로 보이는 파일 수
  const fold = (title, body) => el('details', { class: 'fold' }, el('summary', { text: title }), body);
  function nodeDetail(n, d) {
    const i = S.stageIx.get(n.stage), st = stageOf(n.stage), ls = n.lanes || [];
    const out = [el('h2', { text: n.label }),
      el('p', { class: 'sub', text: t('단계 {0} · {1}', i + 1, st ? st.label : n.stage) }),
      el('p', { class: 'facts', text: t('파일 {0}개', n.files || 0) })];
    if (n.alone) out.push(el('p', { class: 'note', text: t('흐름 선 없음 — {0}', n.alone) }));
    const mineOf = (list) => list.filter((e) => e.source === n.id || e.target === n.id);
    const flowEdges = (d && d.edges ? d.edges : mineOf(S.F.edges)).concat(mineOf(S.F.inner || []));
    if (flowEdges.length) {
      out.push(el('h3', { text: t('이어진 원') }));
      out.push(edgeList(n.id, flowEdges, (e) => (edgeKeyOf(e) ? { type: 'edge', key: edgeKeyOf(e) } : { type: 'edge', edges: [e] })));
    }
    out.push(el('h3', { text: ls.length > 1 ? t('쓰는 갈래 {0}곳({1})', ls.length, t('공통 — 갈래마다 같은 원')) : t('쓰는 갈래') }));
    out.push(ls.length ? laneLinks(ls) : el('p', { class: 'none', text: t('없습니다.') }));
    const files = [...((d && d.all_files) || [])].sort((x, y) => (y.symbols || 0) - (x.symbols || 0) || (x.path < y.path ? -1 : 1));
    const one = new Set(files.map((f) => f.path)); // 파일을 하나씩 적은 원은 경로가 아래 파일 목록과 같은 글이다
    if ((n.prefixes || []).some((p) => !one.has(p))) {
      out.push(el('h3', { text: t('경로') }));
      out.push(el('ul', { class: 'paths' }, ...n.prefixes.map((p) => el('li', { text: p }))));
    }
    const fileList = (list) => el('ul', { class: 'files' }, ...list.map((f) => {
      const cut = f.path.lastIndexOf('/') + 1; // 이름이 먼저, 폴더는 아래에 — 줄은 '/' 뒤에서만 바뀐다
      return el('li', null, el('span', { class: 'fp' }, f.path.slice(cut), el('span', { class: 'dir' }, ...f.path.slice(0, cut).split(/(?<=\/)/).flatMap((d2) => [d2, el('wbr')]))), el('span', { class: 'fs', text: t('기호 {0}', f.symbols) }));
    }));
    if (files.length) out.push(el('h3', { text: files.length > TOP_FILES ? t('정의가 많은 파일') : t('파일 {0}개', files.length) }), fileList(files.slice(0, TOP_FILES)));
    const tinfo = S.testOf.get(n.id);
    if (tinfo) { // 이 원의 코드를 부르는 시험 파일(색인에서 확인된 부름 · 가져오기) · 이번 실행 결과
      const run = latestRun();
      const title = t('시험 파일 {0}개', tinfo.count);
      out.push(fold(title, tinfo.files.length
        ? el('ul', { class: 'files tfiles' }, ...tinfo.files.map((f) => {
          const c = run && run.files ? run.files[f] : null;
          return el('li', null, el('span', { class: 'fp', text: f }),
            el('span', { class: 'fs' + (c && c[1] ? ' has-fail' : ''), text: c ? t('통과 {0}##test', c[0]) + (c[1] ? t(' · ✕ 실패 {0}', c[1]) : '') : '' }));
        }))
        : el('p', { class: 'none', text: t('이 원의 코드를 부르는 시험 파일이 없습니다.') })));
    }
    if (!d) { out.push(el('p', { class: 'none', text: t('불러오는 중입니다.') })); return out; }
    const bx = d.boxes || [];
    if (bx.length) {
      out.push(el('h3', { text: t('도는 자리 {0}', bx.length) }));
      out.push(el('ul', { class: 'elinks' }, ...bx.map((a) => linkItem('link', () => go({ type: 'box', id: a.target }),
        lineSample('place'), el('span', { class: 'lname', text: nameOf(a.target) }), el('span', { class: 'lmeta', text: a.label || '' })))));
    }
    const code = d.code || [];
    if (code.length) out.push(fold(t('코드 의존 {0}', code.length), edgeList(n.id, code, (e) => ({ type: 'edge', edges: [e] }))));
    out.push(...contractSection(n));
    out.push(...branchSection(n));
    if (files.length > TOP_FILES) out.push(fold(t('파일 {0}개', files.length), fileList(files)));
    if (S.events.some((e) => mine(e) && (e.flow || []).includes(n.id))) out.push(...recentOf((e) => (e.flow || []).includes(n.id)));
    return out;
  }
  // 색인에서 뽑은 선('부름' · 코드 의존)의 무게는 가져오기를 꾸러미 파일마다 하나씩 센 값이라 수로 보이지 않는다. 손으로 적은 선만 수를 보인다
  const counted = (e) => e.kind !== 'code' && !e.derived && e.label !== '부름'; // i18n:data — 색인에서 뽑은 선(derived 는 옮긴 것)
  // 오간 선 목록: 보내는 선 · 받는 선(무게 차례). 누르면 근거 파일:줄
  function edgeList(me, edges, view) {
    if (!edges.length) return el('p', { class: 'none', text: t('없습니다.') });
    const frag = document.createDocumentFragment();
    for (const [title, outgoing] of [[t('보내는 선'), true], [t('받는 선'), false]]) {
      const mine = edges.filter((e) => (e.source === me) === outgoing).sort((a, b) => (Number(b.weight) || 0) - (Number(a.weight) || 0));
      if (!mine.length) continue;
      frag.append(el('h4', { text: title + ' ' + mine.length }));
      frag.append(el('ul', { class: 'elinks' }, ...mine.map((e) => {
        const other = outgoing ? e.target : e.source;
        const st = S.fById.get(other) ? stageOf(S.fById.get(other).stage) : null;
        const key = e.kind === 'code' ? null : edgeKeyOf(e);
        const li = linkItem('link', () => { go(view(e)); if (!key) revealPair(e, me); },
          lineSample(e.kind === 'code' || e.kind === 'inner' ? e.kind : 'flow'),
          el('span', { class: 'lname', text: (outgoing ? '→ ' : '← ') + nameOf(other) }),
          el('span', { class: 'lmeta', text: counted(e) ? (st ? st.label + ' · ' : '') + wordsOf(e) + ' ' + (e.weight || '') : (st ? st.label : '') }));
        const mark = (on) => { if (key) S.hoverEdge = on ? key : null; else S.hoverPair = on ? e : null; applyFocus(); };
        for (const [ev, on] of [['mouseenter', true], ['focus', true], ['mouseleave', false], ['blur', false]]) li.addEventListener(ev, () => mark(on));
        return li;
      })));
    }
    return frag;
  }
  const wordsOf = (e) => (e.labels ? Object.entries(e.labels).filter((x) => x[1]).map(([l, text]) => text + ' (' + laneLabel(l) + ')').join(' · ') : e.label || '');
  const KIND_NAME = { flow: t('흐름'), inner: t('단계 안 차례'), code: t('코드 의존'), link: t('통신'), attach: t('도는 자리'), out: t('결과##one') };
  function edgeDetail(edges, kind) {
    const out = [], e0 = edges[0];
    out.push(el('h2', { text: nameOf(e0.source) + ' → ' + nameOf(e0.target) }));
    for (const e of edges) {
      const k = e.kind || kind || 'flow', w = Number(e.weight) || 0, ev = e.evidence || [];
      if (edges.length > 1) out.push(el('h3', { text: wordsOf(e) }));
      out.push(el('p', { class: 'sub' }, lineSample(k), el('span', { text: !counted(e) ? t('{0} · 부름 또는 가져오기', k === 'code' ? t('코드 의존') : KIND_NAME[k] || k)
        : (KIND_NAME[k] || k) + (wordsOf(e) ? ' · ' + wordsOf(e) : '') + (ev.length ? t(' · 근거 {0}줄', w || ev.length) : '') })));
      if ((e.lanes || []).length) { out.push(el('h3', { text: t('갈래') })); out.push(laneLinks(e.lanes)); }
      if ((e.pass || []).length) {
        out.push(el('h3', { text: t('통과하는 단계') }));
        out.push(el('ul', { class: 'pass' }, ...e.pass.map((p) => el('li', null,
          el('span', { class: 'ps', text: (stageOf(p.stage) ? stageOf(p.stage).label : p.stage) }), el('span', { class: 'pw', text: p.why })))));
      }
      if ((e.members || []).length > 1 || (e.members || []).some((m) => m[0] !== e.source || m[1] !== e.target)) {
        out.push(el('h3', { text: t('품은 흐름 선 {0}', e.members.length) }));
        out.push(el('ul', { class: 'pass' }, ...e.members.map((m) => el('li', null, el('span', { class: 'ps', text: nameOf(m[0]) }), el('span', { class: 'pw', text: '→ ' + nameOf(m[1]) })))));
      }
      if (w && ev.length < w && k !== 'attach' && k !== 'code') out.push(el('p', { class: 'note', text: t('근거는 앞의 {0}줄만 싣습니다.', ev.length) }));
      out.push(ev.length || k !== 'out' ? evidList(ev) : el('p', { class: 'none', text: t('앞 실행 자리 상자에서 나오는 결과입니다.') }));
    }
    return out;
  }
  function stageDetail(id) {
    const i = S.stageIx.get(id), st = stageOf(id);
    if (!st) return [el('p', { class: 'none', text: t('이 단계는 지금 지도에 없습니다.') })];
    const out = [el('h2', { text: (i + 1) + ' · ' + st.label }), el('p', { class: 'facts', text: st.desc || '' })];
    for (const L of S.F.lanes) {
      const ids = new Set();
      for (const e of S.laneEdges.get(L.id) || []) for (const x of [e.source, e.target]) if (S.fById.get(x).stage === id) ids.add(x);
      const pass = new Map();
      for (const e of S.laneEdges.get(L.id) || []) for (const p of e.pass || []) if (p.stage === id) pass.set(p.why, (pass.get(p.why) || 0) + 1);
      if (!ids.size && !pass.size) continue;
      out.push(el('h3', { text: L.label }));
      const lis = [...ids].map((nid) => linkItem('link', () => go({ type: 'node', id: nid, inst: inst(L.id, nid) }), el('span', { class: 'lname', text: nameOf(nid) }),
        el('span', { class: 'lmeta', text: t('파일 {0}', S.fById.get(nid).files || 0) })));
      for (const [why, c] of pass) lis.push(el('li', { class: 'passrow' }, el('span', { class: 'ps', text: t('통과 {0}##stage', c) }), el('span', { class: 'pw', text: why })));
      out.push(el('ul', { class: 'elinks' }, ...lis));
    }
    const alone = S.F.nodes.filter((n) => n.stage === id && n.alone != null);
    if (alone.length) {
      out.push(el('h3', { text: t('흐름 밖') }));
      out.push(el('ul', { class: 'pass' }, ...alone.map((n) => el('li', null, el('span', { class: 'ps', text: n.label }), el('span', { class: 'pw', text: n.alone })))));
    }
    return out;
  }
  function laneDetail(id) {
    const L = S.laneById.get(id);
    if (!L) return [el('p', { class: 'none', text: t('이 갈래는 지금 지도에 없습니다.') })];
    const out = [el('h2', { text: L.label }), el('p', { class: 'facts', text: L.desc || '' })];
    const pick = el('button', { type: 'button', class: 'back', text: S.lane === id ? t('이 갈래만 밝게 보기 끄기') : t('이 갈래만 밝게 보기'),
      onclick: () => { S.lane = S.lane === id ? null : id; renderLanes(); renderDetail(); applyFocus(); } });
    out.push(el('p', { class: 'sub' }, pick));
    out.push(el('h3', { text: t('어디서 도는가') }));
    out.push(el('ul', { class: 'elinks' }, ...(L.bands || []).map((b, i) => linkItem('link two', () => go({ type: 'box', id: b.box }), lineSample('place'),
      el('span', { class: 'lname', text: t('{0} — {1} 단계부터', b.label, (stageOf(b.stage) || {}).label) }),
      el('span', { class: 'lmeta', text: i && b.link ? t('넘어오는 통신: {0}', b.link) : nameOf(b.box) }))),
    ...(L.exit || []).map((x) => linkItem('link two', () => go({ type: 'box', id: x.box }), lineSample('link'),
      el('span', { class: 'lname', text: t('끝에서 닿는 곳: {0}', x.label) }), el('span', { class: 'lmeta', text: x.link })))));
    if ((L.start || []).length) {
      out.push(el('h3', { text: t('흐름 가운데서 시작하는 원') }));
      out.push(el('ul', { class: 'elinks' }, ...L.start.map((nid) => linkItem('link', () => go({ type: 'node', id: nid, inst: inst(id, nid) }), el('span', { class: 'lname', text: nameOf(nid) })))));
      if ((L.start_evidence || []).length) out.push(evidList(L.start_evidence));
    }
    out.push(el('h3', { text: t('단계마다 원') }));
    const ids = new Set();
    for (const e of S.laneEdges.get(id) || []) { ids.add(e.source); ids.add(e.target); }
    const rows2 = [];
    for (const st of S.F.stages) {
      const here = [...ids].filter((x) => S.fById.get(x).stage === st.id);
      rows2.push(el('li', null, el('span', { class: 'ps', text: st.label }), el('span', { class: 'pw', text: here.length ? here.map(nameOf).join(' · ') : '—' })));
    }
    out.push(el('ul', { class: 'pass' }, ...rows2));
    return out;
  }
  function slotDetail(sid) {
    const g = S.geo.get(sid);
    if (!g) return [el('p', { class: 'none', text: t('이 통과는 지금 지도에 없습니다.') })];
    const sl = g.slot, st = stageOf(sl.stage);
    return [el('h2', { text: t('통과 — {0}', st ? st.label : sl.stage) }), el('p', { class: 'sub', text: t('갈래 {0}', laneLabel(sl.lane)) }),
      el('p', { class: 'note', text: t('이 갈래의 선이 이 단계를 쓰지 않고 곧게 지나갑니다.') }),
      el('h3', { text: t('까닭') }),
      el('ul', { class: 'pass' }, ...[...sl.whys].map(([why, c]) => el('li', null, el('span', { class: 'ps', text: t('선 {0}', c) }), el('span', { class: 'pw', text: why })))),
      el('h3', { text: t('지나가는 선 {0}', sl.edges.length) }),
      el('ul', { class: 'elinks' }, ...sl.edges.map((k) => { const eg = S.eg.get(k); const e = eg ? eg.data : null;
        return linkItem('link', () => go({ type: 'edge', key: k }), lineSample('flow'), el('span', { class: 'lname', text: e ? nameOf(e.source) + ' → ' + nameOf(e.target) : k })); }))];
  }
  // 상자에 적는 원 수: 흐름에 그린 원만 — 흐름 밖(시험 · 빌드 파일 · 안 켠 예시)까지 세면 "여기서 돈다" 가 거짓이 된다
  const runsOn = (id) => [...(S.onBox.get(id) || [])].filter((x) => S.fById.get(x).alone == null).length;
  function boxDetail(id) {
    const b = S.boxById.get(id);
    if (!b) return [el('p', { class: 'none', text: t('이 상자는 지금 지도에 없습니다.') })];
    const out = [el('h2', { text: b.label }), el('p', { class: 'sub', text: t('실행 자리') }), el('p', { class: 'facts', text: b.desc || '' })];
    out.push(el('h3', { text: t('근거') }));
    out.push(evidList(b.evidence || []));
    const links = S.P.links.filter((l) => l.source === id || l.target === id);
    out.push(el('h3', { text: t('통신 {0}', links.length) }));
    out.push(links.length ? el('ul', { class: 'elinks' }, ...links.map((l) => linkItem('link two', () => go({ type: 'edge', edges: [Object.assign({ kind: 'link' }, l)] }),
      lineSample('link'), el('span', { class: 'lname', text: (l.source === id ? '→ ' + nameOf(l.target) : '← ' + nameOf(l.source)) }),
      el('span', { class: 'lmeta', text: l.label })))) : el('p', { class: 'none', text: t('없습니다.') }));
    const lanes = S.F.lanes.filter((L) => (L.bands || []).some((x) => x.box === id));
    if (lanes.length) { out.push(el('h3', { text: t('이 자리를 지나는 갈래') })); out.push(laneLinks(lanes.map((L) => L.id))); }
    const att = new Map();
    for (const a of S.P.attach) if (a.target === id && S.fById.has(a.source)) { if (!att.has(a.source)) att.set(a.source, []); att.get(a.source).push(a.label); }
    out.push(el('h3', { text: t('여기서 돌거나 닿는 원 {0}', att.size) }));
    out.push(att.size ? el('ul', { class: 'elinks' }, ...[...att].sort((x, y) => S.stageIx.get(S.fById.get(x[0]).stage) - S.stageIx.get(S.fById.get(y[0]).stage))
      .map(([sid, labels]) => linkItem('link two', () => go({ type: 'node', id: sid }), lineSample('place'),
        el('span', { class: 'lname', text: nameOf(sid) }), el('span', { class: 'lmeta', text: stageOf(S.fById.get(sid).stage).label + ' · ' + [...new Set(labels)].join(' / ') }))))
      : el('p', { class: 'none', text: t('없습니다.') }));
    const outs = (S.map.outputs || []).filter((o) => o.after === id);
    if (outs.length) {
      out.push(el('h3', { text: t('이어지는 결과') }));
      out.push(el('ul', { class: 'elinks' }, ...outs.map((o) => linkItem('link', () => go({ type: 'out', id: o.id }), lineSample('out'), el('span', { class: 'lname', text: o.label })))));
    }
    out.push(...recentOf((e) => (e.boxes || []).includes(id) && e.kind !== 'mention'));
    return out;
  }
  function outDetail(id) {
    const o = S.outById.get(id);
    if (!o) return [el('p', { class: 'none', text: t('이 결과 상자는 지금 지도에 없습니다.') })];
    return [el('h2', { text: o.label }), el('p', { class: 'sub', text: t('결과##one') }), el('p', { class: 'facts', text: o.desc || '' }),
      ...((o.evidence || []).length ? [el('h3', { text: t('근거') }), evidList(o.evidence)] : []),
      el('h3', { text: t('앞 실행 자리') }),
      S.boxById.has(o.after) ? el('ul', { class: 'elinks' }, linkItem('link', () => go({ type: 'box', id: o.after }), lineSample('out'), el('span', { class: 'lname', text: nameOf(o.after) })))
        : el('p', { class: 'none', text: t('없습니다.') })];
  }

  // ── 머리 줄 ──────────────────────────────────────────────────
  function setStatus(st) {
    const s = $('#status');
    s.dataset.state = st;
    s.querySelector('.txt').textContent = { live: t('실시간 연결됨'), wait: t('연결하는 중'), down: t('실시간 연결이 끊겼습니다 · 다시 잇는 중') }[st];
  }
  function notice(msg, canRetry) {
    const box = $('#notice');
    box.hidden = !msg;
    box.replaceChildren();
    if (!msg) return;
    box.append(el('p', { text: msg }));
    if (canRetry) box.append(el('button', { type: 'button', text: t('다시 불러오기'), onclick: loadMap }));
  }
  function setMap(map, preserve) {
    const keepLane = preserve ? S.lane : null;
    const keepView = preserve ? S.view : { type: 'trace' };
    const keepStack = preserve ? S.stack : [];
    const keepStep = preserve ? S.step : null;
    S.map = map;
    S.F = map ? map.flow : null;
    S.P = (map && map.places) || { boxes: [], links: [], attach: [] };
    S.P.boxes = S.P.boxes || []; S.P.links = S.P.links || []; S.P.attach = S.P.attach || [];
    const F = S.F || { nodes: [], edges: [], lanes: [], stages: [] };
    F.lanes = F.lanes || [];
    F.stages.forEach((st, i) => { st.label = stageName(st.label, i); }); // 칸 번호와 겹치는 '1단계 · ' 는 뗀다
    // 선이 거의 같은 갈래(겹침 60% 이상, 이름을 붙인 새 방식 지도는 90%)는 한 줄로 모은다 — 같은 그림을 갈래 수만큼 되풀이하지 않게. 이름은 ' · ' 로 잇고, 원 · 선의 갈래도 남은 쪽으로
    if (map) {
      const alike = /-[0-9a-f]{8}$/.test(REPO || '') && !isDraft(F) ? 0.9 : 0.6; // 갈래마다 다른 일이라고 적은 지도다 — 앞부분을 함께 쓴다고 합치면 설명이 사라진다
      const kept = [], into = new Map();
      for (const L of F.lanes) {
        const set = new Set(F.edges.filter((e) => (e.lanes || []).includes(L.id)).map((e) => e.source + '>' + e.target));
        const to = set.size ? kept.find((k) => { let both = 0; for (const x of set) if (k.set.has(x)) both++; return both / (set.size + k.set.size - both) >= alike; }) : null;
        if (to) { into.set(L.id, to.L.id); to.L.label += ' · ' + L.label; to.L.desc = ''; for (const x of set) to.set.add(x); } else kept.push({ L, set });
      }
      if (into.size) {
        F.lanes = F.lanes.filter((L) => !into.has(L.id));
        for (const x of F.nodes.concat(F.edges, F.inner || [])) {
          if (x.lanes) x.lanes = [...new Set(x.lanes.map((l) => into.get(l) || l))];
          for (const [l, text] of Object.entries(x.labels || {})) if (into.has(l)) { delete x.labels[l]; if (!(into.get(l) in x.labels)) x.labels[into.get(l)] = text; }
        }
      }
    }
    S.fById = new Map(F.nodes.map((n) => [n.id, n]));
    S.testOf = new Map(Object.entries(F.tests || {}).filter(([id]) => S.fById.has(id)));
    S.testNodes = new Map();
    for (const [id, info] of S.testOf) for (const f of info.files || []) { if (!S.testNodes.has(f)) S.testNodes.set(f, []); S.testNodes.get(f).push(id); }
    S.testLine = !!latestRun();
    S.boxById = new Map(S.P.boxes.map((b) => [b.id, b]));
    S.outById = new Map(((map && map.outputs) || []).map((o) => [o.id, o]));
    S.toolIds = new Set(((map && map.tools) || []).map((tool) => tool.id));
    S.stageIx = new Map(F.stages.map((s, i) => [s.id, i]));
    S.laneIx = new Map(F.lanes.map((l, i) => [l.id, i]));
    S.laneById = new Map(F.lanes.map((l) => [l.id, l]));
    S.laneEdges = new Map(F.lanes.map((l) => [l.id, []]));
    S.pair = new Map();
    for (const e of F.edges) {
      S.pair.set(e.source + '>' + e.target, e);
      for (const l of e.lanes || []) if (S.laneEdges.has(l)) S.laneEdges.get(l).push(e);
    }
    S.attachOf = new Map(); S.onBox = new Map();
    for (const a of S.P.attach) {
      if (!S.fById.has(a.source)) continue;
      if (!S.attachOf.has(a.source)) S.attachOf.set(a.source, new Set());
      S.attachOf.get(a.source).add(a.target);
      if (!S.onBox.has(a.target)) S.onBox.set(a.target, new Set());
      S.onBox.get(a.target).add(a.source);
    }
    S.nodes = new Map();
    S.contracts = new Map();
    S.hover = S.hoverEdge = null;
    S.lane = keepLane && S.laneById.has(keepLane) ? keepLane : null;
    S.step = keepStep;
    const metaBits = [];
    if (map) {
      if (map.graph_basis) metaBits.push(t('기준 {0}', map.graph_basis));
      if (map.graph_commit) metaBits.push(t('커밋 {0}', String(map.graph_commit).slice(0, 9)));
      if (map.built_at) metaBits.push(t('만든 때 {0}', stamp(map.built_at)));
    }
    $('#meta').replaceChildren(...metaBits.map((bit) => el('span', { text: bit })));
    S.view = keepView || { type: 'trace' };
    S.stack = keepStack || [];
    renderTools();
    renderLanes();
    build();
    refresh();
    if (preserve && S.view.type !== 'trace') renderSide();
  }
  // 흐름 선(자료) → 지도에 그린 선의 열쇠
  function edgeKeyOf(e) {
    if (e.kind === 'inner') return (e.lanes || []).map((l) => ekey(l, e.source, e.target)).find((k) => S.eg.has(k)) || null; // 자리가 없어 지도에 못 그린 차례도 있다
    return ekey(e.lanes[0], e.source, e.target);
  }
  function refresh() {
    derive();
    drawTrace();
    markTools();
    if (S.view.type === 'trace') renderList(); else markBack();
    applyFocus();
    paintWork();
  }

  // ── 입구 ─────────────────────────────────────────────────────
  // 첫 화면 목록 = 서버가 그리는 저장소(/api/repos) — 표에 없는 저장소는 이름 그대로 줄을 더하고, 서버에 없는 줄은 뺀다
  // 왼쪽 프로젝트 목록: 규칙 파일에 올린 저장소마다 한 줄(단계 · 원 수는 그 지도에서)
  // 저장소 목록과 '지도를 받아도 되는가'. 새 서버는 올라온 것(loaded)을 알려 준다 — 지도를 물으면 그 프로젝트가
  // 올라오므로 올라온 것과 지금 것만 받는다(다 받으면 화면을 여는 것만으로 모두 올라온다).
  async function repoList() {
    const j = await fetch('/api/repos', { cache: 'no-store' }).then((r) => (r.ok ? r.json() : null)).catch(() => null);
    const loaded = j && Array.isArray(j.loaded) ? j.loaded : null;
    const list = (j && j.repos) || null;
    // 새 서버의 id 는 '폴더 이름-8자리' — 화면에는 이름만, 같은 이름이 둘이면 id 그대로
    const bare = bareRepo;
    const name = (repo) => (loaded && list && list.filter((r) => bare(r) === bare(repo)).length === 1 ? bare(repo) : repo);
    return { list, name, ask: (repo) => !loaded || repo === REPO || loaded.includes(repo) };
  }
  async function projects() {
    const box = $('#projects');
    const { list, name, ask } = await repoList();
    if (name(REPO) !== REPO) {
      $('#crumb').textContent = name(REPO);
      document.title = `code-lanes · ${name(REPO)}`;
    }
    for (const repo of list || []) {
      const facts = el('span', { class: 'pf' });
      box.append(el('li', null, el('a', { href: '/' + encodeURIComponent(repo), 'aria-current': repo === REPO ? 'page' : null },
        el('span', { class: 'pn', text: name(repo) }), facts)));
      if (!ask(repo)) continue;
      fetch('/api/map?repo=' + encodeURIComponent(repo), { cache: 'no-store' }).then((r) => (r.ok ? r.json() : null)).then((m) => {
        if (m && m.flow && Array.isArray(m.flow.stages)) facts.textContent = mapFacts(m);
      }).catch(() => { /* 이름만으로도 고를 수 있다 */ });
    }
  }
  async function entry() {
    $('#entry').hidden = false;
    const { list, name, ask } = await repoList();
    if (list) {
      const doors = document.querySelector('#entry .doors');
      for (const li of doors.querySelectorAll('li[data-repo]')) if (!list.includes(li.dataset.repo)) li.remove();
      for (const repo of list) {
        if (doors.querySelector('li[data-repo="' + CSS.escape(repo) + '"]')) continue;
        doors.append(el('li', { 'data-repo': repo }, el('a', { href: '/' + encodeURIComponent(repo) },
          el('span', { class: 'name', text: name(repo) }), el('span', { class: 'repo' }), el('span', { class: 'flow' }), el('span', { class: 'facts' }))));
      }
    }
    for (const li of document.querySelectorAll('#entry li[data-repo]')) {
      if (!ask(li.dataset.repo)) continue;
      fetch('/api/map?repo=' + encodeURIComponent(li.dataset.repo), { cache: 'no-store' })
        .then((r) => (r.ok ? r.json() : null))
        .then((m) => {
          if (!m || !m.flow || !Array.isArray(m.flow.stages)) return;
          localMap(m);
          const chain = m.flow.stages.map((s, i) => stageName(s.label, i));
          const places = ((m.places && m.places.boxes) || []).map((b) => b.label);
          if (places.length) chain.push(t('[실행 자리: {0}]', places.join(', ')));
          if ((m.outputs || []).length) chain.push(m.outputs.map((o) => o.label).join(' / ')); // 결과 상자끼리는 / (이름 안의 · 와 가른다)
          li.querySelector('.flow').replaceChildren(...chain.flatMap((step, i) => (i ? [el('i', { 'aria-hidden': 'true', text: '→' })] : []).concat(el('span', { text: step }))));
          const f = m.flow, ns = f.stages.length, nl = (f.lanes || []).length, nn = f.nodes.length, ne = f.edges.length;
          li.querySelector('.facts').replaceChildren(...[[t('단계##fact', ns), ns], [t('갈래##fact', nl), nl], [t('원##fact', nn), nn], [t('선##fact', ne), ne]]
            .map(([k, v]) => el('span', null, el('b', { text: String(v) }), ' ' + k)), el('span', { class: 'when', text: stamp(m.built_at) }));
        })
        .catch(() => { /* 길은 그대로 쓸 수 있다 */ });
    }
  }

  // ── 시작 ─────────────────────────────────────────────────────
  async function start() {
    if (!REPO) { entry(); return; }
    document.title = `code-lanes · ${bareRepo(PAGE)}`;
    $('#body').hidden = false;
    $('#status').hidden = false;
    $('#crumb').hidden = false;
    $('#crumb').textContent = bareRepo(PAGE);
    projects();
    $('#back').addEventListener('click', back);
    bindFind();
    // 글꼴(2MB)이 늦어도 지도가 비어 있지 않게: 잠깐만 기다렸다 그리고, 뒤늦게 오면 이름 폭을 다시 재 한 번 더 그린다
    let fontsIn = false;
    const fonts = Promise.resolve(document.fonts.ready).then(() => { fontsIn = true; }, () => {});
    await Promise.race([fonts, new Promise((r) => setTimeout(r, 300))]);
    FAMILY = getComputedStyle(document.body).fontFamily;
    let raf = 0, lastW = 0, lastH = 0;
    new ResizeObserver(() => {
      const b = $('#mapbox');
      if (b.clientWidth === lastW && b.clientHeight === lastH) return;
      lastW = b.clientWidth; lastH = b.clientHeight;
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => { build(); drawTrace(); applyFocus(); paintWork(); });
    }).observe($('#mapbox'));
    matchMedia('(prefers-reduced-motion: reduce)').addEventListener('change', drawTrace);
    renderList();
    await loadMap();
    connect();
    if (!fontsIn) fonts.then(() => { if (S.map) { build(); drawTrace(); applyFocus(); paintWork(); } });
  }
  setInterval(() => { if (REPO && S.map) loadBranches(); }, 180000);
  start();
})();
