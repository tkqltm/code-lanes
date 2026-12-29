// 코드 지도 TypeScript 읽개 1 — 문법만 읽어 부름 지점을 낸다(타입 검사 없음). TS 6 파서(createSourceFile) + 모듈 경로 풀이만 쓴다.
// 내는 지점: 가져온 이름(이름 붙은 · default)을 부르거나 new 하거나 JSX 태그로 쓰는 곳, ns.member(...) · <ns.Member>(import * as ns),
//   재수출(export … from · export { X } · export default X · export = X)을 따라간 실제 선언 파일.
// 규칙:
//   - 이름 칸 = 정의한 이름(import {a as b} 로 b() 를 불러도 a, export { a as c } 재수출도 a 까지 따라감).
//     지도의 받는 원이 `정의 파일#이름` 이라 쓴 자리 글자를 쓰면 같은 파일의 다른 함수(b)나 없는 원으로 간다.
//     이름 없는 default(export default () => …)는 쓴 자리 글자. 줄 = 그 식별자의 줄(1부터).
//   - JSX 는 여는 · 스스로 닫는 · 닫는 태그를 각각 한 지점으로. 소문자로 시작하는 태그(<select>)는 HTML 내장 요소라 가져온 이름이 아니다.
//   - import type · { type X } 는 건너뜀. import/export 문 안의 식별자는 지점이 아님.
//   - 내보낸 이름만 따라간다(파일 안에서만 선언한 이름은 밖에서 가져올 수 없다). 명시적 재수출이 export * 보다 먼저,
//     export * 둘이 같은 이름을 다르게 내면 그 이름은 없는 것으로 본다(TS 규칙). 끝까지 못 찾으면 아무것도 내지 않는다(틀린 선 방지).
//   - 가려짐(shadowing): 함수 안에서 같은 이름을 다시 선언하면 그 함수 안 전체에서 그 이름을 건너뛴다(놓칠 수는 있어도 틀리지는 않게).
//   - obj.m() 처럼 문법으로 못 푸는 메서드 부름과 <obj.Comp> 는 --unresolved 파일로 따로 적는다(engine.mjs 가 tsgo 에 묻는다).
//   - TS 모듈로 풀리지 않는 상대 경로(import · export from · require · import() 의 './logo.svg' · './a.scss')는 적은 경로 그대로
//     'import' 줄(이름 칸 빈 것)로 낸다. 있는지는 보지 않는다 — 지도 만들기(refgraph::sites)가 목록에 있는 파일만 잇는다.
//     import() 는 별칭으로 적은 화면 파일 · 그림('@/views/Home.vue')도 tsconfig paths 의 과녁이 하나면 그 경로로 낸다.
//   - 실행 때 불러오는 import() 와 함수 안 require() 는 그 자리에서 그 파일이 불려 돈다 — 불러온 파일로 가는 'import' 줄(지도 선)이다.
//     묶은 이름을 부르는 줄이 따로 나오지 않는 불러오기라(React.lazy · 라우터 표) 이 줄이 없으면 두 파일 사이에 선이 없다.
//     이름 칸은 글에 보이는 이름 하나(takenOf)가 불러온 파일에 선언됐을 때만, 아니면 비운다(파일 자체).
//   - 맨 위 require() · import x = require() 는 정적 import 와 같다(선은 부름 줄이 낸다) — 그 파일을 통째로 가져온 'use' 줄.
//     typeof import() · import('./x').T 는 타입만 가져온 것이라 늘 'use' 줄.
//   - 따라가지 못한 불러오기(계산한 경로 · require.context · import.meta.glob · 풀리지 않는 별칭)가 하나라도 있으면 구멍 줄을 낸다 —
//     그런 저장소에서 "used by 0" 을 "안 쓰임" 으로 읽지 않게.
// 쓰는 법: node syntax.js <저장소 뿌리> <tsconfig(뿌리 기준)> <출력.tsv> [--unresolved <미해결.jsonl>]
//         require 하면 readConfig(root, cfgPath, withUnres, parse) — 띄워 둔 읽개(resident.mjs)가 쓴다
//         node syntax.js --own <저장소 뿌리> <tsconfig>… — 이 설정들로 이 읽개가 정말 읽는 것(ownOf)을 줄마다 찍는다
const path = require('path'), fs = require('fs');
const ts = require(path.join(__dirname, 'node_modules', 'ts6'));
// 새 방식(CODE_LANES_WITHIN = 프로젝트 뿌리)이면 그 밖을 가리키는 링크는 프로젝트 파일이 아니다
const within = process.env.CODE_LANES_WITHIN ? fs.realpathSync(process.env.CODE_LANES_WITHIN) : null;
// 통째로 읽어도 되는 것 — 64MiB 까지의 보통 파일. 몇 GB 짜리 파일 하나에 읽개가 메모리 상한에 걸려 TS 답이 모두 사라졌다
const plain = st => st.isFile() && st.size <= 64 << 20;
// 새 방식에서 읽지 않을 파일인가 — 링크를 푼 자리가 프로젝트 밖이거나 plain 이 아니다. 폴더는 한 번만 풀어 본다(파일마다 길 전체를 풀면 파일 1만 개에 0.5초가 든다)
const leaver = () => {
  if (!within) return () => false;
  const dirs = new Map(), real = p => { try { return fs.realpathSync(p); } catch { return null; } };
  const dirOf = d => { let r = dirs.get(d); if (r === undefined) dirs.set(d, r = real(d)); return r; };
  return f => {
    try {
      const st = fs.lstatSync(f), link = st.isSymbolicLink(), r = link ? real(f) : dirOf(path.dirname(f));
      return !r || !(r + path.sep).startsWith(within + path.sep) || !plain(link ? fs.statSync(r) : st);
    } catch { return true; } // 없는 파일
  };
};
// 이 읽개가 제 것으로 보는 파일인가 — readConfig 가 읽을 파일도, ownOf 가 답하는 파일도 이것 하나로 정한다
const oursIn = root => { const leaves = leaver(); return f => f.startsWith(root + path.sep) && !f.includes('node_modules') && !leaves(f); };
// 저장소의 글(설정의 extends · references, 가져오기)이 가리키는 파일을 읽어도 되는가 — 보통 파일 · 64MiB 까지, 새 방식이면 프로젝트 안의 것만.
// 꾸러미 폴더(node_modules)는 딴 곳에 깔고 링크로 두는 일이 흔해 그 길로 온 것은 밖이어도 설정 글(JSON)만 읽는다. 링크를 푼 진짜 자리로 가린다 —
// 저장소가 꾸러미 폴더에 아무 데나 가리키는 링크를 넣어 둘 수 있다. 여럿이 나눠 쓰는 설정은 이름이 제각각이라(@acme/style/typescript/node16.json)
// 진짜로 깔린 꾸러미 안의 JSON 은 이름을 안 가리고(.cache 같은 도구 폴더는 꾸러미가 아니다), 그 밖의 자리(작업 공간 링크)는 이름이 설정인 것만
const PACKAGED = /\/node_modules\/(?:@[^/]+\/)?[^/.@][^/]*(?!.*\/node_modules\/)\/.*\.json$/s, CONFIG = /\/(?:package|[jt]sconfig[^/]*)\.json$/;
// npm link · file: 로 이은 꾸러미 — 링크가 가리키는 폴더의 package.json 이 바로 그 이름을 댈 때 그 안의 JSON
const linkedPackage = (f, real) => {
  const at = /^(.*\/node_modules\/((?:@[^/]+\/)?[^/]+))\/.*\.json$/s.exec(f);
  try {
    const dir = at && fs.realpathSync.native(at[1]), about = dir && path.join(dir, 'package.json');
    return !!dir && real.startsWith(dir + path.sep) && plain(fs.lstatSync(about)) && JSON.parse(fs.readFileSync(about, 'utf8')).name === at[2];
  } catch { return false; }
};
const mayRead = f => {
  try { if (!plain(fs.statSync(f))) return false; } catch { return false; }
  if (!within || !leaver()(f)) return true;
  if (!f.split(path.sep).includes('node_modules')) return false;
  const real = fs.realpathSync.native(f);
  return CONFIG.test(real) || PACKAGED.test(real) || linkedPackage(f, real);
};
const DECL = /\.d\.ts$/; // 선언 파일은 프로그램에 들어도 부름 줄을 내지 않는다
// seen 을 주면 읽거나 찾아본 설정 글(extends · 꾸러미의 package.json, 아직 없는 것도)의 경로를 담는다 — 그것이 바뀌면 이 설정의 답이 달라진다
// refused 를 주면 있는데 읽지 않은 설정 글(mayRead)의 경로를 담는다
const parseCfg = (p, seen = null, refused = []) => {
  const readFile = f => { if (seen) seen.add(path.resolve(f)); if (mayRead(f)) return ts.sys.readFile(f); if (fs.existsSync(f)) refused.push(f); return undefined; };
  const see = { readFile, ...(seen ? { fileExists: f => { seen.add(path.resolve(f)); return ts.sys.fileExists(f); } } : {}) };
  return ts.getParsedCommandLineOfConfigFile(p, {}, { ...ts.sys, ...see, onUnRecoverableConfigFileDiagnostic: d => { throw new Error(`${p}: ${ts.flattenDiagnosticMessageText(d.messageText, '\n')}`); } });
};

// 설정들(뿌리 기준)로 이 읽개가 정말 읽는 것 — 줄마다 `leaf\t<references 를 따라 실제 파일을 가진 설정>` · `file\t<그 설정이 담는 파일>` ·
//   `conf\t<답이 기대는 설정 글>` · `bad\t<못 읽은 설정>\t<까닭>`(경로는 뿌리 기준), 끝에 `end`(잘린 글을 온전한 답으로 읽지 않게). 부르는 쪽(engine/code-lanesd)은 여기 없는 파일을 문법 읽개에 넘긴다:
//   include 규칙을 따로 어림하지 않으므로 한 파일을 둘이 읽거나 아무도 안 읽는 일이 없다. 선언 파일(.d.ts)도 담긴 것은 이 읽개 몫이다(타입으로 읽는다).
function ownOf(root, cfgs) {
  const ours = oursIn(root), known = new Map(), leaves = new Set(), files = new Set(), confs = new Set(), bad = [];
  const read = p => { // 설정 하나는 한 번만 읽는다(references 로 여러 번 닿는다). 못 읽은 것은 닿을 때마다 같은 오류
    let c = known.get(p);
    if (!c) {
      try { const g = parseCfg(p, confs); c = { refs: g.projectReferences || [], files: g.fileNames }; } catch (e) { c = { error: e }; }
      known.set(p, c);
    }
    if (c.error) throw c.error;
    return c;
  };
  for (const cfg of cfgs) {
    const seen = new Set(), got = [];
    const walk = (p, depth) => {
      if (seen.has(p) || depth > 20 || !mayRead(p)) return; seen.add(p);
      const c = read(p);
      for (const r of c.refs) walk(ts.resolveProjectReferencePath(r), depth + 1);
      if (c.files.some(f => !f.includes('node_modules') && !DECL.test(f))) got.push(p);
    };
    try { walk(path.join(root, cfg), 0); } catch (e) { bad.push([cfg, String(e.message || e).split('\n').join(' ')]); continue; }
    for (const p of got) if (!leaves.has(p)) { leaves.add(p); for (const f of known.get(p).files) if (!files.has(f) && ours(f)) files.add(f); }
  }
  const rel = f => path.relative(root, f), inside = f => f.startsWith(root + path.sep) && !f.includes('node_modules');
  return [...[...leaves].map(p => `leaf\t${rel(p)}`), ...[...files].map(f => `file\t${rel(f)}`), ...[...confs].filter(inside).map(f => `conf\t${rel(f)}`), ...bad.map(b => `bad\t${b.join('\t')}`), 'end'].filter(row => !/[\r\n]/.test(row)); // 줄바꿈이 든 폴더 이름이 없는 줄을 지어내지 못하게
}
if (require.main === module && process.argv[2] === '--own') {
  process.stdout.write(ownOf(path.resolve(process.argv[3]), process.argv.slice(4)).join('\n') + '\n', () => process.exit(0)); // 다 나간 뒤에 끝낸다 — 파이프는 64KB 씩 나간다
  return;
}

// 파일 하나 파싱(띄워 둔 읽개는 바뀌지 않은 파일의 결과를 다시 쓴다 — resident.mjs)
const KEEPAST = !!process.env.CODE_LANES_TS_KEEPAST; // 예전처럼 구문 트리를 계속 쥐려면(재는 용도)
const parseText = (f, text) => ts.createSourceFile(f, text, ts.ScriptTarget.Latest, true, f.endsWith('.tsx') ? ts.ScriptKind.TSX : f.endsWith('.jsx') ? ts.ScriptKind.JSX : /\.[cm]?js$/.test(f) ? ts.ScriptKind.JS : ts.ScriptKind.TS);
const parseFile = f => parseText(f, fs.readFileSync(f, 'utf8'));

// 설정 하나를 읽어 { out: 부름 줄들, unres: 미해결 지점 JSON 줄들, files, notes } — withUnres 가 거짓이면 미해결은 모으지 않는다.
// 띄워 둔 읽개(resident.mjs)는 parse(f)(바뀌지 않은 파일은 앞 파싱), keep(앞 차례의 결과를 담아 두는 그릇), changed(바뀐 파일 절대 경로 Set)를 준다.
//   파일 목록이 앞 차례와 같으면 모듈 풀이 캐시 · 파일 정보 · 파일마다 낸 줄을 다시 쓰고, 바뀐 파일과 바뀐 파일을 들여다보고 풀었던 파일만 다시 걷는다.
//   줄은 파일 차례대로 이어 붙이므로 처음부터 읽은 결과와 같다.
//   listed = 바뀐 것 가운데 생기거나 없어진 파일이 있다 — 설정이 담는 목록은 그대로여도 가져오기가 가리키는 파일이 달라질 수 있어 다시 푼다(달라진 파일은 moved 로 돌려준다).
function readConfig(root, cfgPath, withUnres, parse = parseFile, keep = null, changed = new Set(), listed = false) {
const refused = [], cfg = parseCfg(cfgPath, null, refused);
const notes = [];
// 이름을 적지 않는다 — 설정이 여럿이어도 같은 글이라 지도에는 한 번만 실린다
if (refused.length) notes.push("gap ts: TS: a tsconfig.json extends a file outside the project (or not a regular file) that is not read, so calls through its path aliases can be missing. Use search.");
if (cfg.options.baseUrl) notes.push(`TS(${path.relative(root, cfgPath)}) 가 baseUrl 을 쓴다 — TypeScript 7(tsgo)은 baseUrl 을 읽지 않아 baseUrl 로 가져온 값의 메서드 부름은 엔진이 못 풀 수 있다(paths 로 옮기면 풀림)`);
const unresPath = withUnres;
const ours = oursIn(root), inProj = f => !DECL.test(f) && ours(f);
const files = cfg.fileNames.filter(inProj);
const same = !!(keep && keep.files && keep.files.length === files.length && keep.files.every((f, i) => f === files[i]));
const host = { fileExists: ts.sys.fileExists, readFile: f => mayRead(f) ? ts.sys.readFile(f) : undefined, directoryExists: ts.sys.directoryExists, realpath: ts.sys.realpath, getCurrentDirectory: () => root, getDirectories: ts.sys.getDirectories };
const cache = same && !listed ? keep.cache : ts.createModuleResolutionCache(root, f => f, cfg.options); // 파일이 생기거나 없어지면 풀이가 달라진다
const raw = (spec, from) => ts.resolveModuleName(spec, from, cfg.options, host, cache).resolvedModule;
// 꾸러미 이름이 아니라 저장소 안을 가리키는 별칭 꼴(tsconfig paths 의 열쇠 · @/ · ~/ · $lib/ · # · / · src/). 그림 · 스타일 · 글은 읽은 파일이 아니라 뺀다
const aliasKeys = Object.keys(cfg.options.paths || {}).filter(k => k !== '*');
const keyFits = (k, s) => { const i = k.indexOf('*'); return i < 0 ? s === k : s.length >= k.length - 1 && s.startsWith(k.slice(0, i)) && s.endsWith(k.slice(i + 1)); };
const aliasLike = s => /^(@\/|~~?\/|\$lib\/|#|\/|src\/)/.test(s) || aliasKeys.some(k => keyFits(k, s));
const ASSET = /\.(css|scss|sass|less|styl|svg|png|jpe?g|gif|webp|avif|ico|bmp|woff2?|ttf|eot|otf|mp3|mp4|webm|wav|ogg|pdf|md|mdx|html|txt|wasm)(\?.*)?$/i;
const SCREEN = /\.(vue|svelte|astro)$/i; // TS 가 못 읽는 화면 파일
// 별칭 글 → tsconfig paths 가 가리키는 경로. 과녁이 하나일 때만(여럿이면 어느 것이 있는지 봐야 하는데, 이 파일들은 목록 밖이라 생기고 없어져도 다시 읽지 않는다)
const viaPaths = s => {
  const star = k => { const i = k.indexOf('*'); return i < 0 ? Infinity : i; };
  const k = aliasKeys.filter(k => keyFits(k, s)).sort((a, b) => star(b) - star(a))[0]; // 꼭 같은 열쇠 → 별 앞이 긴 열쇠(TS 규칙)
  const to = k !== undefined && cfg.options.paths[k];
  if (!to || to.length !== 1) return null;
  const mid = star(k) === Infinity ? '' : s.slice(star(k), s.length - (k.length - 1 - star(k)));
  return path.resolve(cfg.options.baseUrl || cfg.options.pathsBasePath || path.dirname(cfgPath), to[0].replace('*', () => mid));
};
// 불러오는 부름 call 에서 바로 꺼내 쓰는 이름 — 글에 이름 하나로 보일 때만, 모르면 null. whole = call 의 값이 모듈 자체인가(require), 아니면 모듈의 약속(import())
//   모듈을 그대로 돌려주는 함수(lazy(() => import('./Page')) · vue-router 의 component)는 받는 쪽이 default 를 쓴다.
const takenOf = (call, whole) => {
  const field = (n, of) => ts.isPropertyAccessExpression(n) && n.expression === of ? n.name.text : null;
  const single = p => p.elements.length === 1 && !p.elements[0].dotDotDotToken ? (e => ts.isIdentifier(e) ? e.text : null)(p.elements[0].propertyName || p.elements[0].name) : null;
  let from = call, n = call.parent;
  for (; ts.isParenthesizedExpression(n) || (!whole && ts.isAwaitExpression(n)); from = n, n = n.parent) whole = whole || ts.isAwaitExpression(n);
  if (whole) return ts.isVariableDeclaration(n) && ts.isObjectBindingPattern(n.name) ? single(n.name) : field(n, from);
  if ((ts.isArrowFunction(n) && n.body === from) || ts.isReturnStatement(n)) return 'default';
  if (field(n, from) !== 'then' || !ts.isCallExpression(n.parent)) return null;
  const fn = n.parent.arguments[0]; // .then((m) => m.Page) · .then((m) => ({ default: m.Page })) · .then(({ Page }) => …)
  if (!fn || !ts.isArrowFunction(fn) || fn.parameters.length !== 1) return null;
  const p = fn.parameters[0].name;
  if (ts.isObjectBindingPattern(p)) return single(p);
  let b = fn.body;
  while (ts.isParenthesizedExpression(b)) b = b.expression;
  if (ts.isObjectLiteralExpression(b) && b.properties.length === 1 && ts.isPropertyAssignment(b.properties[0])) b = b.properties[0].initializer;
  return ts.isPropertyAccessExpression(b) && ts.isIdentifier(b.expression) && ts.isIdentifier(p) && b.expression.text === p.text ? b.name.text : null;
};
const isFnLike = n => ts.isFunctionDeclaration(n) || ts.isFunctionExpression(n) || ts.isArrowFunction(n) || ts.isMethodDeclaration(n) || ts.isConstructorDeclaration(n) || ts.isGetAccessorDeclaration(n) || ts.isSetAccessorDeclaration(n);
const bindNames = (name, out) => { // 구조 분해까지 이름 모으기
  if (!name) return;
  if (ts.isIdentifier(name)) out.add(name.text);
  else if (ts.isObjectBindingPattern(name) || ts.isArrayBindingPattern(name)) for (const el of name.elements) if (ts.isBindingElement(el)) bindNames(el.name, out);
};
// 파일 → { sf, imports: Map(local → {to, imported} | {to, ns}), valueDecl: 맨 위 값 선언 전부, exported: 그 가운데 export 붙은 것,
//          defaultDecl, defaultLocal, localExports: Map(exported → local), reexports: [{to, map}] · stars: [to],
//          types: export 붙은 interface · type 이름, uses: 가져오기 · 다시 내보내기 [{to, name(없으면 파일 통째), at, again(다시 내보내기), run(실행 때 불러옴), take(꺼낸 이름)}] (타입만 가져온 것 포함),
//          paths: TS 로 못 푼 상대 경로 가져오기 [{to, at, type(타입만)}], blind: 따라가지 못한 불러오기가 있다, specs: Map(가져오기 글자 → 풀린 절대 경로, 못 풀면 '') }
const info = same ? keep.info : new Map(); // 같은 목록이면 바뀐 파일만 다시(Map 차례는 그대로)
// 이 설정이 담지 않은 프로젝트 파일(다른 설정의 것 · 어느 설정에도 안 든 것) — 여기 파일이 가져온 이름을 풀 때만 읽는다. 그 파일의 줄은 내지 않는다:
// 다른 설정이나 문법 읽개가 낸다. 선언만 적힌 .d.mts · .d.cts 는 옆의 진짜 파일(.mjs · .cjs)이 답이라 읽지 않는다.
const side = same ? keep.side : new Map();
const moved = []; // 고치지 않았지만 가져오기가 다른 파일로 풀리게 된 파일(곁 파일도)
if (same && listed) for (const m of [info, side]) for (const [f, o] of m) if (!changed.has(f) && o && [...o.specs].some(([s, was]) => (raw(s, f)?.resolvedFileName || '') !== was)) moved.push(f);
if (moved.length) changed = new Set([...changed, ...moved]);
const readInfo = f => {
  const sf = parse(f);
  const o = { sf, text: sf.text, imports: new Map(), valueDecl: new Set(), exported: new Set(), defaultDecl: false, defaultName: null, defaultLocal: null, localExports: new Map(), reexports: [], stars: [], types: new Set(), uses: [], paths: [], blind: false, specs: new Map() };
  const res = spec => { const r = raw(spec, f); o.specs.set(spec, r ? r.resolvedFileName : ''); return r && inProj(r.resolvedFileName) ? r.resolvedFileName : null; };
  const at = n => sf.getLineAndCharacterOfPosition(n.getStart(sf)).line + 1;
  const asPath = (s, type = false) => { // s = TS 로 못 푼 모듈 글자(문자열 마디)
    if (/^\.\.?(\/|$)/.test(s.text)) { if (!/[\t\n\r]/.test(s.text)) o.paths.push({ to: path.resolve(path.dirname(f), s.text), at: at(s), type }); }
    else if (aliasLike(s.text) && !ASSET.test(s.text) && !raw(s.text, f)) o.blind = true;
  };
  const load = (s, how, take = null) => { // s = 불러오는 자리(import() · require())의 인자. how = run(실행 때 불러옴 — 지도 선) · top(맨 위 가져오기) · type(타입만), take = 꺼낸 이름
    if (!s) return;
    if (!ts.isStringLiteralLike(s)) { o.blind = true; return; }
    const to = res(s.text), near = /^\.\.?(\/|$)/.test(s.text);
    if (to) { o.uses.push({ to, name: null, at: at(s), run: how === 'run', take }); return; }
    const alias = how === 'run' && !near && !/[\t\n\r]/.test(s.text) && (SCREEN.test(s.text) || ASSET.test(s.text)) && !raw(s.text, f) ? viaPaths(s.text) : null;
    if (alias) o.paths.push({ to: alias, at: at(s) }); else asPath(s, how === 'type');
  };
  if (/\b(require|import)\s*\(|\brequire\.context\b|\bimport\.meta\.glob/.test(sf.text)) { // 어디에나 올 수 있다 — 그 글자가 있는 파일만 걷는다
    // late = 함수 안인가(그 함수를 부를 때 불러온다). require 를 매개변수로 받은 함수(AMD · 묶음 파일) 안은 그 함수가 받은 것이라 세지 않는다
    const walk = (n, late) => {
      if (isFnLike(n)) late = (late === null || n.parameters.some(p => ts.isIdentifier(p.name) && p.name.text === 'require')) ? null : true;
      if (ts.isExternalModuleReference(n)) load(n.expression, 'top');
      else if (ts.isImportTypeNode(n)) { if (ts.isLiteralTypeNode(n.argument)) load(n.argument.literal, 'type'); }
      else if (ts.isCallExpression(n)) {
        const e = n.expression;
        if (e.kind === ts.SyntaxKind.ImportKeyword) load(n.arguments[0], 'run', takenOf(n, false));
        else if (ts.isIdentifier(e) && e.text === 'require') load(n.arguments[0], late ? 'run' : 'top', late ? takenOf(n, true) : null);
        else if (ts.isPropertyAccessExpression(e) && /^(require\.context|import\.meta\.glob(Eager)?)$/.test(e.getText(sf))) o.blind = true;
      }
      ts.forEachChild(n, c => walk(c, late));
    };
    walk(sf, false);
  }
  for (const st of sf.statements) {
    if ((ts.isImportDeclaration(st) || ts.isExportDeclaration(st)) && st.moduleSpecifier && ts.isStringLiteral(st.moduleSpecifier)) {
      const to = res(st.moduleSpecifier.text);
      const c = st.importClause, named = c ? c.namedBindings : st.exportClause, again = ts.isExportDeclaration(st);
      if (to) {
        if (c && c.name) o.uses.push({ to, name: 'default', at: at(c.name) });
        if (named && (ts.isNamedImports(named) || ts.isNamedExports(named))) for (const s of named.elements) o.uses.push({ to, name: (s.propertyName || s.name).text, at: at(s), again });
        else if (!(c && c.name)) o.uses.push({ to, name: null, at: at(st), again });
      } else asPath(st.moduleSpecifier, again ? st.isTypeOnly : !!(c && c.isTypeOnly)); // import type X from './X.vue' 는 불러오지 않는다
    } else if (ts.isInterfaceDeclaration(st) || ts.isTypeAliasDeclaration(st)) {
      if (ts.getCombinedModifierFlags(st) & ts.ModifierFlags.Export) o.types.add(st.name.text);
    }
    if (ts.isImportDeclaration(st) && ts.isStringLiteral(st.moduleSpecifier)) {
      const c = st.importClause; if (!c || c.isTypeOnly) continue;
      const to = res(st.moduleSpecifier.text); if (!to) continue;
      if (c.name) o.imports.set(c.name.text, { to, imported: 'default' });
      if (c.namedBindings) {
        if (ts.isNamespaceImport(c.namedBindings)) o.imports.set(c.namedBindings.name.text, { to, ns: true });
        else for (const s of c.namedBindings.elements) if (!s.isTypeOnly) o.imports.set(s.name.text, { to, imported: (s.propertyName || s.name).text });
      }
    } else if (ts.isExportDeclaration(st)) {
      if (st.isTypeOnly) continue;
      if (st.moduleSpecifier && ts.isStringLiteral(st.moduleSpecifier)) {
        const to = res(st.moduleSpecifier.text); if (!to) continue;
        if (st.exportClause && ts.isNamedExports(st.exportClause)) o.reexports.push({ to, map: st.exportClause.elements.filter(s => !s.isTypeOnly).map(s => ({ exported: s.name.text, orig: (s.propertyName || s.name).text })) });
        else if (!st.exportClause) o.stars.push(to); // export * as ns 는 건너뜀(못 풀면 안 냄)
      } else if (st.exportClause && ts.isNamedExports(st.exportClause)) {
        for (const s of st.exportClause.elements) if (!s.isTypeOnly) o.localExports.set(s.name.text, (s.propertyName || s.name).text);
      }
    } else if (ts.isExportAssignment(st)) { // export default X · export = X — 이름이면 그 이름이 가리키는 선언으로
      if (ts.isIdentifier(st.expression)) o.defaultLocal = st.expression.text; else o.defaultDecl = true;
    } else {
      const names = new Set();
      if (ts.isVariableStatement(st)) st.declarationList.declarations.forEach(d => bindNames(d.name, names));
      else if ((ts.isFunctionDeclaration(st) || ts.isClassDeclaration(st) || ts.isEnumDeclaration(st) || ts.isModuleDeclaration(st)) && st.name && ts.isIdentifier(st.name)) names.add(st.name.text);
      const mf = ts.canHaveModifiers(st) ? ts.getCombinedModifierFlags(st) : 0;
      for (const n of names) { o.valueDecl.add(n); if (mf & ts.ModifierFlags.Export) o.exported.add(n); }
      if ((mf & ts.ModifierFlags.Export) && (mf & ts.ModifierFlags.Default) && (ts.isFunctionDeclaration(st) || ts.isClassDeclaration(st))) { o.defaultDecl = true; o.defaultName = st.name ? st.name.text : null; }
    }
  }
  return o;
};
for (const f of files) if (!same || changed.has(f)) info.set(f, readInfo(f));
for (const f of changed) side.delete(f);
const SIDE = /(?<!\.d)\.[cm]?[jt]s$|\.[jt]sx$/;
const infoOf = f => {
  let o = info.get(f) || side.get(f);
  if (o === undefined && SIDE.test(f)) { try { if (!mayRead(f)) throw new Error(f); o = readInfo(f); o.sf = o.text = null; } catch { o = null; } side.set(f, o); } // 읽지 못한 파일은 모르는 것으로
  return o || null;
};
// 파일 f 가 내보내는 이름 name 을 실제로 선언한 곳 { file, name }(name = 정의한 이름, 이름 없는 default 면 null). 못 찾거나 모호하면 null.
let touched = null; // 지금 걷는 파일이 풀면서 들여다본 파일들 — 그 파일이 바뀌면 이 파일을 다시 걷는다
const MANY = Symbol('모호'); // export * 둘이 다르게 낸 이름 — 위로 그대로 올린다(TS 규칙)
// 조회 하나에서 (파일, 이름)은 한 번만 연다(더 얕은 깊이로 다시 닿을 때만 새로) — export * 가 서로 도는 배럴에서 갈래 수의 거듭제곱만큼 걷지 않게
const opened = (seen, f, name, depth) => { const k = f + '\0' + name; if (seen.get(k) <= depth) return true; seen.set(k, depth); return false; };
const find = (f, name, depth, seen) => {
  if (touched) touched.add(f);
  const o = infoOf(f); if (!o || depth > 12 || opened(seen, f, name, depth)) return null;
  if (name === 'default') {
    if (o.defaultDecl) return { file: f, name: o.defaultName };
    if (o.defaultLocal) return local(f, o.defaultLocal, depth, seen);
  } else if (o.exported.has(name)) return { file: f, name };
  if (o.localExports.has(name)) return local(f, o.localExports.get(name), depth, seen);
  for (const r of o.reexports) { const m = r.map.find(x => x.exported === name); if (m) return find(r.to, m.orig, depth + 1, seen); } // 명시적 재수출이 export * 보다 먼저
  if (name === 'default') return null;
  let hit = null;
  for (const t of o.stars) {
    const d = find(t, name, depth + 1, seen);
    if (!d) continue;
    if (d === MANY || (hit && (hit.file !== d.file || hit.name !== d.name))) return MANY;
    hit = d;
  }
  return hit;
};
const owner = (f, name) => { const d = find(f, name, 0, new Map()); return d === MANY ? null : d; };
const local = (f, nm, depth, seen) => { // 파일 f 안의 이름 nm 이 가리키는 선언 { file, name }
  if (touched) touched.add(f);
  const o = infoOf(f);
  if (o.valueDecl.has(nm)) return { file: f, name: nm };
  const im = o.imports.get(nm);
  if (im && !im.ns) return find(im.to, im.imported, depth + 1, seen);
  return null;
};
// 가져온 이름이 선언된 파일 — 값은 owner, 타입은 types 를 다시 내보내기를 따라 찾는다. 못 찾으면 null
const declared = (f, name, depth = 0, seen = new Map()) => {
  if (touched) touched.add(f);
  const o = infoOf(f); if (!o || depth > 12 || opened(seen, f, name, depth)) return null;
  if (o.types.has(name)) return f;
  const d = find(f, name, 0, new Map()); if (d) return d === MANY ? null : d.file;
  for (const r of o.reexports) { const m = r.map.find(x => x.exported === name); if (m) return declared(r.to, m.orig, depth + 1, seen); }
  for (const u of o.uses) if (u.name === name) return declared(u.to, name, depth + 1, seen); // 가져온 것을 그대로 내보냄
  for (const t of o.stars) { const x = declared(t, name, depth + 1, seen); if (x) return x; }
  return null;
};
const rel = f => path.relative(root, f);
const rowsOf = same ? keep.rows : new Map(); // 파일 → { out, unres, nUnres, touched }
for (const [f, o] of info) {
  const prev = rowsOf.get(f);
  if (same && prev && !changed.has(f) && ![...prev.touched].some(t => changed.has(t))) continue;
  touched = new Set();
  const rec = { out: [], unres: [], nUnres: 0, touched };
  rowsOf.set(f, rec);
  const sf = o.sf || parseText(f, o.text); // 띄워 둔 읽개는 판이 끝나면 구문 트리를 버린다(아래) — 다시 걸을 때 같은 글에서 다시 읽는다
  // 'use' · 'reexport' 줄 — 지도 선이 아니라 "저 파일을 고치면 이 파일이 깨질 수 있다"(파일 사이 수). 타입만 가져온 것도.
  // 다시 내보내기(export … from · export *)는 쓰는 것과 갈라 'reexport' 로 낸다
  for (const u of o.uses) {
    if (u.run) { // 실행 때 불러온다 — 선은 불러온 파일로. 꺼낸 이름이 다른 파일의 선언이면(다시 내보내기) 이름을 비운다
      const d = u.take && owner(u.to, u.take);
      if (u.to !== f) rec.out.push([rel(f), u.at, rel(u.to), d && d.file === u.to && d.name || '', 'import'].join('\t'));
      continue;
    }
    const d = (u.name && declared(u.to, u.name)) || u.to;
    if (d !== f) rec.out.push([rel(f), u.at, rel(d), u.name || '*', u.again ? 'reexport' : 'use'].join('\t'));
  }
  for (const p of o.paths) rec.out.push([rel(f), p.at, rel(p.to), ...(p.type ? ['*', 'use'] : ['', 'import'])].join('\t')); // 타입만 가져온 것(typeof import('./Page.vue') · import type)은 불러오지 않는다
  if (!o.imports.size && !unresPath) continue;
  const line = n => sf.getLineAndCharacterOfPosition(n.getStart(sf)).line + 1;
  // 함수마다 그 안에서 선언한 값 이름(중첩 함수 제외) — 가려짐 판정용. 파일 맨 위(함수 밖) 선언도 한 묶음.
  const scopeNames = new Map();
  const collect = (n, owner) => {
    if (isFnLike(n)) {
      const s = new Set(); scopeNames.set(n, s);
      if (ts.isFunctionDeclaration(n) && n.name && owner) scopeNames.get(owner).add(n.name.text);
      if (ts.isFunctionExpression(n) && n.name) s.add(n.name.text);
      for (const p of n.parameters) bindNames(p.name, s);
      ts.forEachChild(n, c => collect(c, n)); return;
    }
    if (ts.isImportDeclaration(n)) return;
    if (owner) {
      if (ts.isVariableDeclaration(n) || ts.isBindingElement(n)) bindNames(n.name, scopeNames.get(owner));
      else if ((ts.isClassDeclaration(n) || ts.isClassExpression(n) || ts.isEnumDeclaration(n) || ts.isModuleDeclaration(n)) && n.name && ts.isIdentifier(n.name)) scopeNames.get(owner).add(n.name.text);
    }
    ts.forEachChild(n, c => collect(c, owner));
  };
  scopeNames.set(sf, new Set());
  for (const st of sf.statements) if (!ts.isImportDeclaration(st)) collect(st, sf);
  const stack = [scopeNames.get(sf)];
  const shadowed = nm => { for (const s of stack) if (s.has(nm)) return true; return false; };
  const emitIdent = (n, kind) => {
    const im = o.imports.get(n.text); if (!im || im.ns || shadowed(n.text)) return false;
    const d = owner(im.to, im.imported); if (!d || d.file === f) return true;
    rec.out.push([rel(f), line(n), rel(d.file), d.name || n.text, kind].join('\t')); return true;
  };
  // ns.name(…) · <ns.Name> — 이름공간 import 면 문법으로 풀고, 아니면 엔진에 넘긴다.
  const member = (e, kind, ask) => {
    const r = e.expression;
    if (ts.isIdentifier(r)) {
      const im = o.imports.get(r.text);
      if (im && im.ns && !shadowed(r.text)) {
        const d = owner(im.to, e.name.text);
        if (d && d.file !== f) rec.out.push([rel(f), line(e.name), rel(d.file), d.name || e.name.text, kind].join('\t'));
        return;
      }
    }
    if (ask && unresPath) { rec.nUnres++; rec.unres.push(JSON.stringify({ f: rel(f), line: line(e.name), pos: e.name.getStart(sf), name: e.name.text, k: kind })); }
  };
  const visit = n => {
    if (ts.isImportDeclaration(n) || ts.isExportDeclaration(n) || ts.isImportEqualsDeclaration(n)) return;
    const pushed = scopeNames.has(n) && n !== sf; if (pushed) stack.push(scopeNames.get(n));
    if ((ts.isCallExpression(n) || ts.isNewExpression(n)) && n.expression) {
      const e = n.expression;
      if (ts.isIdentifier(e)) emitIdent(e, 'call');
      else if (ts.isPropertyAccessExpression(e) && ts.isIdentifier(e.name)) member(e, 'call', ts.isCallExpression(n));
    } else if (ts.isJsxOpeningElement(n) || ts.isJsxSelfClosingElement(n) || ts.isJsxClosingElement(n)) {
      const t = n.tagName;
      if (ts.isIdentifier(t) && !/^[a-z]/.test(t.text)) emitIdent(t, 'jsx'); // 소문자 = HTML 내장 요소
      else if (ts.isPropertyAccessExpression(t) && ts.isIdentifier(t.name)) member(t, 'jsx', !ts.isJsxClosingElement(n));
    }
    ts.forEachChild(n, visit);
    if (pushed) stack.pop();
  };
  visit(sf);
}
touched = null;
if (keep && !KEEPAST) for (const o of info.values()) o.sf = null; // 트리는 글의 수십 배 메모리 — 띄워 둔 읽개가 판 사이에 쥐지 않게
const out = [], unres = []; let nUnres = 0;
for (const f of info.keys()) { const rec = rowsOf.get(f); for (const x of rec.out) out.push(x); for (const x of rec.unres) unres.push(x); nUnres += rec.nUnres; }
// 구멍 줄(engine/code-lanesd 의 GAP · BLIND_LOADS 와 같은 글) — 설정이 여럿이어도 같은 글이라 지도에는 한 번만 실린다
if ([...info.values()].some(o => o.blind)) notes.push("gap ts: TS: some loads could not be followed (computed path or unresolved alias), so 'used by 0' can be wrong. Use search.");
if (keep) Object.assign(keep, { files, cache, info, side, rows: rowsOf });
return { out, unres, nUnres, files, notes, moved };
}
module.exports = { readConfig, parseFile, parseText, parseCfg, ownOf, mayRead, leaver };

if (require.main === module) {
  const root = path.resolve(process.argv[2]);
  const cfgPath = path.join(root, process.argv[3] || 'tsconfig.json');
  const outPath = process.argv[4];
  const ui = process.argv.indexOf('--unresolved'); const unresPath = ui > 0 ? process.argv[ui + 1] : null;
  const t0 = Date.now();
  const { out, unres, nUnres, files, notes } = readConfig(root, cfgPath, !!unresPath);
  for (const n of notes) console.error(`알림: ${n}`);
  fs.writeFileSync(outPath, out.length ? out.join('\n') + '\n' : '');
  if (unresPath) fs.writeFileSync(unresPath, unres.length ? unres.join('\n') + '\n' : '');
  console.error(`문법 부름 지점(TS ${path.relative(root, cfgPath)}): 파일 ${files.length} · 지점 ${out.length} · 미해결 ${nUnres} · ${(Date.now() - t0) / 1000}초`);
}
