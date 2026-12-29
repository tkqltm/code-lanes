// 코드 지도 TypeScript 띄워 둔 읽개 — code-lanesd watch 가 설정(tsconfig) 하나마다 하나 띄운다.
// syntax.js(문법) 와 engine.mjs(tsgo) 를 그대로 쓰되, 바뀌지 않은 파일의 파싱 · 파일마다 낸 줄 · tsgo 세션을 살려 둔다.
// 쓰는 법: node resident.mjs <저장소 뿌리> <tsconfig(뿌리 기준)> <문법.tsv> <엔진.tsv> <알림.txt>
//   처음: 다 읽어 세 파일을 쓰고 stdout 에 "ready <초>".
//   stdin 한 줄 = "changed\tM:<경로>\tA:<경로>\tD:<경로>…"(M 고침 · A 새 파일 · D 지운 파일, 뿌리 기준) → 세 파일을 다시 쓰고 "done <초> <다시 물은 파일 수>".
//   stdin 한 줄 = "own\t<낼 파일>\t<설정>…" → 그 설정들로 이 읽개가 읽는 것(syntax.js --own 과 같은 글)을 그 파일에 쓰고 "done <초>". 읽어 둔 결과는 그대로다
//     (파일이 생기거나 없어질 때마다 node 를 새로 띄워 묻는 값 0.3초를 던다).
//   실패하면 "error <까닭>" — code-lanesd 는 한 번 돌리는 읽개로 바꾸고 이 프로세스를 내린다.
// 엔진은 고친 파일과, import(어떤 꼴이든) 로 그 파일에 닿는 파일을 다시 묻는다. 맨 위 선언이 전역으로 퍼지는 파일(스크립트 · declare global)이면 다 묻는다.
// 단, 고친 파일의 겉모습(다른 파일이 볼 수 있는 모양)이 그대로면 그 파일에 닿는 파일은 다시 묻지 않는다 — shapeSame 의 규칙(반환형이 적힌 함수의 몸통 ·
//   생성자 몸통 · 주석이 아닌 곳만 바뀐 것, 새로 붙인 내보내지 않는 선언). 끄려면 CODE_LANES_TS_NOSHAPE.
// 모양이 바뀌어도 맨 위 선언의 이름만 바뀐 고침(renameOf) 하나면, 그 이름이 글자로 나오는 파일만 다시 묻는다(renameScope). 끄려면 CODE_LANES_TS_NORENAME.
import fs from 'node:fs'; import path from 'node:path'; import readline from 'node:readline'; import v8 from 'node:v8'; import vm from 'node:vm'; import { createRequire } from 'node:module';
import { createEngine, groupSites } from './engine.mjs';
const require = createRequire(import.meta.url);
const { readConfig, parseFile, parseText, parseCfg, ownOf, mayRead, leaver } = require('./syntax.js');
const ts = require('ts6');

const [rootArg, cfgName, synPath, engPath, notesPath, reachPath] = process.argv.slice(2);
const root = path.resolve(rootArg), cfgPath = path.join(root, cfgName);
const write = (p, rows) => { const tmp = `${p}.tmp`; fs.writeFileSync(tmp, rows.length ? rows.join('\n') + '\n' : ''); fs.renameSync(tmp, p); };

// 구문 트리(SourceFile)는 글의 수십 배 메모리를 쥔다 — 한 판(round) 안에서만 쥐고 판이 끝나면 버린다. 판 사이에는 글(texts)만 남기고, 옛 모양 · 가져가는 파일의 트리가 필요하면 그 글에서 다시 읽는다(같은 글 → 같은 트리).
// 끄려면 CODE_LANES_TS_KEEPAST(예전처럼 트리를 계속 쥔다).
const KEEPAST = !!process.env.CODE_LANES_TS_KEEPAST;
const parsed = new Map(); // 절대 경로 → SourceFile (이번 판에서 만든 것)
const texts = new Map(); // 절대 경로 → 마지막으로 읽은 글(트리를 만든 그 글)
const parse = f => { let s = parsed.get(f); if (!s) { s = parseFile(f); parsed.set(f, s); texts.set(f, s.text); } return s; };
const astOf = f => { let s = parsed.get(f); if (!s && texts.has(f)) { s = parseText(f, texts.get(f)); parsed.set(f, s); } return s || null; };
let collect = null; // 판이 끝나고 잠잠해지면 쓰레기를 거둬 트리를 돌려준다 — 판 안이나 판 사이 바쁠 때 하면 고침이 느려진다
try { v8.setFlagsFromString('--expose_gc'); collect = vm.runInNewContext('gc'); } catch { collect = null; }
let tidyTimer = null;
const tidy = ms => { // 마지막 판 뒤 ms 동안 새 판이 없으면 두 번 거둔다(두 번째 거둠에서야 V8 이 비운 쪽을 운영체제에 돌려준다)
  if (KEEPAST || !collect) return;
  clearTimeout(tidyTimer);
  tidyTimer = setTimeout(() => { collect(); tidyTimer = setTimeout(collect, 250); }, ms);
  tidyTimer.unref();
};
const keep = {};
const engRows = new Map(); // 뿌리 기준 파일 → 엔진 줄들

// ── 겉모습(shape) ─────────────────────────────────────────────────────────────────────────────
// 다른 파일의 답(어디 선언으로 풀리나)은 이 파일이 밖에 내놓는 모양으로만 이 파일에 기댄다. 아래만 바뀌면 그 모양은 그대로다(TS 파일만; JS 는 몸통이 모양을 정한다):
//   · 반환형이 적힌 함수 · 메서드 · get 접근자 · 화살표의 몸통, 생성자의 몸통 — 반환형을 적어 두면 몸통은 밖으로 나가는 타입에 끼지 않는다
//   · 파일 맨 위에 새로 붙인 내보내지 않는 선언 — 이름이 옛 파일 어디에도 안 나오면 옛 글자의 풀이가 바뀔 수 없다
// 모르면 바뀐 것으로 본다(다시 묻는 쪽이 안전). 불러오기 글자(import · require · import() · 참조 지시)나 전역으로 퍼지는 파일은 한 글자라도 다르면 바뀐 것.
const NOSHAPE = !!process.env.CODE_LANES_TS_NOSHAPE;
const TS_FILE = /\.(?:ts|tsx|mts|cts)$/;
const bodyOf = n => { // 몸통을 지워도 밖 모양이 안 바뀌는 마디의 몸통
  if (ts.isFunctionDeclaration(n) || ts.isFunctionExpression(n) || ts.isArrowFunction(n) || ts.isMethodDeclaration(n) || ts.isGetAccessorDeclaration(n)) return n.type && n.body ? n.body : null;
  if (ts.isConstructorDeclaration(n)) return n.body || null;
  return null;
};
// from 이후 첫 마디 앞의 주석 가운데 '@' 가 들었거나 /// 로 시작하는 것만 남긴다(@jsx · @ts-* · /// reference 같은 지시) — 그 밖의 주석 · 빈 줄은 모양과 무관하다
const keptTrivia = (text, from) => {
  let o = from === 0 && text.startsWith('#!') ? text.slice(0, text.includes('\n') ? text.indexOf('\n') : text.length) + '\n' : '';
  for (const c of ts.getLeadingCommentRanges(text, from) || []) { const t = text.slice(c.pos, c.end); if (t.includes('@') || t.startsWith('///')) o += t + '\n'; }
  return o;
};
// 맨 위의 형이 적힌 변수 · 클래스 속성의 초기값(wide 일 때만 뗀다 — 이름 바꾸기가 그 파일의 밖 모양에 끼는지 볼 때뿐, 모양 견줌에는 안 쓴다): 형이 적혀 있으면 초기값은 밖으로 나가는 타입이 아니다
const initOf = (n, sf) => n.type && n.initializer && ((ts.isVariableDeclaration(n) && n.parent.parent.parent === sf) || (ts.isPropertyDeclaration(n) && n.parent.parent === sf)) ? n.initializer : null;
const piecesOf = (sf, wide = false) => { // 맨 위 문장마다 (남길 앞 주석 + 몸통을 {} 로 바꾼 글) — 마지막 조각은 파일 끝 주석
  const cuts = []; // [시작, 끝]
  const walk = n => { const b = bodyOf(n) || (wide ? initOf(n, sf) : null); if (b) cuts.push([b.getStart(sf), b.end]); ts.forEachChild(n, c => { if (c !== b) walk(c); }); };
  for (const st of sf.statements) walk(st);
  cuts.sort((a, b) => a[0] - b[0]);
  const text = sf.text, cut = (from, to) => { let o = '', at = from; for (const [a, b] of cuts) { if (b <= from || a >= to) continue; o += text.slice(at, a) + '{}'; at = b; } return o + text.slice(at, to); };
  const out = sf.statements.map(st => keptTrivia(text, st.getFullStart()) + cut(st.getStart(sf), st.end));
  out.push(`eof\0${keptTrivia(text, sf.endOfFileToken.getFullStart())}`);
  return out;
};
const specsOf = sf => { // 이 파일이 이름으로 가리키는 모든 글자(가져오기 · 참조) — 몸통 안의 import() · require() 포함
  const pre = ts.preProcessFile(sf.text, true, true);
  return JSON.stringify([pre.importedFiles.map(i => i.fileName), pre.referencedFiles.map(r => r.fileName), pre.typeReferenceDirectives.map(r => r.fileName), pre.libReferenceDirectives.map(r => r.fileName), pre.ambientExternalModules || []]);
};
const shapeOfFile = (f, sf) => ({ ts: TS_FILE.test(f), pieces: piecesOf(sf), specs: specsOf(sf), global: !ts.isExternalModule(sf) || /\bdeclare\s+(?:global|module)\b/.test(sf.text), sf });
const identsOf = sf => { const ids = new Set(); const walk = n => { if (ts.isIdentifier(n) || ts.isPrivateIdentifier(n)) ids.add(n.text); ts.forEachChild(n, walk); }; walk(sf); return ids; };
// 문장 하나가 이름을 새로(또는 마지막으로) 선언하는 선언인가 — 이름이 others(다른 쪽 파일의 식별자)에 없어야 한다. exported 가 참이면 내보내는 선언(default · declare 는 아님)이어야 하고, 거짓이면 내보내지 않는 선언이어야 한다
const plainDecl = (st, others, exported = false) => {
  if (!(ts.isFunctionDeclaration(st) || ts.isClassDeclaration(st) || ts.isInterfaceDeclaration(st) || ts.isTypeAliasDeclaration(st) || ts.isEnumDeclaration(st) || ts.isVariableStatement(st))) return false;
  const mf = ts.getCombinedModifierFlags(st);
  if ((mf & (ts.ModifierFlags.Ambient | ts.ModifierFlags.Default)) || !!(mf & ts.ModifierFlags.Export) !== exported) return false;
  const names = new Set();
  if (ts.isVariableStatement(st)) st.declarationList.declarations.forEach(d => bindNames(d.name, names)); else if (st.name && ts.isIdentifier(st.name)) names.add(st.name.text);
  if (!names.size) return false;
  for (const n of names) if (others.has(n) || /^(?:JSX|React)$/.test(n) || (exported && ctx.mentioned(n))) return false;
  return !exported || !ctx.wholeUsed();
};
const bindNames = (name, out) => {
  if (ts.isIdentifier(name)) out.add(name.text);
  else if (ts.isObjectBindingPattern(name) || ts.isArrayBindingPattern(name)) for (const el of name.elements) if (ts.isBindingElement(el)) bindNames(el.name, out);
};
// 옛 모양 a(고치기 전), 새 모양 b → 다른 파일의 답이 그대로일 수밖에 없나. 맨 위 문장 차례에서 한쪽에만 문장이 더 있고(끼움 또는 뺌),
// 그 문장이 plainDecl 이면 그대로. 문장이 바뀌거나 자리가 바뀌거나 양쪽이 다 다르면 바뀐 것.
//   · 뺀 것: 내보내지 않던 선언으로 새 파일 어디에도 이름이 안 남은 것만 (남이 쓸 수 없고 파일 안에서도 안 쓰였다)
//   · 끼운 것: 내보내지 않는 선언으로 옛 파일에 없던 이름이거나, 내보내는 선언으로 옛 파일 · 프로젝트 어디에도 없던 이름(그 파일을 통째로 가져가는 곳이 없을 때만)
let ctx = { mentioned: () => true, wholeUsed: () => true }; // 한 파일을 비교하는 동안만 채운다
const shapeSame = (a, b) => {
  if (NOSHAPE || !a || !b || !a.ts || !b.ts || a.specs !== b.specs || a.global || b.global) return false;
  const adding = a.pieces.length <= b.pieces.length;
  const [short, long] = adding ? [a, b] : [b, a];
  const extra = []; let i = 0; // 짧은 쪽 조각 차례가 긴 쪽 조각 차례의 부분 수열이어야 하고, 남는 조각은 plainDecl 뿐
  for (let j = 0; j < long.pieces.length; j++) { if (i < short.pieces.length && short.pieces[i] === long.pieces[j]) i++; else extra.push(j); }
  if (i < short.pieces.length) return false;
  if (!extra.length) return true;
  const others = identsOf(short.sf); // 더 많은 쪽의 문장이 짧은 쪽 파일에 없던 이름만 선언해야 한다(새로 붙음이면 옛 파일, 뺌이면 새 파일)
  return extra.every(j => j < long.sf.statements.length && (plainDecl(long.sf.statements[j], others) || (adding && plainDecl(long.sf.statements[j], others, true))));
};
// ── 이름 바꾸기(rename) ───────────────────────────────────────────────────────────────────────
// 맨 위 선언(함수 · 클래스 · interface · type · enum · 변수 하나) 의 이름만 바꾼 고침은 모양이 바뀌지만, 바뀐 이름이 둘뿐이라는 것을 안다. 그러면
//   · F(고친 파일)의 나머지 모양에 그 이름이 안 끼면(다른 조각에 글자로 안 나오면) F 가 밖에 내놓는 나머지는 그대로다
//   · F 를 가져가는 파일 X 가 그 이름을 글자로 안 쓰고(통째로 가져가는 길도 아니면) X 의 답은 그대로다 — X 는 다시 묻지 않는다
//   · X 가 그 이름을 쓰되 몸통(반환형이 적힌 함수 · 생성자)에서만 쓰면 X 의 밖 모양은 그대로라 X 만 다시 묻고 X 를 가져가는 파일은 안 묻는다
//   · 그 밖(밖 모양에 끼거나 모르면)은 옛 길 — 거꾸로 닿는 파일 전부
// 모르면 null(옛 길). 고침 파일이 하나(M)일 때만 쓴다.
const NORENAME = !!process.env.CODE_LANES_TS_NORENAME;
const declNameOf = st => { // 맨 위 문장이 이름 하나를 선언하는 선언이면 그 이름 마디
  if (!(ts.isFunctionDeclaration(st) || ts.isClassDeclaration(st) || ts.isInterfaceDeclaration(st) || ts.isTypeAliasDeclaration(st) || ts.isEnumDeclaration(st) || ts.isVariableStatement(st))) return null;
  if (ts.getCombinedModifierFlags(st) & (ts.ModifierFlags.Default | ts.ModifierFlags.Ambient)) return null;
  if (ts.isVariableStatement(st)) { const ds = st.declarationList.declarations; return ds.length === 1 && ts.isIdentifier(ds[0].name) ? ds[0].name : null; }
  return st.name && ts.isIdentifier(st.name) ? st.name : null;
};
const maskName = (sf, i, piece) => { // i 번째 조각에서 선언 이름 자리를 가린 글 → [이름, 가린 글] | null
  const st = sf.statements[i], n = st && declNameOf(st); if (!n) return null;
  const off = keptTrivia(sf.text, st.getFullStart()).length + n.getStart(sf) - st.getStart(sf);
  return piece.slice(off, off + n.text.length) === n.text ? [n.text, piece.slice(0, off) + '\0' + piece.slice(off + n.text.length)] : null;
};
const bare = (sf, i, p) => { const st = sf.statements[i]; return st ? p.slice(keptTrivia(sf.text, st.getFullStart()).length) : ''; }; // 조각에서 남겨 둔 앞 주석(@ · ///)을 뗀 글 — 주석 속 이름(문서 예제)은 타입에 끼지 않는다(.ts 만)
const renameOf = (a, b) => { // 옛 모양 a, 새 모양 b → 바뀐 이름들(옛 · 새) | null
  if (NOSHAPE || NORENAME || !a || !b || !a.ts || !b.ts || a.specs !== b.specs || a.global || b.global || a.pieces.length !== b.pieces.length) return null;
  const names = new Set(), rest = []; // rest = 이름 자리를 가린 조각 · 그대로인 조각 — 바뀐 이름이 이 어디에도 글자로 나오면 안 된다
  for (let i = 0; i < a.pieces.length; i++) {
    if (a.pieces[i] === b.pieces[i]) { rest.push(bare(a.sf, i, a.pieces[i])); continue; }
    if (i >= a.sf.statements.length || i >= b.sf.statements.length || a.sf.statements[i].kind !== b.sf.statements[i].kind) return null; // 파일 끝 조각 · 다른 꼴
    const ma = maskName(a.sf, i, a.pieces[i]), mb = maskName(b.sf, i, b.pieces[i]);
    if (!ma || !mb || ma[1] !== mb[1] || ma[0] === mb[0]) return null;
    names.add(ma[0]); names.add(mb[0]); rest.push(bare(a.sf, i, ma[1]));
  }
  const all = [...names];
  return all.length && !rest.some(p => all.some(n => wordIn(p, n))) ? all : null;
};
const words = new Map();
const wordIn = (text, n) => { // 이름 n 이 식별자 글자로 이어지지 않고 글에 나오나(문자열 · 주석 안도 센다 — 더 많이 다시 묻는 쪽)
  let re = words.get(n); if (!re) { re = new RegExp(`(?<![\\p{ID_Continue}$\\u200c\\u200d])${n.replace(/[$.*+?^{}()|[\]\\]/g, '\\$&')}(?![\\p{ID_Continue}$\\u200c\\u200d])`, 'u'); words.set(n, re); }
  return re.test(text);
};
// 이름을 통째로 가져가거나 글자로 가릴 수 있는 길(import() · require · import * as · export * · import x = · /// reference · 식별자 이스케이프)이 있나
const WHOLE = /\bimport\s*\(|\brequire\b|\bimport\s*(?:type\s+)?(?:[\w$]+\s*,\s*)?\*|\bexport\s*(?:type\s+)?\*|\bimport\s+[\w$]+\s*=|\/\/\/\s*<reference|\\u/;
const shapeMentions = (sf, names) => { // 이 파일의 밖 모양(몸통 · 형이 적힌 초기값을 뗀 글)에 이름이 나오나 → { unstable: 끼는 곳이 있다, exported: 이름을 그대로 다시 내보내기만 해서 바뀐 이름이 되는 것들 }
  const exported = new Set(); let unstable = false;
  piecesOf(sf, true).forEach((p, i) => {
    const st = sf.statements[i];
    if (st && ts.isImportDeclaration(st) && !/\bas\b/.test(p)) return; // 별칭(as) 아닌 가져오기 문장
    if (st && ts.isExportDeclaration(st) && st.moduleSpecifier && st.exportClause && ts.isNamedExports(st.exportClause)) { // export { A, B as C } from '…' — 이름만 바뀌어 지나간다
      for (const e of st.exportClause.elements) if (names.includes((e.propertyName || e.name).text)) { if (e.name.text === 'default') unstable = true; else exported.add(e.name.text); }
      return;
    }
    if (names.some(n => wordIn(bare(sf, i, p), n))) unstable = true;
  });
  return { unstable, exported };
};

// 한 파일 f 에 대해: 다른 프로젝트 글 어디에 이름이 나오나 · 그 파일을 통째로(import * · export * · import() · require) 가져가는 곳이 있나
const ctxFor = f => {
  let whole, dts;
  return {
    wholeUsed: () => whole ??= [...(keep.info || [])].some(([g, o]) => g !== f && o.uses.some(u => u.to === f && u.name === null)),
    mentioned: n => {
      for (const [g, o] of keep.info || []) if (g !== f && o.text.includes(n)) return true;
      // 프로젝트 안의 .d.ts(프로젝트 파일이 아니라 위에서 안 봄) 글을 한 번만 읽는다. 밖을 가리키는 링크 · 끝없는 장치는 tsgo 에게도 감춘 것이라 답에 끼지 않는다
      const leaves = leaver();
      dts ??= parseCfg(cfgPath).fileNames.filter(d => /\.d\.ts$/.test(d) && d.startsWith(root + path.sep) && !d.includes('node_modules') && !leaves(d)).map(d => { try { return fs.readFileSync(d, 'utf8'); } catch { return n; } }).join('\n');
      return dts.includes(n);
    },
  };
};

// 파일 → 그 파일이 이름으로 가리키는 다른 파일들(import · export from · import() · require · /// reference), 그리고 전역으로 퍼지는가
const host = { fileExists: ts.sys.fileExists, readFile: f => mayRead(f) ? ts.sys.readFile(f) : undefined, directoryExists: ts.sys.directoryExists, realpath: ts.sys.realpath, getCurrentDirectory: () => root, getDirectories: ts.sys.getDirectories };
let cfgOpts = null, resCache = null;
const links = new Map(); // 절대 경로 → { to: Set(절대 경로), global: bool }
const linksOf = f => {
  let l = links.get(f); if (l) return l;
  const text = fs.existsSync(f) ? fs.readFileSync(f, 'utf8') : '';
  const pre = ts.preProcessFile(text, true, true);
  const to = new Set();
  for (const im of pre.importedFiles) { const r = ts.resolveModuleName(im.fileName, f, cfgOpts, host, resCache).resolvedModule; if (r) to.add(r.resolvedFileName); }
  for (const rf of pre.referencedFiles) to.add(path.resolve(path.dirname(f), rf.fileName));
  const sf = parse(f);
  const global = !ts.isExternalModule(sf) || /\bdeclare\s+(?:global|module)\b/.test(text) || (pre.ambientExternalModules || []).length > 0;
  l = { to, global }; links.set(f, l); return l;
};

const LAPS = !!process.env.CODE_LANES_TS_LAPS; // 재는 용도 — 단계마다 걸린 시간을 표준 오류에 찍는다
let lapAt = Date.now();
const lap = name => { if (LAPS) { const t = Date.now(); console.error(`lap ${name.padEnd(10)} ${t - lapAt}ms`); lapAt = t; } };

function round(changes) { // changes = null(처음) | [[M|A|D, 절대 경로], …]
  const t0 = Date.now(); lapAt = t0;
  const changedAbs = changes && changes.map(c => c[1]);
  const before = keep.files || [];
  const oldShape = new Map(); // 고치기 전 모양 — 옛 파싱을 버리기 전에
  if (!NOSHAPE) for (const f of changedAbs || []) { const sf = astOf(f); if (sf) try { oldShape.set(f, shapeOfFile(f, sf)); } catch { /* 모양을 못 구하면 바뀐 것으로 본다 */ } }
  for (const f of changedAbs || []) { parsed.delete(f); texts.delete(f); links.delete(f); }
  const listed = !!changes && changes.some(c => c[0] !== 'M'); // 설정이 담지 않는 파일이라도 생기고 없어지면 가져오기의 풀이가 달라진다
  const { out, unres, files, notes, moved } = readConfig(root, cfgPath, true, parse, keep, new Set(changedAbs || []), listed);
  for (const f of moved) links.delete(f);
  lap('readConfig');
  const now = new Set(files);
  const sameSet = before.length === files.length && before.every(f => now.has(f));
  if (!cfgOpts || !sameSet) { cfgOpts = parseCfg(cfgPath).options; resCache = ts.createModuleResolutionCache(root, f => f, cfgOpts); links.clear(); }
  else if (listed) resCache = ts.createModuleResolutionCache(root, f => f, cfgOpts);
  for (const f of files) linksOf(f);
  lap('links');
  const byFile = groupSites(unres);
  let reask;
  if (!changedAbs) reask = [...byFile.keys()]; // 처음
  else {
    const of = k => changes.filter(c => c[0] === k).map(c => c[1]);
    eng.update(of('M'), of('A'), of('D'));
    lap('tsgoUpdate');
    // 다시 물을 파일: 고친 파일과 거꾸로 닿는 파일 전부(고치기 전 · 뒤 둘 다 — 이름을 되돌리는 고침도 맞게). 전역으로 퍼지거나 목록이 바뀌면 다 묻는다.
    // 알려 온 파일은 이 설정의 것이 아닐 수도 있다 — 읽지 않을 파일(밖을 가리키는 링크 · 아주 큰 파일)은 tsgo 에게도 감춘 것이라 열지 않는다
    const leaves = leaver();
    const wide = !sameSet || changedAbs.some(f => (prevLinks.get(f) || {}).global || (fs.existsSync(f) && !leaves(f) && linksOf(f).global));
    if (wide) reask = [...byFile.keys()];
    else {
      const back = new Map(); // 절대 경로 → 그 파일을 가리키는 파일들
      const addBack = (m) => { for (const [f, l] of m) for (const t of l.to) { if (!back.has(t)) back.set(t, new Set()); back.get(t).add(f); } };
      addBack(links); addBack(prevLinks);
      // 모양이 그대로인 M 파일(고친 파일 하나만 다시 묻는다)은 그 파일에 닿는 파일로 번지지 않는다
      const sameShape = c => { // 모르거나 무엇이든 틀어지면 바뀐 것으로(다시 묻는 쪽이 안전)
        if (c[0] !== 'M' || !oldShape.has(c[1]) || !parsed.has(c[1])) return false;
        try { ctx = ctxFor(c[1]); return shapeSame(oldShape.get(c[1]), shapeOfFile(c[1], parsed.get(c[1]))); } catch { return false; }
      };
      const kept = new Set(changes.filter(sameShape).map(c => c[1]));
      lap('shape');
      // 이름 바꾸기 하나(고침 파일 하나 · 모양 안 그대로)면 그 이름이 글자로 나오는 파일만 — 모르면 null 이고 옛 길
      const renamed = changes.length === 1 && changes[0][0] === 'M' && !kept.size && oldShape.has(changedAbs[0]) && parsed.has(changedAbs[0])
        ? (() => { try { return renameOf(oldShape.get(changedAbs[0]), shapeOfFile(changedAbs[0], parsed.get(changedAbs[0]))); } catch { return null; } })() : null;
      const hit = new Set([...changedAbs, ...moved]), stack = [...moved];
      if (renamed) {
        const f = changedAbs[0], at = new Map([[f, new Set(renamed)]]), work = [f]; // 파일 → 그 파일을 가져가는 쪽이 글자로 찾을 이름들
        while (work.length) {
          const x = work.pop(), ns = [...at.get(x)];
          for (const y of back.get(x) || []) {
            if (y === f) continue;
            const sf = astOf(y); if (!sf) { stack.push(x); continue; } // 모르는 파일이 있으면 옛 길
            const lk = links.get(y) || {}, was = prevLinks.get(y) || {};
            const whole = lk.global || was.global || WHOLE.test(sf.text);
            if (!whole && !ns.some(n => wordIn(sf.text, n))) continue; // 그 이름을 안 쓰는 파일은 답이 그대로
            hit.add(y);
            if (whole || !TS_FILE.test(y)) { stack.push(y); continue; }
            const m = shapeMentions(sf, ns);
            if (m.unstable) { stack.push(y); continue; } // 밖 모양에 끼면 그 파일에 닿는 파일도 다시 묻는다
            if (m.exported.size) { // 이름을 그대로 다시 내보내기만: 그 이름만 이 파일을 가져가는 쪽에서 찾는다
              const cur = at.get(y) || new Set(), size = cur.size;
              m.exported.forEach(e => cur.add(e)); at.set(y, cur);
              if (cur.size > size) work.push(y);
            }
          }
        }
      } else stack.push(...changedAbs.filter(f => !kept.has(f)));
      while (stack.length) { const x = stack.pop(); for (const y of back.get(x) || []) if (!hit.has(y)) { hit.add(y); stack.push(y); } }
      reask = [...byFile.keys()].filter(f => hit.has(path.join(root, f)));
    }
  }
  const ask = new Map(reask.map(f => [f, byFile.get(f)]));
  lap('reask-sel');
  for (const [f, rows] of eng.ask(ask)) engRows.set(f, rows);
  lap('tsgoAsk');
  for (const f of [...engRows.keys()]) if (!byFile.has(f)) engRows.delete(f);
  const eout = []; for (const f of byFile.keys()) for (const r of engRows.get(f) || []) eout.push(r);
  write(synPath, out); write(engPath, eout); write(notesPath, notes);
  prevLinks = new Map(links);
  if (!KEEPAST) { parsed.clear(); if (changes) tidy(300); }
  return { sec: (Date.now() - t0) / 1000, reasked: reask.length };
}

let prevLinks = new Map();
const eng = createEngine(root, cfgPath);
const first = round(null);
tidy(0);
// 여섯째 인자가 있으면: 이 설정의 답이 기댈 수 있는 파일들(뿌리 기준, 줄마다 하나 — 설정이 담는 파일 · tsgo 프로그램의 파일, 링크를 푼 자리도) — 서버가 이 읽개를 재웠다가
// 이 밖의 파일만 바뀌는 동안 깨우지 않는 데 쓴다(밖의 파일은 이 설정의 답에 끼지 않는다)
if (reachPath) {
  const reach = new Set(), real = f => { try { return fs.realpathSync(f); } catch { return f; } };
  const add = f => { for (const g of new Set([f, real(f)])) if (g.startsWith(root + path.sep) && !g.includes(`${path.sep}node_modules${path.sep}`)) reach.add(path.relative(root, g)); };
  for (const f of parseCfg(cfgPath).fileNames) add(f);
  for (const f of eng.programFiles()) add(f);
  for (const f of keep.files || []) add(f);
  for (const f of keep.side ? keep.side.keys() : []) add(f); // 설정 밖이지만 가져온 이름을 풀려고 읽은 파일
  write(reachPath, [...reach].sort());
}
process.stdout.write(`ready ${first.sec}\n`);
const rl = readline.createInterface({ input: process.stdin });
rl.on('line', line => {
  const [op, ...rels] = line.split('\t');
  if (op === 'own') {
    const t0 = Date.now();
    try { write(rels[0], ownOf(root, rels.slice(1))); process.stdout.write(`done ${(Date.now() - t0) / 1000}\n`); } catch (e) { process.stdout.write(`error ${String(e && e.message || e).split('\n').join(' | ')}\n`); }
    return;
  }
  if (op !== 'changed') { process.stdout.write(`error 모르는 명령 ${op}\n`); return; }
  try {
    const bad = rels.find(r => !/^[MAD]:./.test(r));
    if (bad !== undefined) { process.stdout.write(`error 모르는 바뀜 ${bad}\n`); return; }
    const r = round(rels.map(r => [r[0], path.join(root, r.slice(2))]));
    process.stdout.write(`done ${r.sec} ${r.reasked}\n`);
  } catch (e) { process.stdout.write(`error ${String(e && e.stack || e).split('\n').join(' | ')}\n`); }
});
rl.on('close', () => { eng.close(); process.exit(0); });
