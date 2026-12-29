// 코드 지도 TypeScript 읽개 2 — 문법으로 못 푼 메서드 부름(obj.m()) · <obj.Comp> 만 tsgo(TypeScript 7 네이티브)에 묻는다.
// 길: tsgo/unstable/sync API(자식 프로세스 tsc --api 와 파이프로 대화). 파일 하나당 getSymbolAtPosition(파일, 위치들[]) 한 번.
//   - 별칭이면 getAliasedSymbol. 선언이 프로젝트 파일 둘 이상에 걸치면(선언 합치기) 어느 쪽인지 단정하지 않고 버린다.
//   - 이름 칸 = 풀린 기호의 이름(import { api as usersApi } 의 usersApi.list() 받는 쪽은 api) — 지도 원이 `정의 파일#이름` 이다.
//   - 받는 쪽 선(recv): 메서드가 프로젝트 코드(계약 서명 포함)로 풀리고 받는 쪽이 홀로 선 이름(usersApi.list() 의 usersApi)이면
//     그 이름의 정의 파일 — 객체를 만든 곳 — 으로도 선을 낸다. .replace · .forEach 같은 표준 메서드는 그 객체 파일로 가는 부름이 아니라 안 냄.
//   - node_modules 를 API 의 가상 파일 시스템에서 감춘다(tsgo 자기 lib 파일은 둠) — 바깥 꾸러미 타입 없이 가볍게 검사.
// 쓰는 법: node engine.mjs <저장소 뿌리> <tsconfig(뿌리 기준)> <미해결.jsonl> <출력.tsv>
//         import 하면 createEngine(root, cfgPath) — 띄워 둔 읽개(resident.mjs)가 세션을 살려 둔 채 고친 파일만 알린다.
import { API, SymbolFlags } from 'tsgo/unstable/sync';
import fs from 'node:fs'; import path from 'node:path'; import { createRequire } from 'node:module'; import { fileURLToPath } from 'node:url';

// 새 방식(CODE_LANES_WITHIN = 프로젝트 뿌리)이면 그 밖을 가리키는 링크는 프로젝트 파일이 아니다
const within = process.env.CODE_LANES_WITHIN ? fs.realpathSync(process.env.CODE_LANES_WITHIN) : null;
const leaves = f => { if (!within) return false; try { return !fs.realpathSync(f).startsWith(within + path.sep); } catch { return true; } };

export function createEngine(root, cfgPath) {
  const inProj = f => f.startsWith(root + '/') && !f.includes('/node_modules/') && !/\.d\.ts$/.test(f) && !leaves(f);
  // tsgo 가 깔린 우리 꾸러미 폴더(표준 lib 파일이 든 곳) — tsgo 가 제 실행 파일을 찾는 것과 같은 이름을 tsgo 자리에서 찾는다. 못 찾으면 tsgo 도 못 뜬다
  let libs = []; try {
    const dir = path.dirname(createRequire(createRequire(import.meta.url).resolve('tsgo/package.json')).resolve(`@typescript/typescript-${process.platform}-${process.arch}/package.json`));
    libs = [dir + '/', fs.realpathSync(dir) + '/'];
  } catch (e) { if (within) throw e; }
  // tsgo 가 여는 것도 프로젝트 안의 64MiB 까지의 보통 파일만(새 방식) — 설정의 files · extends 와 가져오기가 밖이나 끝없는 장치를 적을 수 있다. 폴더는 스냅숏마다 한 번만 풀어 본다
  const dirs = new Map(), real = p => { try { return fs.realpathSync.native(p); } catch { return null; } };
  const dirOf = d => { let r = dirs.get(d); if (r === undefined) dirs.set(d, r = real(d)); return r; };
  const outside = p => {
    if (!within) return false;
    const st = fs.lstatSync(p, { throwIfNoEntry: false }); if (!st) return false; // 없는 것은 tsgo 가 없다고 안다
    const link = st.isSymbolicLink(), r = link ? real(p) : dirOf(st.isDirectory() ? p : path.dirname(p));
    if (!r || !(r + path.sep).startsWith(within + path.sep)) return true;
    const to = link ? fs.statSync(r) : st;
    return !to.isDirectory() && !(to.isFile() && to.size <= 64 << 20); // syntax.js 의 plain 과 같은 선
  };
  // 새 방식은 그 폴더만 — 이름만 같은 폴더(src/@typescript/typescript-x)를 저장소가 만들어 밖을 가리키게 둘 수 있다
  const own = p => libs.some(l => (p + '/').startsWith(l)) || (!within && p.includes('/@typescript/typescript-'));
  const hidden = p => !own(p) && (p.includes('/node_modules') || outside(p));
  const liteFs = { fileExists: f => hidden(f) ? false : undefined, directoryExists: d => hidden(d) ? false : undefined, readFile: f => hidden(f) ? null : undefined,
    getAccessibleEntries: d => hidden(d) ? { files: [], directories: [] } : undefined, realpath: f => hidden(f) ? f : undefined };
  const api = new API({ cwd: root, fs: liteFs });
  let snap = api.updateSnapshot({ openProjects: [cfgPath] });
  const nProg = snap.getProject(cfgPath).program.getSourceFileNames().length;
  const stats = { asked: 0, hit: 0, nrecv: 0, multi: 0 };
  // byFile: 뿌리 기준 파일 → 지점들(차례대로). 돌려줌: 같은 차례의 파일 → 낸 줄들
  const ask = byFile => {
    const checker = snap.getProject(cfgPath).checker;
    // [선언이 든 프로젝트 파일 하나(없거나 둘 이상이면 null), 정의한 이름(식별자가 아니거나 default 면 null)]
    // __index · __call · __type 같은 TS 속 이름(색인 서명 · 호출 서명 · 이름 없는 형)은 쓴 자리 글자로 둔다
    const okName = n => typeof n === 'string' && n !== 'default' && !n.startsWith('__') && /^[A-Za-z_$][\w$]*$/.test(n) ? n : null;
    const declOf = sym => {
      if (sym && (sym.flags & SymbolFlags.Alias)) { try { sym = checker.getAliasedSymbol(sym); } catch { return [null, null]; } }
      const fs_ = new Set((sym && sym.declarations || []).map(d => d.path));
      const proj_ = [...fs_].filter(inProj);
      if (!fs_.size) return [null, null];
      return [proj_.length === 1 ? proj_[0] : (proj_.length === 0 ? '' : null), okName(sym.name)]; // '' = 프로젝트 밖(표준 · 바깥 꾸러미)
    };
    const got = new Map();
    for (const [f, ss] of byFile) {
      const abs = path.join(root, f), out = [];
      const syms = checker.getSymbolAtPosition(abs, ss.map(s => s.pos)); stats.asked += ss.length;
      const text = fs.readFileSync(abs, 'utf8'); const recv = [];
      for (let i = 0; i < ss.length; i++) {
        const [df, nm] = declOf(syms[i]);
        if (df === null && syms[i]) stats.multi++;
        if (!df) continue;
        // pos = TS getStart(UTF-16 색인). 앞이 '.' 이면 r.maps.map() 의 maps 처럼 칸이라 받는 쪽 이름이 아니다.
        const m = ss[i].k === 'jsx' ? null : /(?<![\w$.])([A-Za-z_$][\w$]*)\s*\??\.\s*$/.exec(text.slice(Math.max(0, ss[i].pos - 200), ss[i].pos));
        if (m && m[1] !== 'this' && m[1] !== 'super') recv.push({ i, name: m[1], pos: ss[i].pos - m[0].length });
        if (df === abs) continue;
        stats.hit++; out.push([f, ss[i].line, path.relative(root, df), nm || ss[i].name, ss[i].k || 'call'].join('\t'));
      }
      if (recv.length) {
        const rs = checker.getSymbolAtPosition(abs, recv.map(r => r.pos));
        // 줄은 받는 쪽 이름이 있는 줄 — `api\n  .me()` 처럼 부름이 다음 줄로 넘어가도 api 가 적힌 줄(부름 줄이 아님)
        const starts = [0];
        for (let j = text.indexOf('\n'); j >= 0; j = text.indexOf('\n', j + 1)) starts.push(j + 1);
        const lineAt = p => { let lo = 0, hi = starts.length - 1; while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (starts[mid] <= p) lo = mid; else hi = mid - 1; } return lo + 1; };
        for (let k = 0; k < recv.length; k++) {
          const [df, nm] = declOf(rs[k]); if (!df || df === abs) continue;
          stats.nrecv++; out.push([f, lineAt(recv[k].pos), path.relative(root, df), nm || recv[k].name, 'recv'].join('\t'));
        }
      }
      got.set(f, out);
    }
    return got;
  };
  // 고친 · 새 · 지운 파일(절대 경로)을 알리고 새 스냅숏으로 — 앞 스냅숏은 버린다
  const update = (changed, created = [], deleted = []) => {
    const old = snap;
    dirs.clear();
    snap = api.updateSnapshot({ fileChanges: { changed, created, deleted } });
    old.dispose();
  };
  // 이 설정의 tsgo 프로그램에 든 파일들(절대 경로) — 그 가운데 하나가 바뀌어야 이 설정의 답이 달라질 수 있다
  const programFiles = () => snap.getProject(cfgPath).program.getSourceFileNames();
  return { ask, update, nProg, stats, programFiles, close: () => api.close() };
}

// 미해결 지점 줄들 → 파일 → 지점들(처음 나온 차례)
export const groupSites = lines => {
  const byFile = new Map();
  for (const l of lines) { if (!l) continue; const s = JSON.parse(l); if (!byFile.has(s.f)) byFile.set(s.f, []); byFile.get(s.f).push(s); }
  return byFile;
};

// 직접 돌렸는가 — 실제 경로끼리 견준다. node 는 모듈 주소는 바로가기를 푼 경로로, argv[1] 은 준 경로로 주므로
// 글자로 견주면 읽개 폴더가 바로가기일 때 본문이 아무 일 없이 건너뛰어진다
if (process.argv[1] && fs.realpathSync(process.argv[1]) === fs.realpathSync(fileURLToPath(import.meta.url))) {
  const [rootArg, cfgName, unresPath, outPath] = process.argv.slice(2);
  const root = path.resolve(rootArg), cfgPath = path.join(root, cfgName);
  const t0 = Date.now();
  const byFile = groupSites(fs.readFileSync(unresPath, 'utf8').split('\n'));
  const eng = createEngine(root, cfgPath);
  const t1 = Date.now();
  const got = eng.ask(byFile);
  const t2 = Date.now();
  eng.close();
  const out = [...got.values()].flat();
  fs.writeFileSync(outPath, out.length ? out.join('\n') + '\n' : '');
  const s = eng.stats;
  console.error(`tsgo(${cfgName}): 프로그램 파일 ${eng.nProg} · 물은 지점 ${s.asked} · 프로젝트로 풀림 ${s.hit} · 받는 쪽 ${s.nrecv} · 여러 파일 선언이라 버림 ${s.multi} · 시작 ${(t1 - t0) / 1000}초 · 묻기 ${(t2 - t1) / 1000}초`);
}
