# code-lanes 파이썬 읽개 — 문법 읽기(ast) 먼저, 타입 엔진(ty 서버)은 문법이 못 푼 부름에만 묻는다.
#   1. 문법: import 로 묶인 이름 부름 f(...) · 클래스 C(...) · 모듈.속성(...) · 패키지 __init__ 다시 내보내기 따라가기
#            · 가져온 클래스의 C.m(...) (클래스 몸에 m 이 직접 있을 때만)
#   2. 엔진: 문법이 못 푼 obj.m() · self.m() · super().m() · f().m() · 지역 변수 부르기 자리마다 ty 에 정의를 묻는다.
#            한 번만 `h = x.attr` 로 묶인 지역 이름 부르기(h(...) · @h(...))는 오른쪽 attr 자리를 묻는다.
#            프로젝트 어디에서도 묶이지 않은 이름 · 지역 이름 부르기는 묻지 않는다(답이 프로젝트의 다른 파일로 갈 수 없다).
#            답이 프로젝트 안 서로 다른 정의 둘 이상이면 그 자리는 버린다(규칙 D — 짐작으로 긋지 않음).
#   3. import 줄: 가져와 파일 안에서 쓰는 이름(except 절에만 쓰는 오류 클래스 포함)은 그 이름을 정의한 파일로 잇는다
#            (패키지 __init__ 의 다시 내보내기를 따라감 — 못 따라가면 그 모듈 파일).
# 쓰는 법: python3 -I pysites.py <소스 뿌리> <출력.tsv> [--files <파일 목록>] [--ty <ty 실행 파일>]
#   --files: 읽을 파일(뿌리 기준, 줄마다 하나 — code-lanesd 가 git 이 아는 .py 를 넘김). 없으면 폴더를 훑는다.
#   --ty   : 없으면 문법 + import 줄만 내고, 묻지 못한 자리 수를 알린다.
# 출력 TSV: 쓴파일 \t 줄 \t 정의파일 \t 이름 \t call|import [\t 정의 줄]   (줄은 1부터, 이름은 정의의 이름 — 별칭 아님)
#   정의 줄은 그 파일에 같은 이름의 def · class 가 둘 이상이고(Store.save · Cache.save) 어느 것인지 알 때만 적는다
# 표준 오류: 마지막에 요약 한 줄, 답이 모자란 까닭은 "알림: " 으로 시작하는 줄.
# 표준 라이브러리만 쓴다(Python 3.8 이상).
import ast, collections, os, pickle, re, sys, json, threading, time, sysconfig
# subprocess · urllib.parse 는 ty 에 물을 때만 쓴다 — 쓰는 자리에서 불러, ty 가 없거나 물을 곳이 없는 저장소의 읽개가 그만큼(약 1MB) 덜 쥔다

SKIP_DIRS = {'.git', '__pycache__', 'node_modules', '.venv', 'venv', '.tox', 'site-packages', '.mypy_cache', '.pytest_cache', '.ruff_cache'}
BUILTINS = set(dir(__builtins__)) if not isinstance(__builtins__, dict) else set(__builtins__)
# 읽개는 -S 로 띄운다(프로젝트 venv 의 시작 코드를 안 돌리게) — site 가 더해 주던 이름이 빠지지 않게 넣어 둔다
BUILTINS |= {'copyright', 'credits', 'exit', 'help', 'license', 'quit'}


def stdlib_names():
    names = set(sys.builtin_module_names)
    names.update(getattr(sys, 'stdlib_module_names', ()))
    d = sysconfig.get_paths().get('stdlib')
    if d and os.path.isdir(d):
        for f in os.listdir(d):
            if f.endswith('.py'):
                names.add(f[:-3])
            elif os.path.isdir(os.path.join(d, f)) and f.isidentifier():
                names.add(f)
    names.discard('site-packages')
    return names


STDLIB = stdlib_names()
HERE = os.path.dirname(os.path.abspath(__file__))
# 새 방식(CODE_LANES_WITHIN = 프로젝트 뿌리)이면 그 밖을 가리키는 링크는 프로젝트 파일이 아니다. 없으면(옛 방식) 예전처럼 따라가 읽는다
WITHIN = os.path.realpath(os.environ['CODE_LANES_WITHIN']) if os.environ.get('CODE_LANES_WITHIN') else None


def leaves(path):
    return WITHIN is not None and not os.path.realpath(path).startswith(WITHIN.rstrip(os.sep) + os.sep)


def list_files(root):
    out = []
    for d, ds, fs in os.walk(root):
        ds[:] = sorted(x for x in ds if x not in SKIP_DIRS and not x.startswith('.'))
        for f in sorted(fs):
            if f.endswith('.py') and not leaves(os.path.join(d, f)):
                out.append(os.path.relpath(os.path.join(d, f), root).replace(os.sep, '/'))
    return out


class Mod:
    """한 파일: 모듈 수준 묶음(이름 → [묶음]) 과 클래스 몸."""
    def __init__(self, rel, tree, text):
        self.rel, self.tree, self.text = rel, tree, text
        self.dir = rel.split('/')[:-1]
        self.is_pkg = rel.endswith('/__init__.py') or rel == '__init__.py'
        self.binds = {}      # 이름 → 묶음 목록
        self.stars = []      # from X import * 의 X (ImportFrom 노드)
        self.all = None
        self.bound = None    # 이 파일에서 무엇인가를 묶는 이름 — scan 이 채운다
        self.used = None     # 읽는 이름(Name Load) — import_rows 가 한 번 쓰고 버린다
        self.imports = None  # import · from … import 줄(ast.walk 차례)
        self.twins = None    # 이 파일에 둘 이상 있는 이름의 줄(twin_lines) — alone_at 이 채운다
        collect_binds(tree.body, self.binds, self.stars, self)


def scan(m):
    """파일 나무를 한 번만 걸어 셋을 함께 모은다(따로 걸으면 큰 저장소에서 문법 단계가 몇 초 늘어남):
    bound = 무엇인가를 묶는 이름(def · class · 대입 대상 · x.attr = · 매개변수 · 가져온 이름),
    used = 읽는 이름(Name Load), imports = import · from … import 줄(ast.walk 차례)."""
    if m.bound is None:
        bound, used, imports = set(), set(), []
        for n in ast.walk(m.tree):
            if isinstance(n, ast.Name):
                if isinstance(n.ctx, ast.Load):
                    used.add(n.id)
                else:
                    bound.add(n.id)
            elif isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
                bound.add(n.name)
            elif isinstance(n, ast.Attribute):
                if isinstance(n.ctx, (ast.Store, ast.Del)):
                    bound.add(n.attr)
            elif isinstance(n, ast.arg):
                bound.add(n.arg)
            elif isinstance(n, (ast.Import, ast.ImportFrom)):
                imports.append(n)
            elif isinstance(n, ast.alias):
                bound.add(n.asname or n.name.split('.')[0])
                bound.add(n.name.split('.')[-1])
        m.bound, m.used, m.imports = bound, used, imports
    return m


def bound_names(m):
    """이 파일에서 무엇인가를 묶는 이름 — scan 참고."""
    return scan(m).bound


def worth_asking(site, names):
    """ty 에 물어 다른 파일의 프로젝트 정의가 나올 수 있는 지점만: 지역 이름 부름(h(...))의 정의는 늘 이 파일의 묶음이라 묻지 않고,
    프로젝트 어디에서도 묶이지 않은 이름(x.append · self.assertEqual …)은 프로젝트 정의로 갈 수 없어 묻지 않는다."""
    return site['cat'] != 'name_local' and site['name'] in names


def add(binds, name, b):
    binds.setdefault(name, []).append(b)


def target_names(t, out):
    if isinstance(t, ast.Name):
        out.append(t.id)
    elif isinstance(t, (ast.Tuple, ast.List)):
        for e in t.elts:
            target_names(e, out)
    elif isinstance(t, ast.Starred):
        target_names(t.value, out)


def collect_binds(body, binds, stars, mod):
    """모듈(또는 함수) 몸의 묶음. def/class 안으로는 들어가지 않는다(그 둘은 묶음 하나)."""
    for st in body:
        for node in walk_stmt(st):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                add(binds, node.name, ('def', node, 'func'))
            elif isinstance(node, ast.ClassDef):
                add(binds, node.name, ('def', node, 'class'))
            elif isinstance(node, ast.Import):
                for a in node.names:
                    if a.asname:
                        add(binds, a.asname, ('imod', a.name, node))
                    else:
                        add(binds, a.name.split('.')[0], ('imod', a.name.split('.')[0], node))
            elif isinstance(node, ast.ImportFrom):
                for a in node.names:
                    if a.name == '*':
                        stars.append(node)
                    else:
                        add(binds, a.asname or a.name, ('ifrom', node, a.name))
            elif isinstance(node, (ast.Assign, ast.AnnAssign, ast.AugAssign)):
                ts = node.targets if isinstance(node, ast.Assign) else [node.target]
                names = []
                for t in ts:
                    target_names(t, names)
                for n in names:
                    if isinstance(node, ast.AnnAssign) and node.value is None:
                        add(binds, n, ('ann', node))
                    else:
                        add(binds, n, ('var', node))
                if mod is not None and isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == '__all__' for t in node.targets):
                    try:
                        mod.all = [x for x in ast.literal_eval(node.value) if isinstance(x, str)]
                    except Exception:
                        pass
            elif isinstance(node, (ast.For, ast.AsyncFor)):
                names = []
                target_names(node.target, names)
                for n in names:
                    add(binds, n, ('var', node))
            elif isinstance(node, (ast.With, ast.AsyncWith)):
                for it in node.items:
                    if it.optional_vars is not None:
                        names = []
                        target_names(it.optional_vars, names)
                        for n in names:
                            add(binds, n, ('var', node))
            elif isinstance(node, ast.ExceptHandler) and node.name:
                add(binds, node.name, ('var', node))
            elif isinstance(node, ast.NamedExpr):
                add(binds, node.target.id, ('var', node))
            elif isinstance(node, ast.Global) or isinstance(node, ast.Nonlocal):
                for n in node.names:
                    add(binds, n, ('decl', node))
            elif isinstance(node, ast.Delete):
                for t in node.targets:
                    names = []
                    target_names(t, names)
                    for n in names:
                        add(binds, n, ('var', node))
            elif hasattr(ast, 'MatchAs') and isinstance(node, (ast.MatchAs, ast.MatchStar)) and node.name:
                add(binds, node.name, ('var', node))
            elif hasattr(ast, 'MatchMapping') and isinstance(node, ast.MatchMapping) and node.rest:
                add(binds, node.rest, ('var', node))


def walk_stmt(st):
    """문 하나 안의 노드. 함수/클래스/람다/컴프리헨션 몸으로는 내려가지 않는다(그 이름 자체는 낸다)."""
    stack = [st]
    while stack:
        n = stack.pop()
        yield n
        if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            # 장식자 · 기본값 · 밑 클래스는 바깥 범위에서 평가된다
            for d in n.decorator_list:
                stack.append(d)
            if isinstance(n, ast.ClassDef):
                stack.extend(n.bases)
                stack.extend(k.value for k in n.keywords)
            else:
                stack.extend(x for x in n.args.defaults)
                stack.extend(x for x in n.args.kw_defaults if x is not None)
            continue
        if isinstance(n, (ast.Lambda, ast.ListComp, ast.SetComp, ast.DictComp, ast.GeneratorExp)):
            if isinstance(n, ast.Lambda):
                continue
            # 컴프리헨션: := 는 바깥으로 새지만 드물다 — 첫 iter 만 바깥에서 평가
            stack.append(n.generators[0].iter)
            continue
        stack.extend(ast.iter_child_nodes(n))


def func_locals(fn):
    """함수 범위의 묶음(매개변수 포함)."""
    binds, stars = {}, []
    a = fn.args
    for p in list(getattr(a, 'posonlyargs', [])) + list(a.args) + list(a.kwonlyargs):
        add(binds, p.arg, ('param', p))
    if a.vararg:
        add(binds, a.vararg.arg, ('param', a.vararg))
    if a.kwarg:
        add(binds, a.kwarg.arg, ('param', a.kwarg))
    body = fn.body if isinstance(fn.body, list) else [ast.Expr(fn.body)]
    collect_binds(body, binds, stars, None)
    for s in stars:
        add(binds, '*', ('star', s))
    return binds


AMB = ('amb',)   # 여러 뿌리에서 서로 다른 모듈이 맞음 — 어느 것인지 실행 환경에 달려 짐작하지 않는다


class Project:
    def __init__(self, root, files=None, cache=None):
        self.root = root
        self.cache = cache   # 띄워 둔 읽개(pyresident.py): 파일 → ((바뀐 시각 ns, 크기), Mod|None, 못 읽은 까닭|None)
        self.files = files if files is not None else list_files(root)
        self.fileset = set(self.files)
        self.dirs = set()
        for f in self.files:
            parts = f.split('/')[:-1]
            for k in range(1, len(parts) + 1):
                self.dirs.add('/'.join(parts[:k]))
        self.mods, self.bad = {}, []
        self.extra = {}         # 맨 위 이름 → 그것을 내는 import 뿌리(pyroots.py) — find_abs 가 저장소 뿌리 · 위 폴더에서 못 찾을 때만 본다
        self.seen = None        # 파일 하나를 걷는 동안 들여다본 파일들(띄워 둔 읽개가 다시 걸을 파일을 고를 때 쓴다)
        self.reparsed = set()   # 앞 파싱을 못 쓰고 새로 읽은 파일
        self.stats = {'ambiguous_import': 0}
        self.twins = {}    # 파일 → 같은 이름이 둘 이상인 def · class 의 줄(alone_at)
        self.amb = set()   # (가져오는 파일, 모듈) — 뿌리마다 다른 파일이 맞아 문법으로는 고르지 않은 것
        # 프로젝트 안 어디서든 맨 앞 이름이 될 수 있는 것(폴더 · 파일 이름) — 이것과 다르면 바깥 패키지
        self.top_names = set()
        for f in self.files:
            for part in f.split('/'):
                self.top_names.add(part[:-3] if part.endswith('.py') else part)

    def mod(self, rel):
        if self.seen is not None:
            self.seen.add(rel)
        if rel not in self.mods:
            path, stamp, bad = os.path.join(self.root, rel), None, None
            if self.cache is not None:
                try:
                    st = os.stat(path)
                    stamp = (st.st_mtime_ns, st.st_size)
                except OSError:
                    stamp = None
                hit = self.cache.get(rel)
                if hit is not None and stamp is not None and hit[0] == stamp:   # 바뀌지 않은 파일 — 앞 파싱(Mod 는 만든 뒤 바뀌지 않는다)
                    self.mods[rel] = hit[1]
                    if hit[2]:
                        self.bad.append(hit[2])
                    return self.mods[rel]
            self.reparsed.add(rel)
            try:
                if leaves(path):   # 목록을 만든 뒤에 밖을 가리키는 링크로 바뀐 파일
                    raise OSError('outside the project')
                # utf-8-sig: 첫 줄의 BOM 을 떼야 ast 가 읽는다
                text = open(path, encoding='utf-8-sig', errors='replace').read()
                self.mods[rel] = Mod(rel, ast.parse(text, rel), text)
            except (SyntaxError, ValueError, RecursionError, OSError) as e:
                bad = (rel, type(e).__name__ + ': ' + str(e)[:120])
                self.bad.append(bad)
                self.mods[rel] = None
            if self.cache is not None and stamp is not None:
                self.cache[rel] = (stamp, self.mods[rel], bad)
        return self.mods[rel]

    def alone_at(self, rel, name, line, lines=None):
        """line 이 rel 의 def · class name 의 자리이고, 그 파일에 같은 이름이 둘 이상이면 그 줄 — 어느 것인지 적어야 할 때. 아니면 None.
        lines: 그 파일의 줄들 — 파싱해 둔 파일(self.mods)이면 없어도 된다.
        한 자리(같은 클래스 · 같은 모듈)에서 거듭 정의한 것(@overload · @x.setter · if/else)은 줄을 골라 적지 않는다."""
        if rel not in self.twins:
            m = self.mods.get(rel)
            if m is None:
                self.twins[rel] = twin_lines(lines)
            else:   # 띄워 둔 읽개는 안 바뀐 파일의 Mod 를 차례마다 다시 쓴다 — 고칠 때마다 과녁 파일을 모두 다시 훑지 않는다(14만 줄에 0.16초)
                if m.twins is None:
                    m.twins = twin_lines(m.text.split('\n'))
                self.twins[rel] = m.twins
        return line if line in self.twins[rel].get(name, ()) else None

    # ---- 모듈 찾기 ----
    def find_at(self, base_parts, parts):
        """base 폴더 아래 parts 모듈: 패키지 __init__ · 파일 · 이름공간 폴더(CPython 이 찾는 차례)."""
        p = '/'.join(base_parts + parts)
        if p + '/__init__.py' in self.fileset:
            return ('file', p + '/__init__.py')
        if p + '.py' in self.fileset:
            return ('file', p + '.py')
        if p in self.dirs:
            return ('ns', p)
        return None

    def find_abs(self, importer, dotted):
        """절대 import: 저장소 뿌리 · 가져오는 파일 위 폴더들을 뿌리로 시험하고, 하나도 없을 때만 알아낸 import 뿌리(self.extra)를 본다.
        맞는 파일이 서로 다르면 AMB(어느 것이 sys.path 앞인지 모름 — 엔진에 맡긴다)."""
        parts = dotted.split('.')
        hit = self.find_at([], parts)
        if not hit and parts[0] in STDLIB:
            return None
        d = importer.split('/')[:-1]
        hits = [hit] if hit else []
        for k in range(len(d), 0, -1):
            h = self.find_at(d[:k], parts)
            if h and h not in hits:
                hits.append(h)
        if not hits and parts[0] in self.extra:
            h = self.find_at(self.extra[parts[0]].split('/'), parts)
            if h:
                hits.append(h)
        files = [h for h in hits if h[0] == 'file']
        if len(files) > 1:
            self.amb.add((importer, dotted))
            return AMB
        if files:
            return files[0]
        return hits[0] if hits else None

    def find_rel(self, importer, level, dotted):
        d = importer.split('/')[:-1]
        if level - 1 > len(d):
            return None
        base = d[:len(d) - (level - 1)]
        parts = dotted.split('.') if dotted else []
        if not parts:
            p = '/'.join(base)
            if (p + '/__init__.py' if p else '__init__.py') in self.fileset:
                return ('file', (p + '/__init__.py') if p else '__init__.py')
            return ('ns', p) if p in self.dirs or not p else None
        return self.find_at(base, parts)

    def sub(self, modhit, name):
        """패키지(파일 __init__ 또는 이름공간) 아래 하위 모듈."""
        kind, p = modhit
        if kind == 'file':
            if not p.endswith('__init__.py'):
                return None
            base = p[:-len('__init__.py')].rstrip('/')
        else:
            base = p
        return self.find_at(base.split('/') if base else [], [name])

    # ---- 이름 풀기 ----
    def import_from_target(self, mod_rel, node):
        if node.level:
            return self.find_rel(mod_rel, node.level, node.module or '')
        return self.find_abs(mod_rel, node.module) if node.module else None

    def bind_value(self, mod_rel, b, depth):
        """묶음 하나 → ('module', hit) | ('def', file, name, kind, node) | ('var', file, name) | None."""
        if depth > 25:
            return None
        k = b[0]
        if k == 'def':
            return ('def', mod_rel, b[1].name, b[2], b[1])
        if k == 'var':
            return ('var', mod_rel, None)
        if k == 'imod':
            hit = self.find_abs(mod_rel, b[1])
            if hit is AMB:
                return None
            return ('module', hit) if hit else ('external',)
        if k == 'ifrom':
            node, name = b[1], b[2]
            mh = self.import_from_target(mod_rel, node)
            if mh is AMB:
                return None
            if not mh:
                if node.level == 0 and node.module and node.module.split('.')[0] not in self.top_names:
                    return ('external',)
                return None
            if mh == ('file', mod_rel):
                sh = self.sub(mh, name)
                return ('module', sh) if sh else None
            return self.member_of_module(mh, name, depth + 1)
        return None

    def member_of_module(self, mh, name, depth=0, seen=None):
        """모듈 mh 의 속성 name: 모듈 안 묶음 → 다시 내보내기 따라감 · 없으면 하위 모듈."""
        if depth > 25:
            return None
        kind, p = mh
        if kind == 'file':
            m = self.mod(p)
            if m is None:
                return None
            bs = m.binds.get(name)
            if bs:
                vals = []
                for b in bs:
                    if b[0] in ('ann', 'decl'):
                        continue
                    vals.append(self.bind_value(p, b, depth + 1))
                vals = [v for v in vals]
                if not vals:
                    return None
                if any(v is None for v in vals):
                    return None
                keys = {self.key(v) for v in vals}
                if len(keys) == 1:
                    v = vals[-1]
                    if v[0] == 'var':   # 이 모듈의 변수면 이 파일, 다시 내보낸 변수면 정의한 파일(덮어쓰지 않음)
                        return ('var', v[1] or p, v[2] or name)
                    return v
                # 같은 파일 안의 여러 정의(조건부 def 등)는 파일이 같으면 받아 준다
                if all(v[0] in ('def', 'var') and v[1] == p for v in vals):
                    return ('var', p, name)
                self.stats['ambiguous_import'] += 1
                return None
            # from X import * 로 들어온 것
            seen = seen or set()
            if p in seen:
                return None
            seen.add(p)
            for st in m.stars:
                h = self.import_from_target(p, st)
                if h is AMB:
                    return None
                if h:
                    sm = self.mod(h[1]) if h[0] == 'file' else None
                    if sm is not None:
                        public = sm.all if sm.all is not None else [n for n in sm.binds if not n.startswith('_')]
                        if name in public:
                            return self.member_of_module(h, name, depth + 1, seen)
        sh = self.sub(mh, name)
        if sh:
            return ('module', sh)
        return None

    def key(self, v):
        if v[0] == 'module':
            return ('module', v[1])
        if v[0] == 'def':
            return ('def', v[1], v[2])
        if v[0] == 'external':
            return ('external',)
        return ('var', v[1], v[2])

    # ---- 클래스 멤버 ----
    def class_body_has(self, cnode, attr):
        """클래스 몸(메서드 · 클래스 변수)이나 메서드 안 self.attr = … 에 attr 이 있는가."""
        for st in cnode.body:
            for node in walk_stmt(st):
                if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)) and node.name == attr:
                    return node
                if isinstance(node, (ast.Assign, ast.AnnAssign)):
                    ts = node.targets if isinstance(node, ast.Assign) else [node.target]
                    names = []
                    for t in ts:
                        target_names(t, names)
                    if attr in names:
                        return node
            if isinstance(st, (ast.FunctionDef, ast.AsyncFunctionDef)):
                for node in ast.walk(st):
                    if isinstance(node, (ast.Assign, ast.AnnAssign, ast.AugAssign)):
                        ts = node.targets if isinstance(node, ast.Assign) else [node.target]
                        for t in ts:
                            if isinstance(t, ast.Attribute) and t.attr == attr and isinstance(t.value, ast.Name) and t.value.id == 'self':
                                return node
        return None

    def class_lookup(self, cfile, cnode, attr, inherit, depth=0):
        """('found', 값) | ('absent',) | ('unknown',). inherit 면 밑 클래스(하나뿐일 때만)까지."""
        if depth > 15:
            return ('unknown',)
        node = self.class_body_has(cnode, attr)
        if node is not None:
            return ('found', ('def', cfile, attr, 'member', node))
        if not inherit:
            return ('unknown',)
        bases = [b for b in cnode.bases if not (isinstance(b, ast.Name) and b.id == 'object')]
        if any(k.arg == 'metaclass' for k in cnode.keywords):
            return ('unknown',)
        if not bases:
            return ('unknown',) if attr.startswith('__') else ('absent',)
        if len(bases) > 1:
            return ('unknown',)
        bv = self.expr_value(cfile, bases[0], None)
        if bv is None or bv[0] != 'def' or bv[3] != 'class':
            return ('unknown',)
        return self.class_lookup(bv[1], bv[4], attr, True, depth + 1)

    def expr_value(self, mod_rel, e, scopes):
        """식의 정적 값: 모듈 · 정의(함수/클래스/변수). 모르면 None."""
        if isinstance(e, ast.Name):
            b = self.lookup(mod_rel, e.id, scopes)
            if b == 'builtin':
                return ('external',)
            if b is None or b in ('local', 'unknown'):
                return None
            return b
        if isinstance(e, ast.Attribute):
            base = self.expr_value(mod_rel, e.value, scopes)
            if base is None:
                return None
            if base[0] == 'external':
                return base
            if base[0] == 'module':
                return self.member_of_module(base[1], e.attr)
            if base[0] == 'def' and base[3] == 'class':
                r = self.class_lookup(base[1], base[4], e.attr, False)
                if r[0] == 'found':
                    return r[1]
            return None
        return None

    def lookup(self, mod_rel, name, scopes):
        """이름 → 값 | 'local' | 'builtin' | 'unknown'. scopes: 안쪽부터의 함수 범위 묶음 목록(클래스 범위 포함 가능)."""
        for i, sc in enumerate(scopes or []):
            kind, binds = sc
            if kind == 'class' and i > 0:
                continue
            bs = binds.get(name)
            if bs:
                if any(b[0] == 'decl' and isinstance(b[1], ast.Global) for b in bs):
                    break
                if any(b[0] == 'decl' for b in bs):
                    continue
                vals = []
                for b in bs:
                    if b[0] in ('imod', 'ifrom'):
                        v = self.bind_value(mod_rel, b, 0)
                        if v is None:
                            return 'unknown'
                        vals.append(v)
                    else:
                        return 'local'
                if not vals:
                    continue
                if len({self.key(v) for v in vals}) == 1:
                    return vals[-1]
                return 'unknown'
            if '*' in binds:
                return 'unknown'
        m = self.mod(mod_rel)
        bs = m.binds.get(name) if m else None
        if bs:
            v = self.member_of_module(('file', mod_rel), name)
            if v is None:
                return 'unknown'
            return v
        if m and m.stars:
            v = self.member_of_module(('file', mod_rel), name)
            if v is not None:
                return v
            return 'unknown'
        if name in BUILTINS:
            return 'builtin'
        return 'unknown'



def u16col(line_text, byte_col):
    s = line_text.encode('utf-8')[:byte_col].decode('utf-8', errors='replace')
    return len(s.encode('utf-16-le')) // 2


def name_pos(lines, func):
    """부름의 이름 글자 자리: (줄 1부터, 바이트 열, 이름)."""
    if isinstance(func, ast.Name):
        return func.lineno, func.col_offset, func.id
    if isinstance(func, ast.Attribute):
        ln = func.end_lineno
        col = func.end_col_offset - len(func.attr.encode('utf-8'))
        return ln, col, func.attr
    return None


def receiver_cat(func):
    v = func.value
    if isinstance(v, ast.Name):
        return 'self' if v.id in ('self', 'cls') else 'name'
    if isinstance(v, ast.Call):
        if isinstance(v.func, ast.Name) and v.func.id == 'super':
            return 'super'
        return 'call'
    if isinstance(v, ast.Attribute):
        r = v
        while isinstance(r, ast.Attribute):
            r = r.value
        if isinstance(r, ast.Name) and r.id in ('self', 'cls'):
            return 'self_attr'
        return 'attr'
    if isinstance(v, (ast.Constant, ast.JoinedStr, ast.List, ast.Dict, ast.Set, ast.Tuple, ast.ListComp, ast.DictComp, ast.SetComp)):
        return 'literal'
    return 'other'


class Walker:
    def __init__(self, proj, mod, plus):
        self.p, self.m, self.plus = proj, mod, plus
        self.lines = mod.text.split('\n')
        self.rows, self.sites = [], []
        self.cnt = {}

    def bump(self, k):
        self.cnt[k] = self.cnt.get(k, 0) + 1

    def run(self):
        self.visit_body(self.m.tree, [], None)

    def visit_body(self, node, scopes, cls):
        for child in ast.iter_child_nodes(node):
            self.visit(child, scopes, cls)

    def visit(self, node, scopes, cls):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.Lambda)):
            # 장식자 · 기본값은 바깥 범위
            if not isinstance(node, ast.Lambda):
                for d in node.decorator_list:
                    self.visit(d, scopes, cls)
                if node.returns:
                    self.visit(node.returns, scopes, cls)
            for d in node.args.defaults:
                self.visit(d, scopes, cls)
            for d in node.args.kw_defaults:
                if d is not None:
                    self.visit(d, scopes, cls)
            inner = [('func', func_locals(node))] + scopes
            body = node.body if isinstance(node.body, list) else [node.body]
            for st in body:
                self.visit(st, inner, cls if not isinstance(node, ast.Lambda) else cls)
            return
        if isinstance(node, ast.ClassDef):
            for d in node.decorator_list:
                self.visit(d, scopes, cls)
            for b in node.bases:
                self.visit(b, scopes, cls)
            for k in node.keywords:
                self.visit(k.value, scopes, cls)
            cb = {}
            collect_binds(node.body, cb, [], None)
            inner = [('class', cb)] + scopes
            for st in node.body:
                self.visit(st, inner, (self.m.rel, node, scopes))
            return
        if isinstance(node, (ast.ListComp, ast.SetComp, ast.DictComp, ast.GeneratorExp)):
            cb = {}
            for g in node.generators:
                names = []
                target_names(g.target, names)
                for n in names:
                    add(cb, n, ('var', g))
            inner = [('func', cb)] + scopes
            self.visit(node.generators[0].iter, scopes, cls)
            for i, g in enumerate(node.generators):
                if i:
                    self.visit(g.iter, inner, cls)
                for c in g.ifs:
                    self.visit(c, inner, cls)
            for part in ('elt', 'key', 'value'):
                if hasattr(node, part):
                    self.visit(getattr(node, part), inner, cls)
            return
        if isinstance(node, ast.Call):
            self.on_call(node, scopes, cls)
        self.visit_body(node, scopes, cls)

    def emit(self, line, deffile, name, node=None):
        at = None
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            at = self.p.alone_at(deffile, name, node.lineno) if self.p.mods.get(deffile) is not None else None
        self.rows.append(call_row(self.m.rel, line, deffile, name, at))

    def site(self, node, cat, resolved, at=None):
        """물어볼 지점. at: 묻는 자리를 부른 이름 대신 이 식(별칭의 오른쪽)에 두고, 선의 줄은 부른 줄(call)로 남긴다."""
        pos = name_pos(self.lines, node.func)
        if pos is None:
            return
        call_ln = pos[0]
        if at is not None:
            pos = name_pos(self.lines, at)
            if pos is None:
                return
        ln, bcol, nm = pos
        lt = self.lines[ln - 1] if 0 < ln <= len(self.lines) else ''
        self.sites.append({'file': self.m.rel, 'line': ln, 'col': u16col(lt, bcol), 'ccol': len(lt.encode('utf-8')[:bcol].decode('utf-8', 'replace')), 'name': nm, 'cat': cat, 'ast': resolved, 'call': call_ln})

    def alias_rhs(self, name, scopes):
        """함수 범위에서 꼭 한 번 `name = x.attr` · `name = f` 로 묶인 지역 이름의 오른쪽 식(그 밖은 None)."""
        for i, (kind, binds) in enumerate(scopes or []):
            if kind == 'class' and i > 0:
                continue
            bs = binds.get(name)
            if not bs:
                continue
            st = bs[0][1] if len(bs) == 1 and bs[0][0] == 'var' else None
            if isinstance(st, ast.Assign) and len(st.targets) == 1 and isinstance(st.targets[0], ast.Name) and isinstance(st.value, (ast.Attribute, ast.Name)):
                return st.value
            return None
        return None

    def on_call(self, node, scopes, cls):
        f = node.func
        if isinstance(f, ast.Name):
            v = self.p.lookup(self.m.rel, f.id, scopes)
            if v == 'builtin' or (isinstance(v, tuple) and v[0] == 'external'):
                self.bump('external')
                return
            if v in ('local', 'unknown') or v is None:
                rhs = self.alias_rhs(f.id, scopes) if v == 'local' else None
                if isinstance(rhs, ast.Name):
                    v2 = self.p.lookup(self.m.rel, rhs.id, scopes)
                    if v2 == 'builtin' or (isinstance(v2, tuple) and v2[0] == 'external'):
                        self.bump('external')
                        return
                    if isinstance(v2, tuple) and v2[0] in ('def', 'var'):
                        self.resolved(node, v2, 'alias_name')
                        return
                elif isinstance(rhs, ast.Attribute):
                    # `h = kb.add` 뒤 `h(...)` · `@h(...)`: ty 에 h 를 물으면 대입 줄이 오므로 오른쪽 kb.add 의 add 자리를 묻는다
                    self.bump('alias_attr')
                    self.site(node, 'alias_attr', None, at=rhs)
                    return
                self.bump('name_unresolved')
                self.site(node, 'name_local', None)
                return
            self.resolved(node, v, 'name')
            return
        if isinstance(f, ast.Attribute):
            base = self.p.expr_value(self.m.rel, f.value, scopes)
            if base is not None and base[0] == 'external':
                self.bump('external')
                return
            if base is not None and base[0] == 'module':
                v = self.p.member_of_module(base[1], f.attr)
                if v is None:
                    self.bump('module_attr_unresolved')
                    self.site(node, 'module_attr', None)
                    return
                if v[0] == 'external':
                    self.bump('external')
                    return
                self.resolved(node, v, 'module_attr')
                return
            if base is not None and base[0] == 'def' and base[3] == 'class':
                r = self.p.class_lookup(base[1], base[4], f.attr, self.plus)
                if r[0] == 'found':
                    self.resolved(node, r[1], 'class_attr')
                    return
                self.bump('class_attr_unresolved')
                self.site(node, 'class_attr', None)
                return
            if base is not None:
                self.bump('attr_of_value')
                self.site(node, 'attr_of_value', None)
                return
            cat = receiver_cat(f)
            if cat == 'literal':
                self.bump('literal')
                return
            if self.plus and cls is not None and cat in ('self', 'super'):
                r = self.self_method(node, f, cat, cls, scopes)
                if r is not None:
                    self.resolved(node, r, 'plus_' + cat)
                    return
            self.bump('obj_' + cat)
            self.site(node, 'obj_' + cat, None)
            return
        self.bump('dynamic')

    def self_method(self, node, f, cat, cls, scopes):
        crel, cnode, outer = cls
        if cat == 'self':
            # self/cls 가 이 메서드의 첫 매개변수일 때만(중첩 함수 안이 아님)
            if not scopes or scopes[0][0] != 'func':
                return None
            fb = scopes[0][1].get(f.value.id) or []
            if not (len(fb) == 1 and fb[0][0] == 'param'):
                return None
            r = self.p.class_lookup(crel, cnode, f.attr, True)
        else:
            if node.func.value.args:
                return None
            bases = [b for b in cnode.bases if not (isinstance(b, ast.Name) and b.id == 'object')]
            if len(bases) != 1:
                return None
            bv = self.p.expr_value(crel, bases[0], outer)
            if bv is None or bv[0] != 'def' or bv[3] != 'class':
                return None
            r = self.p.class_lookup(bv[1], bv[4], f.attr, True)
        return r[1] if r[0] == 'found' else None

    def resolved(self, node, v, cat):
        pos = name_pos(self.lines, node.func)
        if v[0] == 'module':
            self.bump('call_module?')
            return
        if v[0] == 'def':
            deffile, name = v[1], v[2]
        elif v[0] == 'var':
            deffile, name = v[1], v[2] or pos[2]
        else:
            return
        self.bump('resolved_' + cat + ('_same' if deffile == self.m.rel else '_cross'))
        self.emit(pos[0], deffile, name, v[4] if v[0] == 'def' else None)
        self.site(node, cat, [deffile, name])




# ---- import 줄 ----
def import_rows(p, m):
    """import 줄 → 그 이름을 정의한 파일(패키지 __init__ 의 다시 내보내기를 따라감, 이름은 정의의 이름) · 하위 모듈이면
    그 파일 · 못 따라가면 그 모듈 파일. 이 파일에서 읽는 이름은 'import'(지도 선), 안 읽는 이름(다시 내보내기 · 글로 적은
    타입 주석 · from x import *)은 'use'(지도 선이 아니라 파일 사이 수만)."""
    used = scan(m).used
    if used is None:   # 앞에서 한 번 쓰고 버림(메모리) — 띄워 둔 읽개가 다시 걸을 때만 다시 센다
        used = {n.id for n in ast.walk(m.tree) if isinstance(n, ast.Name) and isinstance(n.ctx, ast.Load)}
    m.used = None
    rows = []
    for n in m.imports:
        if isinstance(n, ast.Import):
            for a in n.names:
                kind = 'import' if (a.asname or a.name.split('.')[0]) in used else 'use'
                h = p.find_abs(m.rel, a.name)
                if h and h is not AMB and h[0] == 'file' and h[1] != m.rel:
                    rows.append((m.rel, n.lineno, h[1], a.name, kind))
        elif isinstance(n, ast.ImportFrom):
            mh = p.import_from_target(m.rel, n)
            if not mh or mh is AMB:
                continue
            for a in n.names:
                if a.name == '*':
                    if mh[0] == 'file' and mh[1] != m.rel:
                        rows.append((m.rel, n.lineno, mh[1], '*', 'use'))
                    continue
                kind = 'import' if (a.asname or a.name) in used else 'use'
                sh = p.sub(mh, a.name)
                t, nm = (sh[1] if sh and sh[0] == 'file' else (mh[1] if mh[0] == 'file' else None)), a.name
                if not (sh and sh[0] == 'file'):
                    v = p.member_of_module(mh, a.name)
                    if v and v[0] in ('def', 'var') and v[1]:
                        t, nm = v[1], v[2] or a.name
                    elif v and v[0] == 'module' and v[1] and v[1][0] == 'file':
                        t = v[1][1]
                if t and t != m.rel:
                    rows.append((m.rel, n.lineno, t, nm, kind))
    return rows


# ---- 타입 엔진(LSP 서버, stdio JSON-RPC) ----
IDENT = re.compile(r'[A-Za-z_\u0080-￿][A-Za-z0-9_\u0080-￿]*')
KW = re.compile(r'\s*(?:async\s+)?(?:def|class)\s+([A-Za-z_\u0080-￿][A-Za-z0-9_\u0080-￿]*)')


def u16_to_idx(s, c):
    n = 0
    for i, ch in enumerate(s):
        if n >= c:
            return i
        n += 2 if ord(ch) > 0xFFFF else 1
    return len(s)


def scratch_file():
    """ty 의 표준 오류를 받을 이름 없는 임시 파일. tempfile 은 불러오는 것만으로 읽개가 5MB 가까이 더 쥐게 한다(random → hashlib → OpenSSL) —
    그래서 O_TMPFILE 로 직접 만들고, 안 되는 곳에서만 tempfile 을 부른다."""
    flag = getattr(os, 'O_TMPFILE', 0)
    if flag:
        for d in (os.environ.get('TMPDIR') or '/tmp', '/tmp', '/var/tmp'):
            try:
                return os.fdopen(os.open(d, os.O_RDWR | flag, 0o600), 'w+b')
            except OSError:
                continue
    import tempfile
    return tempfile.TemporaryFile()


class Lsp:
    def __init__(self, cmd, root, extra=None):
        import subprocess
        self.root = root
        # 알아낸 import 뿌리는 서버가 설정을 물을 때 답으로 준다 — 저장소에 파일을 쓰지 않는다. 뿌리가 없으면 빈 답(예전과 같다)
        self.conf = {'configuration': {'environment': {'extra-paths': list(extra)}}} if extra else None
        self.log = scratch_file()
        self.proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.log, cwd=root)
        self.lock = threading.Lock()
        self.results, self.events, self.nid = {}, collections.defaultdict(threading.Event), 0
        self.uris = {}   # 파일 → 주소(물을 때마다 퍼센트 부호화를 다시 하지 않는다)
        threading.Thread(target=self.reader, daemon=True).start()

    def send(self, msg):
        self.send_many([msg])

    def send_many(self, msgs):
        """여러 메시지를 한 번에 쓰고 한 번만 비운다(메시지마다 비우면 물을 곳 수천 개가 시스템 호출 수천 번이다)."""
        out = []
        for msg in msgs:
            b = json.dumps(msg).encode('utf-8')
            out.append(b'Content-Length: %d\r\n\r\n' % len(b) + b)
        with self.lock:
            self.proc.stdin.write(b''.join(out))
            self.proc.stdin.flush()

    def reader(self):
        f = self.proc.stdout
        while True:
            hdr = {}
            while True:
                line = f.readline()
                if not line:
                    for ev in list(self.events.values()):
                        ev.set()   # 서버가 죽음 — 기다리는 쪽을 깨운다
                    return
                line = line.strip()
                if not line:
                    break
                k, _, v = line.decode('ascii', 'replace').partition(':')
                hdr[k.lower()] = v.strip()
            body = f.read(int(hdr.get('content-length', 0)))
            try:
                msg = json.loads(body)
            except ValueError:
                continue
            if 'id' in msg and 'method' in msg:
                # 서버가 묻는 것(설정 · 등록 · 진행) — 빈 답
                items = msg.get('params', {}).get('items', []) if msg['method'] == 'workspace/configuration' else None
                # 답은 딴 실이 쓴다 — 물음을 쓰던 실이 찬 파이프에 막혀 자물쇠를 쥔 채면(긴 경로 수십 개) 여기서 기다리는 동안 서버의 답을 아무도 읽지 않아 둘 다 멈춘다
                threading.Thread(target=self.reply, args=({'jsonrpc': '2.0', 'id': msg['id'], 'result': [self.conf for _ in items] if items is not None else None},), daemon=True).start()
            elif 'id' in msg:
                self.results[msg['id']] = msg
                self.events[msg['id']].set()

    def reply(self, msg):
        try:
            self.send(msg)
        except (OSError, ValueError):
            pass   # 서버가 끝났다 — 읽는 실이 알아채고 기다리는 쪽을 깨운다

    def request(self, method, params):
        i, msg = self.reserve(method, params)
        self.send(msg)
        return i

    def reserve(self, method, params):
        """요청 번호를 잡고 (번호, 보낼 메시지)를 돌려준다 — 보내는 것은 부른 쪽(request 는 바로, definitions 는 묶어서)."""
        self.nid += 1
        i = self.nid
        self.events[i]
        return i, {'jsonrpc': '2.0', 'id': i, 'method': method, 'params': params}

    def wait(self, i, timeout=120):
        if not self.events[i].wait(timeout):
            raise TimeoutError('no answer within %s s' % timeout)
        self.events.pop(i, None)
        if i not in self.results:
            raise RuntimeError('the server ended')
        return self.results.pop(i)

    def uri(self, rel):
        got = self.uris.get(rel)
        if got is None:
            import urllib.parse
            got = self.uris[rel] = 'file://' + urllib.parse.quote(os.path.join(self.root, rel))
        return got

    def start(self):
        import urllib.parse
        root_uri = 'file://' + urllib.parse.quote(self.root)
        caps = {'textDocument': {'definition': {'linkSupport': True}},
                'workspace': {'configuration': True, 'workspaceFolders': True},
                'general': {'positionEncodings': ['utf-16']}}
        r = self.wait(self.request('initialize', {'processId': os.getpid(), 'rootUri': root_uri, 'rootPath': self.root,
                                                   'workspaceFolders': [{'uri': root_uri, 'name': 'w'}], 'capabilities': caps}), 60)
        if 'error' in r:
            raise RuntimeError('initialize: %s' % r['error'])
        self.send({'jsonrpc': '2.0', 'method': 'initialized', 'params': {}})

    def definitions(self, sites, window=64, rounds=4):
        """지점마다 정의 위치 목록. 오류 답은 다음 차례에 다시 묻고, 끝내 못 받은 지점 번호들을 함께 돌려준다."""
        out = [None] * len(sites)
        todo = list(range(len(sites)))
        for _ in range(rounds):
            retry, inflight = [], collections.deque()
            it = iter(todo)

            def pump():
                batch = []
                while len(inflight) < window:
                    k = next(it, None)
                    if k is None:
                        break
                    s = sites[k]
                    i, msg = self.reserve('textDocument/definition', {
                        'textDocument': {'uri': self.uri(s['file'])},
                        'position': {'line': s['line'] - 1, 'character': s['col']}})
                    inflight.append((k, i))
                    batch.append(msg)
                if batch:
                    self.send_many(batch)   # 비운 만큼을 한 번에 채운다
            pump()
            while inflight:
                k, i = inflight.popleft()
                r = self.wait(i)
                if len(inflight) <= window // 2:
                    pump()   # 절반이 비면 한꺼번에 채운다(한 개씩 채우면 개수만큼 비운다)
                if 'error' in r:
                    retry.append(k)
                    continue
                res = r.get('result') or []
                out[k] = [compact(x) for x in (res if isinstance(res, list) else [res])]
            todo = retry
            if not todo:
                break
        for k in todo:
            out[k] = []
        return out, todo

    def close(self):
        import subprocess
        try:
            self.wait(self.request('shutdown', None), 30)
            self.send({'jsonrpc': '2.0', 'method': 'exit', 'params': None})
        except Exception:
            pass
        try:
            self.proc.wait(10)
        except subprocess.TimeoutExpired:
            self.proc.kill()

    def log_tail(self):
        try:
            self.log.seek(0)
            return self.log.read().decode('utf-8', 'replace').strip().splitlines()[-3:]
        except OSError:
            return []


def twin_lines(lines):
    """같은 이름의 def · class 가 둘 이상인 이름 → 제 자리(감싼 class · def)에서 하나뿐인 것들의 줄. 나무 없이 들여쓰기로 본다 —
    ty 가 가리킨 파일은 파싱해 두지 않은 것이 많다(target_of). 자리를 잘못 봐도 줄을 안 적는 쪽이다."""
    found, around = {}, []
    for i, lt in enumerate(lines, 1):
        text = lt.lstrip()
        if not text or text[0] == '#':
            continue
        ind = len(lt) - len(text)
        while around and around[-1][0] >= ind:
            around.pop()
        m = KW.match(lt)
        if m:
            found.setdefault(m.group(1), []).append((i, around[-1][1] if around else 0))
            around.append((ind, i))
    out = {}
    for name, at in found.items():
        if len(at) > 1:
            where = [w for _, w in at]
            out[name] = {i for i, w in at if where.count(w) == 1}
    return out


def call_row(rel, line, deffile, name, at):
    return (rel, line, deffile, name, 'call') if at is None else (rel, line, deffile, name, 'call', at)


def tsv(r):
    return '\t'.join(map(str, r)) + '\n'


def compact(loc):
    """ty 가 준 정의 위치 하나를 (주소, 줄, 칸)으로 줄여 쥔다 — 큰 저장소는 수천 곳을 묻고, JSON 나무째 쥐면 파이썬이 10MB 넘게 더 쥔다.
    target_of 가 읽는 칸만 남긴다(주소 글은 같은 것끼리 하나로 — 대부분 표준 라이브러리 몇 파일을 가리킨다). 모양이 다르면 그대로 둔다."""
    try:
        if 'targetUri' in loc:
            u, rg = loc['targetUri'], loc.get('targetSelectionRange') or loc.get('targetRange')
        else:
            u, rg = loc.get('uri'), loc.get('range')
        if not u or not rg:
            return None
        return (sys.intern(u), rg['start']['line'], rg['start']['character'])
    except (AttributeError, KeyError, TypeError):
        return loc


def target_of(p, texts, loc, real=None):
    """정의 위치 → {'rel','line','name'} (프로젝트 파일일 때) | {'ext'} | None. real: 주소 → (진짜 경로, 뿌리 기준 경로) 기억(한 번 묻는 동안 — 같은 파일을 가리키는 답이 수천이다)."""
    if loc is None:
        return None
    if isinstance(loc, tuple):
        u, line, character = loc
        rg = {'start': {'line': line, 'character': character}}
    elif 'targetUri' in loc:
        u, rg = loc['targetUri'], loc.get('targetSelectionRange') or loc.get('targetRange')
    else:
        u, rg = loc.get('uri'), loc.get('range')
    if not u or not rg:
        return None
    got = real.get(u) if real is not None else None
    if got is None:
        import urllib.parse
        rp = os.path.realpath(urllib.parse.unquote(urllib.parse.urlparse(u).path))
        got = (rp, os.path.relpath(rp, p.root).replace(os.sep, '/') if rp.startswith(p.root + os.sep) else None)
        if real is not None:
            real[u] = got
    rp, rel = got
    if rel not in p.fileset:
        return {'ext': rp}   # 뿌리 밖 · 뿌리 안이어도 읽는 파일이 아님(.venv · site-packages · 버린 폴더)
    if rel not in texts:
        m = p.mods.get(rel)   # 파싱해 둔 파일이면 그 글 — 아니면(문법을 걷는 일을 자식 프로세스가 했거나 이 Python 으로 못 읽은 파일) 디스크에서 같은 방식으로 읽는다(나무는 만들지 않음)
        if m is not None:
            texts[rel] = m.text.split('\n')
        else:
            path = os.path.join(p.root, rel)
            try:
                texts[rel] = [] if leaves(path) else open(path, encoding='utf-8-sig', errors='replace').read().split('\n')
            except OSError:
                texts[rel] = []
    lines = texts[rel]
    ln = rg['start']['line']
    lt = lines[ln] if 0 <= ln < len(lines) else ''
    i = u16_to_idx(lt, rg['start']['character'])
    m = KW.match(lt, i)
    if m:
        name = m.group(1)
    else:
        m2 = IDENT.match(lt, i)
        name = m2.group(0) if m2 else ''
        if name in ('self', 'cls'):
            m3 = IDENT.match(lt, m2.end() + 1) if lt[m2.end():m2.end() + 1] == '.' else None
            if not m3:
                return None   # 매개변수 self · cls 자체 — 정의가 아니다(cls() 는 __init__ 답이 따로 온다)
            name = m3.group(0)   # self.cb = cb → cb
    return {'rel': rel, 'line': ln + 1, 'name': name}


def engine_rows(p, sites, ty, notes, live=None, extra=None):
    """문법이 못 푼 지점을 ty 에 묻는다 → 지점마다 (줄들, 가리킨 프로젝트 파일들, 프로젝트 답인가, 버렸나, 끝내 못 받았나).
    프로젝트 안 정의가 서로 다른 둘 이상이면 버린다(규칙 D). 엔진이 실패하면 알림을 남기고 None.
    live: 띄워 둔 ty(pyresident.py) — 주면 띄우고 내리지 않고, 실패하면 알림 대신 예외(띄워 둔 쪽이 한 번 돌리는 읽개로 바꾼다)."""
    if not sites:
        return []
    if live is not None:
        answers, failed = live.definitions(sites)
    else:
        lsp = None
        try:
            lsp = Lsp([ty, 'server'], p.root, extra)
            lsp.start()
            answers, failed = lsp.definitions(sites)
        except Exception as e:
            tail = ' / '.join(lsp.log_tail()) if lsp else ''
            if lsp:
                lsp.close()
            notes.append('Python: ty 엔진이 실패해 문법으로 못 푼 부름 %d곳(obj.m() 꼴)을 타입으로 확인하지 못했다 — %s%s' % (len(sites), e, (' (' + tail + ')') if tail else ''))
            return None
        lsp.close()
    failed, out, texts, real = set(failed), [], {}, {}
    for k, (s, a) in enumerate(zip(sites, answers)):
        proj = [t for t in (target_of(p, texts, x, real) for x in a) if t and 'rel' in t]
        drop = len({(t['rel'], t['name']) for t in proj}) > 1
        # 이름은 같은데 자리가 여럿이면(Store | Cache 를 받는 변수) 어느 것인지 적지 않는다
        at = p.alone_at(proj[0]['rel'], proj[0]['name'], proj[0]['line'], texts[proj[0]['rel']]) if len({t['line'] for t in proj}) == 1 and not drop else None
        rows = [] if drop else [call_row(s['file'], s.get('call', s['line']), t['rel'], t['name'] or s['name'], at) for t in proj]
        out.append((rows, {t['rel'] for t in proj}, bool(proj), drop, k in failed))
    return out


def module_index(files):
    """점 이름 꼬리 → 그 모듈일 수 있는 파일들(a/b/c.py · a/b/c/__init__.py 는 'c' · 'b.c' · 'a.b.c')."""
    idx = {}
    for f in files:
        parts = f[:-3].split('/')
        if parts[-1] == '__init__':
            parts = parts[:-1]
        for k in range(len(parts)):
            idx.setdefault('.'.join(parts[k:]), set()).add(f)
    return idx


def import_deps(p, m, idx):
    """이 파일의 가져오기 줄(함수 · try · TYPE_CHECKING 안까지)이 가리킬 수 있는 프로젝트 파일 — 넉넉하게.
    절대 가져오기는 점 이름 꼬리가 맞는 파일 모두(어느 뿌리에서 찾든), 상대 가져오기는 그 폴더와 위 꾸러미의 __init__, 둘 다 하위 모듈까지."""
    out, d = set(), m.rel.split('/')[:-1]

    def dotted(parts):
        for k in range(1, len(parts) + 1):
            out.update(idx.get('.'.join(parts[:k]), ()))

    def under(base, parts):
        for k in range(len(parts) + 1):
            q = '/'.join(base + parts[:k])
            for c in ((q + '/__init__.py') if q else '__init__.py', q + '.py'):
                if c in p.fileset:
                    out.add(c)
    for n in scan(m).imports:
        if isinstance(n, ast.Import):
            for a in n.names:
                dotted(a.name.split('.'))
        elif isinstance(n, ast.ImportFrom):
            parts = n.module.split('.') if n.module else []
            names = [a.name for a in n.names if a.name != '*']
            if n.level:
                if n.level - 1 > len(d):
                    continue
                base = d[:len(d) - (n.level - 1)]
                for k in range(len(base)):
                    under(base[:k], [])
                under(base, parts)
                for nm in names:
                    under(base, parts + [nm])
            else:
                dotted(parts)
                for nm in names:
                    dotted(parts + [nm])
    out.discard(m.rel)
    return out


def importers(per, start):
    """start 를 (거쳐) 가져오는 파일 모두(start 포함)."""
    rev = {}
    for f, r in per.items():
        for g in r['imp']:
            rev.setdefault(g, []).append(f)
    out, todo = set(start), list(start)
    while todo:
        for f in rev.get(todo.pop(), ()):
            if f not in out:
                out.add(f)
                todo.append(f)
    return out


def walk_file(p, m, idx):
    """파일 하나를 걷는다 → 기록(부름 줄 · 못 푼 지점 · import 줄 · 들여다본 파일 · 가져오는 파일 · 모호한 모듈 · 실패)."""
    p.seen, p.amb = {m.rel}, set()
    r = {'rows': [], 'sites': [], 'imports': [], 'err': None}
    w = Walker(p, m, False)
    try:
        w.run()
        r['rows'], r['sites'] = w.rows, [x for x in w.sites if x['ast'] is None]
        r['imports'] = import_rows(p, m)
    except RecursionError:   # 아주 깊은 식 · elif — 그 파일만 버리고 알린다
        r['err'] = (m.rel, 'RecursionError: expression nested too deeply')
    r['deps'], r['amb'], r['imp'] = p.seen, p.amb, import_deps(p, m, idx)
    p.seen = None
    return r


def main():
    sys.setrecursionlimit(max(sys.getrecursionlimit(), 6000))
    args = sys.argv[1:]

    def opt(k):
        if k in args:
            i = args.index(k)
            v = args[i + 1]
            del args[i:i + 2]
            return v
        return None
    files_p, ty = opt('--files'), opt('--ty')
    if len(args) != 2:
        print('쓰는 법: python3 -I pysites.py <소스 뿌리> <출력.tsv> [--files <파일 목록>] [--ty <ty>]', file=sys.stderr)
        sys.exit(2)
    root, out = os.path.realpath(args[0]), args[1]
    files = read_list(root, files_p) if files_p else None
    rows, notes, summary = read(root, files, ty, scratch=out + '.roots')
    with open(out, 'w', encoding='utf-8') as fh:
        fh.writelines(map(tsv, rows))
    for x in notes:
        print('알림: ' + x, file=sys.stderr)
    print(summary, file=sys.stderr)


def read_list(root, files_p):
    """--files 목록 → 있는 .py 파일(차례대로)."""
    files = sorted({l.strip() for l in open(files_p, encoding='utf-8') if l.strip().endswith('.py')})
    return [f for f in files if is_ours(root, f)]


def is_ours(root, rel):
    """읽을 파일인가 — 있는 보통 파일이고 (새 방식이면) 프로젝트 안."""
    path = os.path.join(root, rel)
    return os.path.isfile(path) and not leaves(path)


def walk_all(p, state, want_names):
    """문법 단계 — 모든 파일을 파싱하고(p.mod) 걸어 파일마다 기록(per)을 만든다. 바뀐 것만 다시 걷는 규칙은 read 의 설명대로.
    → dict(per, narrow, fresh, walked, names): names = 프로젝트 어디에서든 묶이는 이름(ty 에 물을 지점을 거르는 데 쓴다, want_names 일 때만)."""
    for rel in p.files:   # 먼저 모두 파싱 — 못 읽은 파일 알림이 파일 차례를 따르고, 새로 읽은 파일을 안다
        p.mod(rel)
    per = state.get('per') if state is not None else None
    narrow = bool(per) and state.get('files') == p.files
    if not narrow:
        per = {}
    fresh = p.reparsed | set(state.get('changed') or ()) if state is not None else set()
    idx = module_index(p.files)
    walked = set()
    for rel in p.files:
        m = p.mods[rel]
        if m is None:
            per.pop(rel, None)
            continue
        r = per.get(rel)
        if r is None or r['err'] or rel in fresh or r['deps'] & fresh:
            per[rel] = walk_file(p, m, idx)
            walked.add(rel)
    names = set().union(*(bound_names(p.mods[f]) for f in p.files if p.mods.get(f) is not None)) if want_names else None
    return {'per': per, 'narrow': narrow, 'fresh': fresh, 'walked': walked, 'names': names}


WORKERS_MAX = 2        # 처음 읽기의 문법 단계를 나눠 맡을 자식 프로세스 수의 윗선 — 셋이면 12만 줄 꾸러미(5.75MB)에서 문법 끝의 합이 ty 조각 순간보다 높아져 최고 RSS 가 옛보다 +5MB 였다
KEEP_BYTES = 1000000    # 자식 하나가 쥐는 의존 파일 글 길이의 윗선(나무는 글의 약 30 배 — 1MB 면 30MB 안팎)
WORKER_BYTES = 2500000  # 자식 하나가 맡을 소스 크기(바이트) — 5MB 아래는 나누지 않는다(자식 하나). 줄어드는 시간은 1~2초뿐인데 자식마다 읽개 바탕 약 10MB 가 최고 RSS 에 얹혀, ptk 1.7MB 에서 자식 셋이면 +2.5MB · networkx 4MB 에서 자식 둘이면 +1~4MB(표본 흔들림 안)


def worker_count(sizes):
    """자식 몇 개로 나눌까: 쓸 수 있는 코어 수 · 소스 크기에 맞춰 WORKERS_MAX 까지. CODE_LANES_PY_WORKERS=N 이면 그대로(1 이면 자식 하나)."""
    v = os.environ.get('CODE_LANES_PY_WORKERS')
    if v and v.isdigit() and int(v) > 0:
        return int(v)
    try:
        cores = len(os.sched_getaffinity(0))
    except (AttributeError, OSError):
        cores = os.cpu_count() or 1
    return max(1, min(WORKERS_MAX, cores, sum(sizes) // WORKER_BYTES))


def split_files(files, sizes, k):
    """파일을 k 몫으로 — 큰 것부터 가장 가벼운 몫에 담는다(몫마다 걷는 시간이 비슷하게). 몫 안은 작은 파일부터:
    큰 파일의 나무가 한꺼번에 몰려 최고 메모리가 되는 때를 늦춘다(처음 짓기 앞쪽에서 문법 읽개가 쥐는 메모리와 겹치지 않게)."""
    load, parts = [0] * k, [[] for _ in range(k)]
    for i in sorted(range(len(files)), key=lambda i: (-sizes[i], i)):
        j = min(range(k), key=lambda j: (load[j], j))
        load[j] += sizes[i] + 1
        parts[j].append(i)
    return [[files[i] for i in sorted(part, key=lambda i: (sizes[i], i))] for part in parts]


def walk_part(root, files, mine, want_names, extra=None):
    """파일 몫 하나의 문법 단계(파싱 · 걷기) — 걸은 파일의 파싱 나무는 놓는다(걸은 결과 · 묶는 이름 · 도장은 나무를 쥐지 않는다).
    다른 파일이 들여다본 파일(deps)의 나무만 최근에 쓴 것부터 KEEP_BYTES 까지 쥔다 — 서로 많이 가져오는 저장소(표준 라이브러리)에서 몫마다 절반을 쥐지 않게.
    놓은 파일을 나중에 다시 들여다보면 그때 다시 파싱한다(같은 글이라 같은 나무 — 걸은 결과가 같다). → dict(per, names, bad, stamps)."""
    c = {}
    p = Project(root, files, c)
    p.extra = extra or {}
    idx = module_index(p.files)
    per, stamps, names = {}, {}, set()
    lru, held = collections.OrderedDict(), 0   # 쥐는 의존 파일 → 글 길이(오래 안 쓴 것이 앞)
    for rel in mine:
        m = p.mod(rel)
        if rel in c:
            stamps[rel] = c[rel][0]
        if m is None:
            continue
        r = per[rel] = walk_file(p, m, idx)
        if want_names:
            names |= bound_names(m)
        for d in r['deps']:
            dm = p.mods.get(d)
            if d != rel and dm is not None:
                if d in lru:
                    lru.move_to_end(d)
                else:
                    lru[d] = len(dm.text)
                    held += lru[d]
        if rel not in lru:
            del p.mods[rel]
            c.pop(rel, None)
        while held > KEEP_BYTES and len(lru) > 1:   # 가장 최근에 쓴 하나는 큰 파일이어도 쥔다
            d, size = lru.popitem(last=False)
            held -= size
            del p.mods[d]
            c.pop(d, None)
    for rel, v in c.items():
        stamps[rel] = v[0]
    return {'per': per, 'names': names if want_names else None, 'bad': p.bad, 'stamps': stamps}


def walk_in_child(root, files, want_names, extra=None):
    """첫 읽기의 문법 단계(파싱 · 걷기)를 자식 프로세스들에서 하고 결과만 받는다. 파싱 나무(ptk 31MB)는 자식과 함께 운영체제에 돌아간다 —
    같은 프로세스에서 나무를 놓아도 쪽이 안 돌아와(작은 값들이 사이사이 남음) ty 에 묻는 동안 읽개가 그만큼 더 쥐기 때문이다.
    파일은 몫으로 나눠 자식마다 자기 몫만 파싱 · 걷는다(파일 하나를 걷는 데 들여다보는 다른 파일은 평균 1 개 안팎이라 나눠도 나무가 겹쳐 쌓이지 않는다) —
    걸은 결과는 파일 안의 글만으로 정해지고 차례에 기대지 않아 한 프로세스에서 걸을 때와 같다.
    못 하면(fork 실패 · 자식 오류 · 스레드가 이미 있음) None — 부르는 쪽이 같은 프로세스에서 한다."""
    if not hasattr(os, 'fork') or threading.active_count() != 1:   # fork 가 없는 곳 · 이미 스레드가 있으면(ty 의 읽기 스레드) 하지 않는다
        return None
    sizes = []
    for f in files:
        try:
            sizes.append(os.path.getsize(os.path.join(root, f)))
        except OSError:
            sizes.append(0)
    parts = [x for x in split_files(files, sizes, worker_count(sizes)) if x]
    kids = []   # (pid, 읽는 쪽 파이프)

    def abandon():
        for pid_, f_ in kids:
            f_.close()
            os.kill(pid_, 9)
            os.waitpid(pid_, 0)
    for mine in parts:
        try:
            rfd, wfd = os.pipe()
        except OSError:
            abandon()
            return None
        try:
            pid = os.fork()
        except OSError:
            os.close(rfd)
            os.close(wfd)
            abandon()
            return None
        if pid == 0:
            code = 1
            try:
                os.close(rfd)
                for _, f_ in kids:   # 앞 형제의 읽는 쪽은 이 자식에게 필요 없다
                    f_.close()
                data = pickle.dumps(walk_part(root, files, mine, want_names, extra), protocol=pickle.HIGHEST_PROTOCOL)
                with os.fdopen(wfd, 'wb') as f:
                    f.write(data)
                code = 0
            except BaseException:
                pass
            finally:
                os._exit(code)   # 부모와 나눠 쥔 출력 버퍼를 다시 비우지 않는다
        os.close(wfd)
        kids.append((pid, os.fdopen(rfd, 'rb')))
    got, ok = [], True
    for pid, f in kids:
        with f:
            data = f.read()
        _, status = os.waitpid(pid, 0)
        if status != 0 or not data:
            ok = False
            continue
        try:
            got.append(pickle.loads(data))
        except Exception:
            ok = False
    if not ok:
        return None
    order = {f: i for i, f in enumerate(files)}
    per, names, stamps, bad = {}, set(), {}, {}
    for g in got:
        per.update(g['per'])
        stamps.update(g['stamps'])
        if g['names'] is not None:
            names |= g['names']
        for b in g['bad']:
            bad.setdefault(b[0], b)
    ordered = [f for f in files if f in per]
    return {'per': {f: per[f] for f in ordered}, 'narrow': False, 'fresh': set(files), 'walked': set(per),
            'names': names if want_names else None, 'bad': [bad[f] for f in sorted(bad, key=lambda f: order.get(f, len(order)))], 'stamps': stamps}


def refill(root, files, cache, stamps):
    """자식이 걸은 첫 읽기 뒤 부모의 파싱 캐시를 채운다 — 첫 고침이 모든 파일을 다시 파싱 · 다시 걷지 않게. stamps = 자식이 파싱한 때의 파일 도장:
    그 뒤에 바뀐 파일은 캐시에 넣지 않는다(다음 바퀴에 새로 읽은 파일로 잡혀 다시 걷는다). 같은 프로세스에서 걸었을 때와 같은 상태(scan 결과를 쥐고 used 는 버림)로 만든다."""
    p = Project(root, files, cache)
    for rel in p.files:
        try:
            st = os.stat(os.path.join(root, rel))
        except OSError:
            continue
        if stamps.get(rel) != (st.st_mtime_ns, st.st_size):
            continue
        m = p.mod(rel)
        if m is not None:
            scan(m)
            m.used = None


def import_roots(p, cache, notes):
    """옆 폴더를 import 뿌리로 쓰는 저장소면 그 뿌리(pyroots.py) — 설정 파일 · 소스 글만 읽는다. 못 알아내면 뿌리 없이(예전처럼) 읽는다."""
    if HERE not in sys.path:   # -I 는 스크립트 폴더를 sys.path 에 넣지 않는다. 뒤에 붙여 표준 라이브러리가 먼저
        sys.path.append(HERE)
    import pyroots
    try:
        return pyroots.find(p, STDLIB, cache)
    except Exception as e:
        notes.append('Python: import 뿌리를 알아내지 못해 넣지 않았다 — %s: %s' % (type(e).__name__, e))
        return pyroots.Roots()


class RootsChild:
    """import 뿌리 찾기(pyroots.find)를 자식 프로세스에서 돌린다 — 큰 파일을 파싱한 나무 · 읽은 글이 이 프로세스의 힙에 남아 ty 에 묻는 동안 읽개가 40MB 가까이 더 쥐는 것을 막고
    (12만 줄 꾸러미: 읽개 18 → 46MB), 뿌리 찾기(1초 안팎)를 문법 단계와 함께 돌려 기다림을 없앤다. 못 띄우면 None(부른 쪽이 이 프로세스에서 한다)."""

    def __init__(self, p, cache):
        if not hasattr(os, 'fork') or threading.active_count() != 1:
            raise OSError('fork')
        rfd, wfd = os.pipe()
        try:
            pid = os.fork()
        except OSError:
            os.close(rfd)
            os.close(wfd)
            raise
        if pid == 0:
            code = 1
            try:
                os.close(rfd)
                notes, mine = [], dict(cache)
                found = import_roots(p, mine, notes)
                data = pickle.dumps((found, notes, {k: v for k, v in mine.items() if isinstance(k, tuple)}), protocol=pickle.HIGHEST_PROTOCOL)
                with os.fdopen(wfd, 'wb') as f:
                    f.write(data)
                code = 0
            except BaseException:
                pass
            finally:
                os._exit(code)
        os.close(wfd)
        self.pid, self.pipe, self.cache = pid, os.fdopen(rfd, 'rb'), cache

    def collect(self):
        """→ (Roots, 알림들) 이고 찾은 사실(파일마다 읽은 것)은 cache 에 담는다. 자식이 실패하면 None."""
        with self.pipe:
            data = self.pipe.read()
        _, status = os.waitpid(self.pid, 0)
        if status != 0 or not data:
            return None
        if HERE not in sys.path:   # 되살릴 때 pyroots 를 찾게(-I 는 스크립트 폴더를 sys.path 에 넣지 않는다). 뒤에 붙여 표준 라이브러리가 먼저
            sys.path.append(HERE)
        try:
            found, notes, facts = pickle.loads(data)
        except Exception:
            return None
        self.cache.update(facts)
        return found, notes


def read(root, files, ty, live=None, cache=None, state=None, fork=False, scratch=None):
    """한 번 읽기 → (줄들(차례대로, 겹침 없음), 알림들, 요약 한 줄). live · cache · state 는 띄워 둔 읽개(pyresident.py)가 준다.
    state = {'per': 파일 → 기록, 'files': 앞 목록, 'changed': 알려 온 바뀐 파일들} — 파일 목록이 앞과 같으면
    바뀐 파일(새로 파싱한 파일 포함)을 들여다본 파일만 다시 걷고, ty 에는 바뀐 파일을 (거쳐) 가져오는 파일 · 다시 걸은 파일 ·
    앞 답이 바뀐 파일을 가리킨 파일 · 이 Python 으로 못 읽는 파일을 가져오는 파일의 지점만 다시 묻는다. 목록이 바뀌면 다 다시.
    fork: 처음 읽기이고 ty 에 물을 때, 문법 단계를 자식 프로세스에서 한다(walk_in_child) — 이때 state['stamps'] 에 자식이 파싱한 도장을
    남기니 부른 쪽이 읽기를 마친 뒤 refill 로 캐시를 채운다.
    scratch: ty 에 일부 이름만 주는 뿌리의 링크 폴더를 만들 자리(우리 작업 폴더). 띄워 둔 ty 가 없으면 읽기를 마치고 치운다."""
    t0 = time.time()
    p = Project(root, files, cache)
    root_notes = []
    # 처음 읽기(문법 단계를 자식들이 한다)에서는 뿌리 찾기도 자식에게 맡기고, 문법 단계는 뿌리 없이 먼저 걷는다 — 뿌리가 없는 것이 흔하다. 뿌리가 나오면 그 뿌리로 다시 걷는다(걸은 결과는 뿌리에 기대므로)
    first = bool(fork and ty and cache is not None and state is not None and not state.get('per'))
    finding = None
    if first:
        try:
            finding = RootsChild(p, cache)
        except OSError:
            finding = None
    w = None
    if finding is not None:
        w = walk_in_child(root, files, True, {})
        got = finding.collect()
        if got is None:
            roots = import_roots(p, cache, root_notes)
        else:
            roots, root_notes = got
        if w is not None and roots.names:
            w = walk_in_child(root, files, True, roots.names)
    else:
        roots = import_roots(p, cache, root_notes)
    p.extra = roots.names
    if state is not None and state.get('roots', roots.key()) != roots.key():
        state['per'] = None   # 뿌리가 바뀌면 import 풀이가 달라진다 — 모두 다시 걷고 다시 묻는다
    ty_paths = roots.lay(scratch) if ty and roots else []
    if live is not None:
        live.roots = roots
        if live.extra != ty_paths:
            live.free()
            live.extra = ty_paths
    if finding is None:
        w = walk_in_child(root, files, True, p.extra) if first else None
    if w is None:
        w = walk_all(p, state, bool(ty))
    else:
        p.bad = w['bad']
        state['stamps'] = w['stamps']
    per, narrow, fresh, walked, names = w['per'], w['narrow'], w['fresh'], w['walked'], w['names']
    calls, imports, errs, live_files = [], [], [], []
    p.amb = set()
    for rel in p.files:
        r = per.get(rel)
        if r is None:
            continue
        p.amb |= r['amb']
        if r['err']:
            errs.append(r['err'])
            continue
        live_files.append(rel)
        calls += r['rows']
        imports += r['imports']
    p.bad += errs
    t_ast = time.time() - t0
    eng, notes, n_sites = [], [], sum(len(per[f]['sites']) for f in live_files)
    info = {'asked': 0, 'project': 0, 'dropped_multi': 0, 'failed': 0}
    if ty:
        ask = live_files
        if narrow:
            bad = {b[0] for b in p.bad}
            want = importers(per, fresh | bad) | walked | {f for f in live_files if per[f].get('targets', set()) & fresh}
            ask = [f for f in live_files if f in want]
        mine = {f: [x for x in per[f]['sites'] if worth_asking(x, names)] for f in ask}
        sites = [x for f in ask for x in mine[f]]
        info['skipped'] = sum(len(per[f]['sites']) for f in ask) - len(sites)
        if live is not None and getattr(live, 'building', False):   # 조각 수는 처음 짓는 동안만 쓴다
            live.source_bytes = sum(os.path.getsize(os.path.join(root, f)) for f in live_files if os.path.exists(os.path.join(root, f)))
        res = engine_rows(p, sites, ty, notes, live, ty_paths)
        if res is not None:
            k = 0
            for f in ask:
                n = len(mine[f])
                got = res[k:k + n]
                k += n
                per[f].update(eng=[x for g in got for x in g[0]], targets=set().union(*(g[1] for g in got)),
                              proj=sum(g[2] for g in got), drop=sum(g[3] for g in got), fail=sum(g[4] for g in got))
            info['asked'] = len(sites)
            for f in live_files:
                r = per[f]
                eng += r.get('eng', [])
                info['project'] += r.get('proj', 0)
                info['dropped_multi'] += r.get('drop', 0)
                info['failed'] += r.get('fail', 0)
            if info['failed']:
                notes.append('Python: ty 가 부름 %d곳에 끝내 오류로 답해 그 자리 선을 놓쳤다' % info['failed'])
                notes.append('gap py: Python: the type checker failed on %d calls, so callers can be missing. Use search.' % info['failed'])
        else:
            notes.append('gap py: Python: the type checker did not run, so calls like obj.m() or self.m() are unresolved; callers and tests can be missing. Use search.')
            for f in live_files:   # 엔진이 실패한 차례 — 다음 차례에 다 다시 묻게 앞 답을 지운다
                for key in ('eng', 'targets', 'proj', 'drop', 'fail'):
                    per[f].pop(key, None)
    elif n_sites:
        notes.append('Python: ty 가 없어 문법으로 못 푼 부름 %d곳(obj.m() · self.m() 꼴)을 타입으로 확인하지 못했다(그중 프로젝트 코드로 가는 부름은 선이 빠짐) — 받는 법: `python3 -m venv %s/.venv && %s/.venv/bin/pip install -r %s/requirements.txt`(또는 PATH 에 ty 를 두거나 --ty · CODE_LANES_TY)' % (n_sites, HERE, HERE, HERE))
        # 'gap ' 줄은 새 띄우기의 MCP 답에 그대로 실린다(build.rs GAP) — 옛 명령의 graph.json 에는 안 들어간다
        notes.append('gap py: Python: the ty type checker is not installed, so %d calls like obj.m() or self.m() are unresolved; callers and tests can be missing. Use search. To resolve them: put `ty` on PATH (`uv tool install ty` or `pipx install ty`), then change a Python file.' % n_sites)
    if p.bad:
        notes.append('Python: 파일 %d개를 이 Python %d.%d 로 읽지 못해 그 파일의 선을 비웠다 — %s%s' % (
            len(p.bad), sys.version_info[0], sys.version_info[1], ' · '.join('%s(%s)' % b for b in p.bad[:3]),
            ' — 더 새 Python 을 --python 이나 CODE_LANES_PYTHON 으로 알려 준다' if any(b[1].startswith('SyntaxError') for b in p.bad) else ''))
    if roots:
        notes.append(roots.note())
        if live is None and scratch:
            sys.modules['pyroots'].clear(scratch)
    notes += root_notes
    if state is not None:
        state.update(per=per, files=list(p.files), changed=None, roots=roots.key())
    seen, n, rows = set(), {'call': 0, 'import': 0, 'use': 0}, []
    for r in calls + eng + imports:
        if r in seen:
            continue
        seen.add(r)
        n[r[4]] += 1
        rows.append(r)
    return rows, notes, ('Python: 파일 %d · 부름 %d(문법 %d + ty %d, 물은 곳 %d · 이름이 프로젝트에 없어 안 물음 %d · 둘 이상이라 버림 %d) · 가져오기 %d · 모호한 모듈 %d · 문법 %.1f초 · 모두 %.1f초%s' % (
        len(p.files), n['call'], len(set(calls)), len(set(eng) - set(calls)), info['asked'], info.get('skipped', 0), info.get('dropped_multi', 0),
        n['import'], len(p.amb), t_ast, time.time() - t0, (' · 다시 걸은 파일 %d' % len(walked)) if narrow else ''))


if __name__ == '__main__':
    main()
