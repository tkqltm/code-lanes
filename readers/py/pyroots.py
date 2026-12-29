# code-lanes 파이썬 읽개의 import 뿌리 — 옆 폴더를 sys.path 에 얹어 쓰는 저장소(설정의 pythonpath · PYTHONPATH, sys.path 를 고치는 코드,
# 폴더 여럿이 서로 `import x` 하는 짜임)에서 그 폴더를 알아내 읽개(find_abs)와 ty(extra-paths)에 준다. 설정 파일과 소스 글만 읽고 아무것도 실행하지 않는다.
#
# 틀린 선을 만들지 않는 것이 먼저다. ty 의 extra-paths 는 표준 라이브러리 · 설치 꾸러미 · 가져오는 파일 옆 모듈보다 앞이라 뿌리를 통째로 주면 남의 import 를 빼앗는다.
# 그래서 이름은 ① 지금 못 푸는 import 가 실제로 있고 ② 그 이름을 낼 곳이 저장소에 하나뿐이고 ③ 표준 라이브러리 · 의존 꾸러미 이름이 아닐 때만 내놓는다.
# 폴더의 다른 이름이 누군가의 import 를 바꿀 수 있으면 폴더를 주지 않고 내놓을 이름만 담은 링크 폴더를 만들어 준다(저장소에는 아무것도 쓰지 않는다).
# 사용자의 ty 설정이 import 경로를 정했으면 아무것도 하지 않는다. 알아낼 것이 없는 저장소에서는 읽개의 결과가 그대로다.
import ast, os, re, sys, sysconfig

# 뿌리에서 꺼낼 까닭이 없는 이름
SKIP_NAMES = frozenset(('__init__', '__main__', 'conftest', 'setup', 'test', 'tests'))
# 이 아래의 사본 · 본보기는 뿌리로 짐작하지 않고, 같은 이름이 있어도 모호함으로 치지 않는다(그 안의 파일이 가져오는 것은 따로 본다)
TESTLIKE = frozenset(('test', 'tests', 'testing', 'fixtures', 'testdata', 'test_data', 'example', 'examples', 'samples', 'docs'))
# 실행하는 Python 에는 없어도 ty 의 표준 라이브러리 자료(typeshed)나 옛 코드에 있는 이름
OLD_STDLIB = frozenset('''_typeshed typing_extensions __builtin__ aifc asynchat asyncore audioop cPickle cStringIO cgi cgitb chunk ConfigParser crypt distutils imghdr imp
    lib2to3 mailcap msilib nis nntplib ossaudiodev pipes Queue smtpd sndhdr spwd StringIO sunau telnetlib urllib2 urlparse uu xdrlib'''.split())
# 적어 두지 않고 쓰는 일이 흔한 바깥 꾸러미 — 같은 이름의 폴더가 있어도 뿌리로 올려 그 import 를 빼앗지 않는다
POPULAR = frozenset('''ansible attr attrs boto3 botocore certifi charset_normalizer click cryptography dateutil dbus django dnf dotenv flask gi google grpc
    gssapi idna jinja2 jwt ldap libvirt lxml markupsafe mock netaddr numpy openstack packaging pandas PIL pip pkg_resources psutil psycopg2
    pydantic pytest redis requests rpm scipy selinux setuptools six sqlalchemy systemd toml tomli typing_extensions urllib3 websocket werkzeug wheel yaml yum'''.split())
# 배포 이름과 import 이름이 다른 것
DIST_IMPORT = {'pyyaml': 'yaml', 'pillow': 'PIL', 'beautifulsoup4': 'bs4', 'python_dateutil': 'dateutil', 'scikit_learn': 'sklearn', 'opencv_python': 'cv2',
               'pyjwt': 'jwt', 'python_dotenv': 'dotenv', 'protobuf': 'google', 'grpcio': 'grpc', 'pyopenssl': 'OpenSSL', 'pycryptodome': 'Crypto',
               'mysqlclient': 'MySQLdb', 'psycopg2_binary': 'psycopg2', 'pyzmq': 'zmq', 'python_ldap': 'ldap',
               'libvirt_python': 'libvirt', 'pygithub': 'github', 'python_jose': 'jose', 'websocket_client': 'websocket', 'pyserial': 'serial', 'dnspython': 'dns',
               'setuptools_scm': 'setuptools_scm', 'gitpython': 'git', 'python_magic': 'magic', 'pymongo': 'bson'}

# sys.path 를 고치는 꼴(sys.path.insert/append/extend · += · = · [..] =, site.addsitedir)이 글에 있을 때만 문법으로 읽는다 — `sys.path` 가 글에 나오기만 하는 큰 파일(주석 · 문자열 · 읽기만 함)을
# 통째로 파싱해 걸으면 몇 초 · 수십 MB 가 들었다(12만 줄 꾸러미에서 1.1초 · 읽개 +40MB). 문법이 낼 수 있는 꼴(점 · 괄호 · 줄 이음 사이 빈칸 허용)을 모두 덮는다
SYSPATH_USE = re.compile(r'sys\.path[\s\\)]*(?:\.[\s\\(]*(?:insert|append|extend)\b|\+=|=|\[)|addsitedir')

# 줄 머리의 import — 문자열 안의 것도 걸리므로, 뿌리가 필요하다고 나온 파일만 문법으로 다시 확인한다
IMPORT_LINE = re.compile(r'^[ \t]*(?:from[ \t]+([^\W\d][\w.]*)[ \t]+import\b|import[ \t]+([^\W\d][\w. \t,]*))', re.M)
QUOTED = re.compile(r'"((?:\\.|[^"\\])*)"|\'([^\']*)\'')
COMMENT = re.compile(r'("(?:\\.|[^"\\])*"|\'[^\']*\')|#.*')
RELATIVE = re.compile(r'^[ \t]*from[ \t]+(\.+)', re.M)


def norm(name):
    return re.sub(r'[-_.]+', '_', name).lower()


# 새 방식(CODE_LANES_WITHIN = 프로젝트 뿌리)이면 그 밖을 가리키는 링크는 프로젝트 파일이 아니다(pysites.leaves 와 같은 규칙)
WITHIN = os.path.realpath(os.environ['CODE_LANES_WITHIN']) if os.environ.get('CODE_LANES_WITHIN') else None


def leaves(path):
    return WITHIN is not None and not os.path.realpath(path).startswith(WITHIN.rstrip(os.sep) + os.sep)


def read_text(path, repo=True):
    """보통 파일만, 앞 8MB 까지 — 저장소의 설정 파일 자리에 끝없는 장치(/dev/zero) · 파이프를 가리키는 링크가 있어도 걸리지 않게.
    repo: 저장소가 이름을 정하는 파일(거의 모두) — 밖을 가리키는 링크면 읽지 않는다. 쓰는 사람의 설정(뿌리 위 · 홈)만 False."""
    try:
        if not os.path.isfile(path) or (repo and leaves(path)):
            return ''
        with open(path, encoding='utf-8-sig', errors='replace') as fh:
            return fh.read(8 << 20)
    except OSError:
        return ''


def split_dir(d):
    return d.split('/') if d else []


def test_top(d):
    """d 가 시험 · 본보기 폴더 아래면 그 첫 폴더까지, 아니면 None."""
    parts = split_dir(d)
    for i, c in enumerate(parts):
        if c in TESTLIKE:
            return '/'.join(parts[:i + 1])
    return None


# ---- 설정 파일 ----
def toml_items(text):
    """(절, 키, 값 글) — 여러 줄에 걸친 배열 · 표는 괄호가 맞을 때까지 잇는다. tomllib 는 3.11 부터라 쓰지 않는다."""
    sec, key, buf = '', None, []
    for line in text.split('\n'):
        line = COMMENT.sub(lambda m: m.group(1) or '', line)
        if key is None:
            s = line.strip()
            if not s:
                continue
            if s.startswith('['):
                sec = s.strip('[] \t').replace('"', '').replace("'", '')
                continue
            if '=' not in s:
                continue
            key, _, val = s.partition('=')
            key, buf = key.strip().replace('"', '').replace("'", ''), [val]
        else:
            buf.append(line)
        joined = '\n'.join(buf)
        bare = QUOTED.sub('', joined)
        if bare.count('[') + bare.count('{') <= bare.count(']') + bare.count('}'):
            yield sec, key, joined.strip()
            key = None


def strings(value):
    return [a or b for a, b in QUOTED.findall(value)]


def ini_items(text):
    """(절, 키, 값 줄들) — 들여 쓴 줄은 앞 키의 이어지는 값."""
    sec, key, vals = '', None, []
    for line in text.split('\n'):
        s = line.strip()
        if not s or s[0] in '#;':
            continue
        if line[0] in ' \t' and key is not None:
            vals.append(s)
            continue
        if key is not None:
            yield sec, key, vals
            key = None
        if s.startswith('['):
            sec = s[1:s.find(']')] if ']' in s else s[1:]
            continue
        m = re.match(r'([^=:]+?)\s*[=:]\s*(.*)$', s)
        if m:
            key, vals = m.group(1), [m.group(2)] if m.group(2) else []
    if key is not None:
        yield sec, key, vals


def sets_paths(text, prefix):
    """ty 설정 글이 import 경로를 정했는가. prefix: pyproject 는 'tool.ty'."""
    for sec, key, val in toml_items(text):
        full = sec + '.' + key if sec else key
        if prefix:
            if not full.startswith(prefix + '.'):
                continue
            full = full[len(prefix) + 1:]
        if full in ('environment.extra-paths', 'environment.root', 'src.root'):
            return True
        if full == 'environment' and re.search(r'\b(extra-paths|root)\b', val):
            return True
    return False


def user_sets_paths(root):
    """저장소(와 그 위)의 ty.toml · pyproject [tool.ty], 또는 사용자 ty.toml 이 import 경로를 정했으면 True — 그것이 이긴다."""
    d = root
    while True:
        t, p = os.path.join(d, 'ty.toml'), os.path.join(d, 'pyproject.toml')
        if os.path.isfile(t):
            if sets_paths(read_text(t, d == root), ''):
                return True
            break
        text = read_text(p, d == root) if os.path.isfile(p) else ''
        if re.search(r'^\s*\[?\[?\s*tool\.ty\b', text, re.M):
            if sets_paths(text, 'tool.ty'):
                return True
            break
        parent = os.path.dirname(d)
        if parent == d:
            break
        d = parent
    base = os.environ.get('XDG_CONFIG_HOME') or os.path.join(os.path.expanduser('~'), '.config')
    return sets_paths(read_text(os.path.join(base, 'ty', 'ty.toml'), False), '')


def path_list(value, here):
    """PYTHONPATH 꼴 값 → 경로들. {toxinidir} 는 그 파일이 든 폴더, 다른 치환 · 환경 변수는 버린다."""
    value = value.replace('{:}', ':').replace('{/}', '/')
    value = re.sub(r'\{env:[^{}]*\}|\$\{[^}]*\}|\$\w+|%\(\w+\)s', '', value)
    for tok in re.split(r'[:;,\s]+', value):
        tok = re.sub(r'^\{(toxinidir|tox_root|toxroot)\}', lambda m: here, tok.strip('"\''))
        if tok and '{' not in tok:
            yield tok


def config_paths(here, names):
    """폴더 하나의 설정 파일이 적은 import 경로 → (경로, 근거 파일 이름). here: 그 폴더의 절대 경로."""
    for fn in ('tox.ini', 'pytest.ini', 'setup.cfg'):
        if fn not in names:
            continue
        for sec, key, vals in ini_items(read_text(os.path.join(here, fn))):
            for v in vals:
                m = re.search(r'\bPYTHONPATH\s*=\s*(.*)', v)
                if m:
                    for x in path_list(m.group(1), here):
                        yield x, fn
            joined = ' '.join(vals)
            found = []
            if (key == 'pythonpath' and sec in ('pytest', 'tool:pytest')) or (key == 'mypy_path' and sec == 'mypy') or (key == 'where' and sec == 'options.packages.find'):
                found = path_list(joined, here)
            elif key == 'package_dir' and sec == 'options':
                found = re.findall(r'(?:^|\s)=\s*([^\s=]+)', joined)
            for x in found:
                yield x, fn
    if 'pyproject.toml' in names:
        for sec, key, val in toml_items(read_text(os.path.join(here, 'pyproject.toml'))):
            full = sec + '.' + key if sec else key
            found = []
            if full in ('tool.pytest.ini_options.pythonpath', 'tool.pyright.extraPaths', 'tool.basedpyright.extraPaths', 'tool.setuptools.packages.find.where', 'tool.mypy.mypy_path'):
                found = [x for s in strings(val) for x in path_list(s, here)]
            elif full == 'tool.setuptools.package-dir.':
                found = strings(val)
            elif full == 'tool.setuptools.package-dir':
                found = re.findall(r'(?:""|\'\')\s*=\s*["\']([^"\']+)', val)
            elif full == 'tool.poetry.packages':
                found = re.findall(r'\bfrom\s*=\s*["\']([^"\']+)', val)
            for x in found:
                yield x, 'pyproject.toml'
    if 'pyrightconfig.json' in names:
        for block in re.findall(r'"extraPaths"\s*:\s*\[([^\]]*)\]', read_text(os.path.join(here, 'pyrightconfig.json'))):
            for x in strings(block):
                yield x, 'pyrightconfig.json'


# ---- sys.path 를 고치는 코드 ----
def syspath_values(tree, path):
    """`sys.path.insert/append/extend` · `sys.path += [...]` · `site.addsitedir` 에 넣는 값을 실행하지 않고 읽는다.
    → [(절대 경로인가, 경로)] — __file__ 에서 시작한 식은 절대 경로, 글자 그대로의 상대 경로는 어느 폴더 기준인지 몰라 그대로 낸다. 모르는 식은 버린다."""
    assigned, added = {}, []

    def dotted(e):
        parts = []
        while isinstance(e, ast.Attribute):
            parts.append(e.attr)
            e = e.value
        if isinstance(e, ast.Name):
            parts.append(e.id)
        elif not isinstance(e, ast.Call):
            return ''
        return '.'.join(reversed(parts))

    def text_of(e):
        if isinstance(e, ast.Constant) and isinstance(e.value, str):
            return e.value
        return {'os.pardir': '..', 'os.curdir': '.', 'os.path.pardir': '..', 'os.path.curdir': '.'}.get(dotted(e))

    def value(e, depth=0):
        if depth > 12:
            return None
        lit = text_of(e)
        if lit is not None:
            return (os.path.isabs(lit), lit)
        if isinstance(e, ast.Name):
            if e.id == '__file__':
                return (True, path)
            return value(assigned[e.id], depth + 1) if e.id in assigned else None
        if isinstance(e, ast.Attribute) and e.attr == 'parent':
            v = value(e.value, depth + 1)
            return (v[0], os.path.dirname(v[1])) if v and v[0] else None
        if isinstance(e, ast.Subscript) and isinstance(e.value, ast.Attribute) and e.value.attr == 'parents':
            i = e.slice.value if isinstance(e.slice, getattr(ast, 'Index', ())) else e.slice   # 3.8 은 Index 로 한 겹 싸여 있다
            v = value(e.value.value, depth + 1)
            if v and v[0] and isinstance(i, ast.Constant) and isinstance(i.value, int):
                p = v[1]
                for _ in range(i.value + 1):
                    p = os.path.dirname(p)
                return (True, p)
            return None
        if isinstance(e, ast.BinOp) and isinstance(e.op, ast.Div):
            a, b = value(e.left, depth + 1), text_of(e.right)
            return (a[0], os.path.join(a[1], b)) if a and b is not None else None
        if isinstance(e, ast.Call):
            name = dotted(e.func)
            if name in ('os.path.join', 'path.join') and e.args:
                a, rest = value(e.args[0], depth + 1), [text_of(x) for x in e.args[1:]]
                return (a[0], os.path.join(a[1], *rest)) if a and None not in rest else None
            if name in ('os.path.dirname', 'dirname') and e.args:
                v = value(e.args[0], depth + 1)
                return (v[0], os.path.dirname(v[1])) if v and v[0] else None
            if name in ('os.path.abspath', 'os.path.realpath', 'os.path.normpath', 'os.fspath', 'str', 'Path', 'pathlib.Path', 'abspath', 'realpath') and e.args:
                return value(e.args[0], depth + 1)
            if isinstance(e.func, ast.Attribute):
                if e.func.attr in ('resolve', 'absolute', 'as_posix'):
                    return value(e.func.value, depth + 1)
                if e.func.attr == 'joinpath':
                    a, rest = value(e.func.value, depth + 1), [text_of(x) for x in e.args]
                    return (a[0], os.path.join(a[1], *rest)) if a and rest and None not in rest else None
        return None

    def take(e):
        if isinstance(e, (ast.List, ast.Tuple)):
            for x in e.elts:
                take(x)
        elif isinstance(e, ast.BinOp) and isinstance(e.op, ast.Add):
            take(e.left)
            take(e.right)
        else:
            v = value(e)
            if v:
                added.append(v)

    # 나무를 한 번만 돈다 — 이름에 담은 값(assigned)은 모든 Assign 에서 모으고, 넣는 자리는 차례대로 적어 뒀다가 다 모은 뒤 읽는다(두 번 돌 때와 같은 차례 · 같은 값)
    uses = []
    for n in ast.walk(tree):
        if isinstance(n, ast.Call):
            name = dotted(n.func)
            if name == 'sys.path.insert' and len(n.args) == 2:
                uses.append(n.args[1])
            elif name in ('sys.path.append', 'sys.path.extend', 'site.addsitedir') and n.args:
                uses.append(n.args[0])
        elif isinstance(n, ast.AugAssign) and dotted(n.target) == 'sys.path':
            uses.append(n.value)
        elif isinstance(n, ast.Assign):
            if len(n.targets) == 1 and isinstance(n.targets[0], ast.Name):
                assigned.setdefault(n.targets[0].id, n.value)
            if any(dotted(t.value if isinstance(t, ast.Subscript) else t) == 'sys.path' for t in n.targets):
                uses.append(n.value)
    for e in uses:
        take(e)
    return added


def scan_source(path):
    """파일 하나 → (import 한 점 이름들, sys.path 를 고치는 꼴이 글에 있는가, 직접 돌리는 스크립트 꼴인가, 상대 import 의 가장 긴 점 수).
    sys.path 에 넣는 값은 여기서 읽지 않는다 — 뿌리가 정말 필요할 때만(syspath_added) 문법으로 읽는다. 글에 그 꼴만 있어도 큰 파일은 파싱 · 걷기에 몇 초 · 수십 MB 가 든다."""
    text = read_text(path)
    mods = set()
    for frm, imp in IMPORT_LINE.findall(text):
        if frm:
            mods.add(frm)
        else:
            mods.update(x.split()[0] for x in imp.split(',') if x.split())
    return tuple(sorted(mods)), bool(SYSPATH_USE.search(text)), '__main__' in text or path.endswith('__main__.py'), max(map(len, RELATIVE.findall(text)), default=0)


def syspath_added(path):
    """파일 하나가 sys.path 에 넣는 값들 → [(절대 경로인가, 경로)]. 못 읽는 파일이면 빈 목록."""
    text = read_text(path)
    try:
        return tuple(syspath_values(ast.parse(text), path))
    except (SyntaxError, ValueError, RecursionError):
        return ()


def real_imports(path):
    """문법으로 확인한 절대 import 의 점 이름들. 못 읽는 파일이면 None."""
    try:
        tree = ast.parse(read_text(path))
    except (SyntaxError, ValueError, RecursionError):
        return None
    out = set()
    for n in ast.walk(tree):
        if isinstance(n, ast.Import):
            out.update(a.name for a in n.names)
        elif isinstance(n, ast.ImportFrom) and not n.level and n.module:
            out.add(n.module)
    return out


# ---- 남의 꾸러미 이름 ----
def declared_dists(root, listing):
    """저장소의 의존 목록에 적힌 배포 이름 — 저장소 안 프로젝트 자신의 이름은 뺀다."""
    deps, local = set(), set()

    def dep(line):
        m = re.match(r'\s*([A-Za-z0-9][A-Za-z0-9._-]*)\s*(?:$|[\[<>=!~;@(#,])', line)
        if m:
            deps.add(norm(m.group(1)))

    for d, names in listing.items():
        here = os.path.join(root, d)
        reqs = [os.path.join(here, n) for n in names if n.startswith('requirements') and n.endswith('.txt')]
        if 'requirements' in names and os.path.isdir(os.path.join(here, 'requirements')):
            sub = os.path.join(here, 'requirements')
            reqs += [os.path.join(sub, n) for n in os.listdir(sub) if n.endswith('.txt')]
        for f in reqs:
            for line in read_text(f).split('\n'):
                dep(line)
        if 'pyproject.toml' in names:
            for sec, key, val in toml_items(read_text(os.path.join(here, 'pyproject.toml'))):
                if (sec == 'project' and key == 'dependencies') or sec in ('project.optional-dependencies', 'dependency-groups') or (sec == 'build-system' and key == 'requires'):
                    for s in strings(val):
                        dep(s)
                elif sec.startswith('tool.poetry') and sec.endswith('dependencies'):
                    deps.add(norm(key))
                elif sec in ('project', 'tool.poetry') and key == 'name':
                    local.update(norm(s) for s in strings(val))
        for fn in ('setup.py', 'setup.cfg', 'tox.ini', 'Pipfile'):
            if fn not in names:
                continue
            text = read_text(os.path.join(here, fn))
            if fn == 'setup.py':
                for block in re.findall(r'(?:install_requires|tests_require|setup_requires|extras_require)\s*=\s*[\[{](.*?)[\]}]', text, re.S):
                    for s in strings(block):
                        dep(s)
                local.update(norm(x) for x in re.findall(r'\bname\s*=\s*["\']([^"\']+)', text))
            elif fn == 'Pipfile':
                for sec, key, _ in toml_items(text):
                    if sec in ('packages', 'dev-packages'):
                        deps.add(norm(key))
            else:
                for sec, key, vals in ini_items(text):
                    if key in ('deps', 'install_requires') or sec == 'options.extras_require':
                        for v in vals:
                            dep(v)
                    elif sec == 'metadata' and key == 'name' and vals:
                        local.add(norm(vals[0]))
    return deps - local


def installed_names(root):
    """ty 가 볼 수 있는 site-packages 의 맨 위 이름들 — 폴더 이름만 읽는다."""
    bases = [os.path.join(root, v, 'lib') for v in ('.venv', 'venv', 'env')]
    bases += [os.path.join(os.environ[k], 'lib') for k in ('VIRTUAL_ENV', 'CONDA_PREFIX') if os.environ.get(k)]
    bases += ['/usr/lib', '/usr/lib64', '/usr/local/lib', '/usr/local/lib64', os.path.join(os.path.expanduser('~'), '.local', 'lib')]
    sites = {sysconfig.get_paths().get(k) for k in ('purelib', 'platlib')}
    for base in bases:
        try:
            pys = [x for x in os.listdir(base) if x.startswith('python')]
        except OSError:
            continue
        sites.update(os.path.join(base, x, s) for x in pys for s in ('site-packages', 'dist-packages'))
    out = set()
    for site in sites:
        try:
            entries = os.listdir(site) if site else []
        except OSError:
            continue
        out.update(e.split('.')[0] for e in entries if not e.endswith(('.dist-info', '.egg-info', '.pth', '.egg-link')))
    return out


class Roots:
    """알아낸 import 뿌리. names: 맨 위 이름 → 그것을 내는 폴더(저장소 안 경로). entries: (폴더, 이름들, 통째로 주는가, 근거)."""

    def __init__(self, root='', entries=()):
        self.root, self.entries = root, list(entries)
        self.names = {n: d for d, names, _, _ in self.entries for n in names}
        self.farms = {}   # 링크 폴더 → 저장소 안 폴더

    def __bool__(self):
        return bool(self.entries)

    def key(self):
        return tuple((d, tuple(names), direct) for d, names, direct, _ in self.entries)

    def note(self):
        # 괄호 안은 값으로 끼워져 옮김 표를 거치지 않는다 — 두 언어에서 함께 읽히게 영어로 적는다
        shown = ['%s(%s%s)' % (d, why, '' if direct else ', %d %s only' % (len(names), 'name' if len(names) == 1 else 'names')) for d, names, direct, why in self.entries]
        return 'Python: import 뿌리를 더해 읽음 — %s%s' % (' · '.join(shown[:8]), ' 외 %d곳' % (len(shown) - 8) if len(shown) > 8 else '')

    def lay(self, scratch):
        """ty 에 줄 절대 경로들. 일부 이름만 주는 폴더는 scratch 아래에 그 이름의 링크만 담아 만든다(scratch 가 없으면 빼 둔다)."""
        out, self.farms = [], {}
        for i, (d, names, direct, _) in enumerate(self.entries):
            here = os.path.join(self.root, d)
            if direct:
                out.append(here)
                continue
            if not scratch:
                continue
            want = {}
            for n in names:
                if os.path.isdir(os.path.join(here, n)):
                    want[n] = os.path.join(here, n)
                for ext in ('.py', '.pyi'):
                    if os.path.isfile(os.path.join(here, n + ext)):
                        want[n + ext] = os.path.join(here, n + ext)
            farm = os.path.join(scratch, str(i))
            try:
                os.makedirs(farm, exist_ok=True)
                for e in list(os.scandir(farm)):
                    if e.is_symlink() and os.readlink(e.path) != want.get(e.name):
                        os.unlink(e.path)
                for name, src in want.items():
                    if not os.path.islink(os.path.join(farm, name)):
                        os.symlink(src, os.path.join(farm, name))
            except OSError:
                continue
            out.append(farm)
            self.farms[farm] = d
        return out

    def aliases(self, rel):
        """저장소 파일 rel 이 링크 폴더에서 보이는 경로들 — 떠 있는 ty 에 바뀜을 알릴 때."""
        out = []
        for farm, d in self.farms.items():
            if rel.startswith(d + '/'):
                sub = rel[len(d) + 1:]
                top = os.path.join(farm, sub.split('/')[0])
                if os.path.islink(top) or os.path.islink(top + '.py'):   # 지운 파일이면 링크만 남아 있다
                    out.append(os.path.join(farm, sub))
        return out


def clear(scratch):
    """링크 폴더를 치운다 — 링크만 지우고 따라 들어가지 않는다."""
    try:
        subs = list(os.scandir(scratch))
    except OSError:
        return
    for sub in subs:
        if sub.is_dir(follow_symlinks=False):
            for e in list(os.scandir(sub.path)):
                if e.is_symlink():
                    os.unlink(e.path)
            try:
                os.rmdir(sub.path)
            except OSError:
                pass
    try:
        os.rmdir(scratch)
    except OSError:
        pass


def find(p, stdlib, cache=None):
    """p: pysites.Project(root · files · dirs · find_at) → Roots. cache: 띄워 둔 읽개의 파일 캐시(도장이 같으면 다시 안 읽는다)."""
    pkg = {f[:-len('/__init__.py')] for f in p.files if f.endswith('/__init__.py')}
    if '__init__.py' in p.fileset:
        pkg.add('')
    # ty 가 스스로 뿌리로 보는 곳 + 실행 환경의 PYTHONPATH
    builtin = [''] + [d for d in ('src', 'python') if d in p.dirs and d not in pkg]
    for x in (os.environ.get('PYTHONPATH') or '').split(os.pathsep):
        if x and os.path.realpath(x).startswith(p.root + os.sep):
            builtin.append(os.path.relpath(os.path.realpath(x), p.root))

    imports, edits, scripts, relative = {}, [], set(), {}
    for rel in p.files:
        path, stamp, hit = os.path.join(p.root, rel), None, None
        if cache is not None:
            try:
                st = os.stat(path)
                stamp = (st.st_mtime_ns, st.st_size)
            except OSError:
                pass
            hit = cache.get(('roots', rel))
        got = hit[1] if hit and hit[0] == stamp else scan_source(path)
        if cache is not None:
            cache[('roots', rel)] = (stamp, got)
        imports[rel] = got[0]
        if got[1]:
            edits.append(rel)
        if got[2]:
            scripts.add(rel)
        if got[3]:
            relative[rel] = got[3]

    regular, spaces = {}, {}   # 이름 → 그 이름의 꾸러미 · 모듈이 있는 폴더 / __init__ 없는 폴더만 있는 곳
    for f in p.files:
        d, _, name = f.rpartition('/')
        if name != '__init__.py':
            regular.setdefault(name[:-3], set()).add(d)
        elif d:
            up, _, pkgname = d.rpartition('/')
            regular.setdefault(pkgname, set()).add(up)
    for d in p.dirs:
        if d not in pkg:
            up, _, name = d.rpartition('/')
            spaces.setdefault(name, set()).add(up)

    def at(d, parts):
        return p.find_at(split_dir(d), parts)

    def ancestors(rel):
        d = rel.split('/')[:-1]
        return ['/'.join(d[:k]) for k in range(len(d), -1, -1)]

    def resolvable(rel, parts):   # ty 가 지금 풀 수 있는가: 제 뿌리 · 꾸러미가 아닌 위 폴더
        return any(at(b, parts) for b in builtin) or any(at(a, parts) for a in ancestors(rel) if a not in pkg)

    importers, need = {}, []
    for rel, mods in imports.items():
        for mod in mods:
            top = mod.split('.')[0]
            importers.setdefault(top, set()).add(rel)
            if top in stdlib or top in OLD_STDLIB or top in SKIP_NAMES or not (top in regular or top in spaces):
                continue
            if not resolvable(rel, mod.split('.')):
                need.append((rel, mod))
    if not need:
        return Roots()
    seen = {}
    for rel in {r for r, _ in need}:
        # 띄워 둔 읽개는 고칠 때마다 다시 부른다 — 안 바뀐 파일은 다시 파싱하지 않는다
        stamp = cache[('roots', rel)][0] if cache is not None else None
        hit = cache.get(('real', rel)) if cache is not None else None
        seen[rel] = hit[1] if hit and hit[0] == stamp else real_imports(os.path.join(p.root, rel))
        if cache is not None:
            cache[('real', rel)] = (stamp, seen[rel])
    need = [(rel, mod) for rel, mod in need if seen[rel] is None or mod in seen[rel]]
    if not need or user_sets_paths(p.root):
        return Roots()

    listing = {}
    for d in p.dirs | {''}:
        try:
            listing[d] = set(os.listdir(os.path.join(p.root, d)))
        except OSError:
            pass
    declared = {}

    def declare(path, why):
        rel = os.path.relpath(os.path.normpath(path), p.root).replace(os.sep, '/')
        rel = '' if rel == '.' else rel
        if rel in p.dirs and rel not in builtin:
            declared.setdefault(rel, why)

    for d in sorted(listing):
        here = os.path.join(p.root, d) if d else p.root
        for raw, why in config_paths(here, listing[d]):
            declare(os.path.join(here, raw), why)
    for rel in sorted(edits):
        # 띄워 둔 읽개는 고칠 때마다 다시 부른다 — 안 바뀐 파일은 다시 파싱하지 않는다
        stamp = cache[('roots', rel)][0] if cache is not None else None
        hit = cache.get(('syspath', rel)) if cache is not None else None
        values = hit[1] if hit and hit[0] == stamp else syspath_added(os.path.join(p.root, rel))
        if cache is not None:
            cache[('syspath', rel)] = (stamp, values)
        here = os.path.join(p.root, os.path.dirname(rel))
        for absolute, raw in values:
            if absolute:
                declare(raw, 'sys.path: ' + rel)
                continue
            tries = [x for x in {os.path.normpath(os.path.join(here, raw)), os.path.normpath(os.path.join(p.root, raw))} if os.path.isdir(x)]
            if len(tries) == 1:   # 어느 폴더에서 돌리는지 모른다 — 한 곳에만 있을 때
                declare(tries[0], 'sys.path: ' + rel)

    dists = declared_dists(p.root, listing)
    third = set(dists)
    for d in dists:
        third.add(norm(DIST_IMPORT.get(d, d)))
        if d.startswith('python_'):
            third.add(d[len('python_'):])
    installed = installed_names(p.root) | POPULAR

    def outside(name):   # 표준 라이브러리 · 남의 꾸러미 이름
        return name in stdlib or name in OLD_STDLIB or name in installed or norm(name) in third

    def path_able(d):   # sys.path 에 놓일 법한 폴더
        return d in builtin or d in declared or (d not in pkg and test_top(d) is None)

    memo = {}

    def contested(name, d):
        """d 의 name 을 내놓으면 누군가의 import 가 다른 곳에서 d 로 옮겨 갈 수 있는가."""
        k = (name, d)
        if k in memo:
            return memo[k]
        reg, ns = regular.get(name, ()), spaces.get(name, ())
        others = set(reg) if d in reg else set(reg) | set(ns)
        bad = any(o != d and path_able(o) for o in others) or any(b != d and (b in reg or b in ns) for b in builtin)
        top = test_top(d)
        for rel in importers.get(name, ()):
            if bad:
                break
            parts = rel.split('/')[:-1]
            # 그 파일에서 저절로 뿌리가 되는 곳: 꾸러미가 아닌 위 폴더, 그리고 제 폴더(꾸러미 안이면 직접 돌리는 스크립트일 때만 — 꾸러미의 모듈은 옆 파일을 이름만으로 못 가져온다)
            own = '/'.join(parts)
            natural = ['/'.join(parts[:k]) for k in range(len(parts)) if '/'.join(parts[:k]) not in pkg]
            me = own + '/' + name if own else name
            if own not in pkg or (rel in scripts and rel != me + '.py' and not rel.startswith(me + '/')):
                natural.append(own)
            bad = any(a != d and (a in reg or a in ns) for a in natural) or (top is not None and not rel.startswith(top + '/'))
        memo[k] = bad
        return bad

    wanted = {}   # 폴더 → 내놓을 이름들
    for rel, mod in need:
        parts = mod.split('.')
        name = parts[0]
        inferred = [d for d in set(regular.get(name, ())) | set(spaces.get(name, ()))
                    if d not in builtin and d not in pkg and (test_top(d) is None or rel.startswith(test_top(d) + '/')) and at(d, parts)]
        packaged = [d for d in inferred if d in regular.get(name, ())]
        # 꾸러미 · 모듈이 있으면 그것, 없으면 __init__ 없는 폴더는 `a.b` 까지 파일로 맞을 때만
        inferred = packaged or [d for d in inferred if len(parts) > 1 and at(d, parts)[0] == 'file']
        for d in set(inferred) | {d for d in declared if at(d, parts)}:
            if not outside(name) and not contested(name, d):
                wanted.setdefault(d, set()).add(name)

    entries = []
    for d in sorted(wanted):
        names = wanted[d]
        if d not in declared:   # 설정에 없는 낱 모듈 파일은 이름 하나만으로는 근거가 약하다(같은 이름의 적지 않은 바깥 꾸러미일 수 있다)
            single = {n for n in names if d + '/' + n + '.py' in p.fileset}
            if len(single) < 2:
                names = names - single
        if not names or not d:
            continue
        # 뿌리가 되면 그 안의 파일은 d 아래 이름을 갖는다 — 상대 import 가 d 자리까지 올라가면(d/a.py 의 `from .b`) 지금 푸는 것을 ty 가 못 풀게 되므로 링크 폴더로 준다
        direct = not any(rel.startswith(d + '/') and level > rel[len(d) + 1:].count('/') for rel, level in relative.items())
        for e in listing.get(d, ()) if direct else ():
            stem, dot, ext = e.partition('.')
            if (dot and ext not in ('py', 'pyi')) or (not dot and not os.path.isdir(os.path.join(p.root, d, e))) or not stem.isidentifier() or stem in ('__init__', '__pycache__'):
                continue
            # 표준 라이브러리 이름은 ty 의 표준 자료 안 import 까지 가린다. 그 밖은 저장소에서 가져오는 이름일 때만 옮겨 갈 것이 있다
            if stem in stdlib or stem in OLD_STDLIB or (stem in importers and (outside(stem) or contested(stem, d))):
                direct = False
                break
        entries.append((d, sorted(names), direct, declared.get(d, 'package import')))
    return Roots(p.root, entries)
