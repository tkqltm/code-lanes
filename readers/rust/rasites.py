# code-lanes Rust 읽개의 둘째 단계 — code-lanes-rsyn(문법)이 못 푼 지점(메서드 부름 · 못 푼 경로)만 rust-analyzer 에 '정의로 가기'로 묻는다.
# 쓰는 법: python3 -I rasites.py <Cargo 뿌리> <rsyn 줄.tsv> <rsyn 지점.tsv> <출력.tsv> --ra <rust-analyzer> [--files <파일 목록>]
#   --files: 그릴 파일(뿌리 기준, 줄마다 하나). 답이 이 밖(vendor · target · 의존 크레이트)이면 긋지 않는다.
#            '../…' 로 적은 것은 같은 프로젝트의 옆 크레이트(path 의존) 파일 — 목록에 있으면 뿌리 밖이어도 긋는다.
# 출력: rsyn 줄 + 엔진이 더한 줄(쓴파일 \t 줄 \t 정의파일 \t 이름 \t call|use \t 정의 줄).
# 엔진 답이 프로젝트 안 서로 다른 정의 둘 이상이면 버린다(짐작으로 긋지 않음). 그 자리 글자가 이름과 다르면 버린다.
# 표준 오류: 마지막에 요약 한 줄, 답이 모자란 까닭은 "알림: " 으로 시작하는 줄. 표준 라이브러리만 쓴다.
import collections, json, os, queue, re, shutil, subprocess, sys, tempfile, threading, time, urllib.parse

A = sys.argv[1:]


def opt(k):
    if k in A:
        i = A.index(k)
        v = A[i + 1]
        del A[i:i + 2]
        return v
    return None


ra, files_p = opt('--ra'), opt('--files')
if len(A) != 4 or not ra:
    print('쓰는 법: python3 -I rasites.py <Cargo 뿌리> <rsyn 줄.tsv> <rsyn 지점.tsv> <출력.tsv> --ra <rust-analyzer> [--files <목록>]', file=sys.stderr)
    sys.exit(2)
root = os.path.realpath(A[0])
syn_rows, sites_tsv, out = A[1], A[2], A[3]
# 가볍게: 빌드 스크립트 · proc macro · 미리 데우기 · 저장 검사 · 진단을 끈다(정확도 손실 없이 메모리 · 시간을 줄임)
CFG = {'cargo': {'buildScripts': {'enable': False}}, 'procMacro': {'enable': False}, 'cachePriming': {'enable': False},
       'checkOnSave': False, 'diagnostics': {'enable': False}}
# 지도를 보려고 물었을 뿐인데 crate 를 내려받지 않는다(망이 없으면 되풀이해 기다려 첫 지도가 10분 가까이 걸린다). ~/.cargo 에 있는 것만 읽고, 없으면 의존 없이 읽는다.
# 받아도 되면 CARGO_NET_OFFLINE=false — cargo 는 이 값으로 true · false 두 글자만 받고 1 · yes · 빈 글은 오류로 끝난다. 그래서 false 라고 적은 것만 허락으로 보고 나머지는 true 로 맞춘다
offline = os.environ.get('CARGO_NET_OFFLINE') != 'false'
# rustup 도 마찬가지 — 저장소의 rust-toolchain.toml 이 안 깔린 도구 모음을 고르면 rustup 은 그것을 통째로 내려받는다. 1.28 부터는 AUTO_INSTALL 로 끄고,
# 그 값을 모르는 옛 판은 받을 곳을 없앤다(깔린 도구 모음을 고르는 데에는 쓰지 않는 값이다).
if offline:
    os.environ['CARGO_NET_OFFLINE'] = 'true'
    os.environ['RUSTUP_AUTO_INSTALL'] = '0'
    os.environ['RUSTUP_DIST_SERVER'] = 'http://127.0.0.1:9'
# 일꾼 수: rust-analyzer 는 기본으로 코어 수만큼 일꾼을 띄운다(48코어 기계에서 마흔여덟). CODE_LANES_RA_THREADS=<수> 로 묶을 수 있다 — 답은 줄 단위로 같고
# CPU 시간이 준다(열여섯: fish 111 → 78초 · just 67 → 58초 · zellij 963 → 690초) 그러나 걸리는 시간은 같거나 늘어(zellij +5% · ripgrep +14%, 여덟이면 zellij +13% ·
# fish +25%) 처음 짓기 시간을 앞세워 기본은 묶지 않는다. 한 번 짓고 나면 엔진을 바로 거두므로 이 CPU 는 짓는 동안 몇십 초뿐이다.
_t = os.environ.get('CODE_LANES_RA_THREADS', '').strip()
if _t.isdigit() and int(_t) > 0:
    CFG['numThreads'] = int(_t)
# 표준 라이브러리 소스(library/): 통째로 읽으면 rust-analyzer 가 cargo metadata 로 표준 라이브러리의 시험 꾸러미(coretests · alloctests)와
# stdarch(core::arch — 기계 명령 함수 수천 개)까지 올려 최고 메모리가 한 저장소에서 540 → 760MB 로 늘고 읽는 시간도 늘어난다.
# 기본(lite)은 library/ 의 모든 항목을 그대로 잇되 시험 꾸러미 둘을 빼고, 저장소 글에 arch:: · _mm · __m128 같은 말이 하나도 없으면 stdarch 도 뺀다
# (Cargo.toml 이 있는 작업 공간 꼴이라 hashbrown · libc 같은 바깥 의존이 그대로 풀려 HashMap · HashSet 의 K · V 타입이 남는다).
# 다섯 저장소(ripgrep · just · fish · zellij · 하나 더)에서 통째로 읽을 때와 답이 줄 단위로 같았고 rust-analyzer 최고 메모리는 7~22% 줄었다(zellij 3588 → 3237MB). core::arch 를 쓰는 곳에서는 stdarch 를 남긴다.
# CODE_LANES_RA_SYSROOT=full 은 통째로 읽기, =trim 은 core · alloc · std 곁 꾸러미만 이은 더 가벼운 폴더(Cargo.toml 없음 — 바깥 의존이 풀리지 않아
# HashMap · HashSet 에서 나온 타입의 K · V 자리가 {unknown} 이 되어 그 값에 부르는 메서드 선이 빠진다. 메모리를 정확도보다 앞세울 때만).
# 줄인 폴더로 읽었더니 표준 라이브러리 탓의 알림이 나오면 이 스크립트를 안 줄이고 처음부터 다시 돈다.
SYSROOT_CRATES = ('core', 'alloc', 'std', 'proc_macro', 'panic_abort', 'panic_unwind', 'unwind', 'test', 'std_detect')
ARCH_WORDS = re.compile(rb'\barch\s*::|::\s*arch\b|\bcore_arch\b|\b_mm\d*_|\b__m(?:64|128|256|512)')
ARCH_SCAN_CAP = 64 << 20   # 이만큼까지만 훑는다 — 넘으면 있는 것으로 보고 stdarch 를 남긴다


def mentions_arch():
    """저장소 글(.rs)에 core::arch 를 쓰는 말이 있나 — 확실히 없다고 못 하면 True."""
    if fileset is not None:
        rels = list(fileset)
    else:
        rels = []
        for d, ds, fs in os.walk(root):
            ds[:] = [x for x in ds if x not in ('target', '.git')]
            rels.extend(os.path.relpath(os.path.join(d, f), root) for f in fs if f.endswith('.rs'))
    seen = 0
    for rel in rels:
        try:
            with open(os.path.join(root, rel), 'rb') as f:
                b = f.read()
        except OSError:
            continue
        seen += len(b)
        if seen > ARCH_SCAN_CAP or ARCH_WORDS.search(b):
            return True
    return False


def trimmed_sysroot(into):
    """표준 라이브러리 소스를 줄여 이은 폴더(into 아래) — 못 만들면 None(통째로 읽는다)."""
    mode = os.environ.get('CODE_LANES_RA_SYSROOT', '').strip()
    if mode == 'full':
        return None
    try:
        r = subprocess.run(['rustc', '--print', 'sysroot'], cwd=root, capture_output=True, text=True, timeout=30)
        lib = os.path.join(r.stdout.strip(), 'lib', 'rustlib', 'src', 'rust', 'library')
        if r.returncode != 0 or not r.stdout.strip() or not all(os.path.isdir(os.path.join(lib, c)) for c in ('core', 'alloc', 'std')):
            return None
        out = os.path.join(into, 'sysroot-src')
        os.makedirs(out)
        if mode == 'trim':
            for c in SYSROOT_CRATES:
                if os.path.isdir(os.path.join(lib, c)):
                    os.symlink(os.path.join(lib, c), os.path.join(out, c))
            return out
        drop = {'coretests', 'alloctests'}
        if not mentions_arch():
            drop.add('stdarch')
        for e in os.listdir(lib):
            if e not in drop and e != 'Cargo.toml':
                os.symlink(os.path.join(lib, e), os.path.join(out, e))
        tx = open(os.path.join(lib, 'Cargo.toml'), encoding='utf-8').read()
        m = re.search(r'(members\s*=\s*\[)(.*?)(\])', tx, re.S)
        if not m:
            return None
        names = [n for n in re.findall(r'"([^"]+)"', m.group(2)) if os.path.isdir(os.path.join(out, n))]
        tx = tx[:m.start()] + m.group(1) + ''.join('\n  "%s",' % n for n in names) + '\n' + m.group(3) + tx[m.end():]
        with open(os.path.join(out, 'Cargo.toml'), 'w', encoding='utf-8') as w:
            w.write(tx)
        return out
    except (OSError, subprocess.SubprocessError):
        return None


def ra_runs():
    """rust-analyzer 가 이 폴더에서 정말 도는가 → (도는가, 까닭). rustup 은 부품이 안 깔렸어도 같은 이름의 껍데기를 늘 두어, 파일이 있는 것만으로는 모른다."""
    try:
        r = subprocess.run([ra, '--version'], cwd=root, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors='replace', timeout=60)
    except (OSError, subprocess.SubprocessError) as e:
        return False, str(e)
    return r.returncode == 0, (r.stderr.strip().splitlines() or [''])[0]


def ra_usable():
    """도는가 → (도는가, 까닭). 저장소가 고른 도구 모음이 안 깔렸거나 거기에 rust-analyzer 가 없으면 쓰는 사람의 기본 도구 모음 것으로 돈다 —
    이름을 푸는 데에는 어느 판이든 같은 소스를 읽는다."""
    ok, why = ra_runs()
    rustup = os.path.join(os.path.dirname(ra), 'rustup')
    rustup = rustup if os.path.isfile(rustup) else shutil.which('rustup')
    if ok or os.environ.get('RUSTUP_TOOLCHAIN') or not rustup:
        return ok, why
    try:
        r = subprocess.run([rustup, 'default'], cwd=root, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors='replace', timeout=60)
    except (OSError, subprocess.SubprocessError):
        return False, why
    if r.returncode != 0 or not r.stdout.strip():
        return False, why
    os.environ['RUSTUP_TOOLCHAIN'] = r.stdout.split()[0]
    if ra_runs()[0]:
        return True, ''
    del os.environ['RUSTUP_TOOLCHAIN']
    return False, why


T0 = time.time()
notes = []
rows = lambda path: [l.rstrip('\n').split('\t') for l in open(path, encoding='utf-8') if l.strip()]
base, sites = rows(syn_rows), rows(sites_tsv)
fileset = None
if files_p:
    fileset = {l.strip() for l in open(files_p, encoding='utf-8') if l.strip()}

text = {}


def lines_of(rel):
    if rel not in text:
        try:
            text[rel] = open(os.path.join(root, rel), encoding='utf-8', errors='replace').read().split('\n')
        except OSError:
            text[rel] = []
    return text[rel]


def uri(rel):
    return 'file://' + urllib.parse.quote(os.path.join(root, rel))


def rel_of(u):
    p = os.path.realpath(urllib.parse.unquote(urllib.parse.urlparse(u).path))
    r = os.path.relpath(p, root).replace(os.sep, '/')
    if fileset is None:
        return r if p.startswith(root + os.sep) else None
    return r if r in fileset else None


def write(extra):
    with open(out, 'w', encoding='utf-8') as w:
        for x in base + extra:
            w.write('\t'.join(x) + '\n')


def finish(extra, summary):
    write(extra)
    for x in notes:
        print('알림: ' + x, file=sys.stderr)
    print(summary, file=sys.stderr)


def give_up(why, note):
    """엔진 답 없이 문법 줄만 내고 끝낸다. `unasked ` 줄은 code-lanesd 가 뿌리마다의 수를 더해 AI 답의 구멍 줄로 만든다(why = missing · failed)."""
    notes.append(note)
    print('unasked %s %d' % (why, len(sites)), file=sys.stderr)
    finish([], 'Rust: 문법 줄만')
    sys.exit(0)


if not sites:
    finish([], 'Rust: 물어볼 지점 없음')
    sys.exit(0)

ok, why = ra_usable()
if not ok:
    give_up('missing', 'Rust: rust-analyzer 를 못 띄워 문법으로 못 푼 지점 %d곳(메서드 부름 등)을 확인하지 못했다 — %s' % (len(sites), why))

target = tempfile.mkdtemp(prefix='code-lanes-ra-')   # cargo metadata 가 쓰는 target — 저장소를 건드리지 않게
log = tempfile.TemporaryFile()
# 잠금 파일이 없는 저장소에서 cargo metadata 는 뿌리에 Cargo.lock 을 새로 쓴다. 지도를 보려고 물었을 뿐인데 남의 저장소에 파일을 두지 않게,
# 이 값을 아는 cargo(1.100 에서 확인)는 임시 폴더에 쓰게 하고, 모르는 옛 판(1.85 까지)이 쓴 것은 tidy 가 거둔다.
cargo_lock = os.path.join(root, 'Cargo.lock')
own_lock = os.path.join(target, 'Cargo.lock')
no_lock = not os.path.lexists(cargo_lock)
if no_lock:
    os.environ['CARGO_RESOLVER_LOCKFILE_PATH'] = own_lock
T_READY = None


def tidy():
    """임시 폴더와, 우리가 읽는 동안 저장소에 새로 생긴 cargo 의 잠금 파일을 지운다. 다 읽은 뒤에 생긴 것은 쓰는 사람의 것이라 두고, 처음부터 있던 것은 보지도 않는다.
    우리 cargo 가 임시 폴더에 썼으면 저장소에 생긴 것은 그 사이 쓰는 사람의 cargo 가 만든 것이다 — 지우지 않는다."""
    ours_elsewhere = os.path.lexists(own_lock)
    shutil.rmtree(target, ignore_errors=True)
    if not no_lock or ours_elsewhere:
        return
    try:
        with open(cargo_lock, encoding='utf-8') as f:
            made = '@generated by Cargo' in f.readline()
        if made and (T_READY is None or os.stat(cargo_lock).st_mtime <= T_READY):
            os.remove(cargo_lock)
    except (OSError, UnicodeDecodeError):
        pass


trimmed = trimmed_sysroot(target)
if trimmed:
    CFG['cargo']['sysrootSrc'] = trimmed
try:
    # MALLOC_ARENA_MAX: glibc malloc 이 일꾼 스레드마다 할당 구역을 늘려 최대 메모리가 부푼다 — 둘로 묶으면 답은 같고
    # 최대 메모리가 줄어든다(goblin 704 → 619MB, ws 996 → 725MB). 이미 정해 두었으면 그 값을 따른다.
    p = subprocess.Popen([ra], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, cwd=root,
                         env=dict({'MALLOC_ARENA_MAX': '2'}, **dict(os.environ, CARGO_TARGET_DIR=target)))
except OSError as e:
    tidy()
    give_up('failed', 'Rust: rust-analyzer 를 못 띄워 문법으로 못 푼 지점 %d곳(메서드 부름 등)을 확인하지 못했다 — %s' % (len(sites), e))
inbox = queue.Queue()


def reader():
    f = p.stdout
    while True:
        hdr = {}
        while True:
            line = f.readline()
            if not line:
                inbox.put(None)
                return
            line = line.decode('ascii', 'replace').strip()
            if not line:
                break
            k, _, v = line.partition(':')
            hdr[k.lower()] = v.strip()
        try:
            inbox.put(json.loads(f.read(int(hdr.get('content-length', 0)))))
        except ValueError:
            continue


threading.Thread(target=reader, daemon=True).start()
lock = threading.Lock()


def send(msg):
    b = json.dumps(msg).encode('utf-8')
    with lock:
        p.stdin.write(b'Content-Length: %d\r\n\r\n' % len(b) + b)
        p.stdin.flush()


nid = [0]
results = {}
status = {'quiescent': None, 'seen_busy': False, 'dead': False, 'health': 'ok', 'message': ''}


def request(method, params):
    nid[0] += 1
    send({'jsonrpc': '2.0', 'id': nid[0], 'method': method, 'params': params})
    return nid[0]


def handle(m):
    if 'id' in m and 'method' in m:   # 서버가 묻는 것
        r = [CFG for _ in m['params']['items']] if m['method'] == 'workspace/configuration' else None
        send({'jsonrpc': '2.0', 'id': m['id'], 'result': r})
    elif 'id' in m:
        results[m['id']] = m
    elif m.get('method') == 'experimental/serverStatus':
        q = m['params'].get('quiescent')
        status['quiescent'] = q
        if not q:
            status['seen_busy'] = True
        if m['params'].get('health') in ('warning', 'error'):   # 작업 공간을 못 읽음(cargo metadata 실패 등)
            status['health'] = m['params']['health']
            status['message'] = (m['params'].get('message') or '').strip()


def pump(until, timeout):
    end = time.time() + timeout
    while not until():
        try:
            m = inbox.get(timeout=max(0.01, end - time.time()))
        except queue.Empty:
            return False
        if m is None:
            status['dead'] = True
            return False
        handle(m)
        if time.time() > end:
            return False
    return True


def stop():
    try:
        sid = request('shutdown', None)
        pump(lambda: sid in results, 30)
        send({'jsonrpc': '2.0', 'method': 'exit'})
    except OSError:
        pass
    try:
        p.wait(timeout=30)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    tidy()


def kill():
    """답을 다 받은 뒤에는 엔진에게 끝내라고 하지 않고 바로 죽인다. 정중한 끝내기(shutdown)는 분석 기억을 모두 거두느라 0.7초쯤 걸리는데,
    엔진은 디스크에 쓰는 것이 없고(읽기만 한다) 엔진이 부른 cargo 가 쓴 것은 tidy 가 치운다. 죽은 것을 거두는 데는 0.1초 안쪽이다."""
    try:
        p.kill()
    except OSError:
        pass
    p.wait()
    tidy()


def log_tail():
    try:
        log.seek(0)
        return ' / '.join(log.read().decode('utf-8', 'replace').strip().splitlines()[-2:])
    except OSError:
        return ''


root_uri = 'file://' + urllib.parse.quote(root)
hello = {
    'processId': os.getpid(), 'rootUri': root_uri, 'workspaceFolders': [{'uri': root_uri, 'name': 'w'}],
    'initializationOptions': CFG,
    'capabilities': {'general': {'positionEncodings': ['utf-32', 'utf-16']}, 'experimental': {'serverStatusNotification': True},
                     'window': {'workDoneProgress': True}, 'workspace': {'configuration': True},
                     'textDocument': {'definition': {'linkSupport': True}}}}
try:
    iid = request('initialize', hello)
except OSError:   # 첫 말을 받기도 전에 끝난 엔진 — 여기서 오류로 끊기면 그 사이 cargo 가 쓴 잠금 파일을 못 치운다
    iid = None
if not pump(lambda: iid in results, 120) or 'error' in results[iid]:
    said = log_tail()
    stop()
    give_up('failed', 'Rust: rust-analyzer 가 시작하지 못해 문법으로 못 푼 지점 %d곳을 확인하지 못했다 — %s' % (len(sites), said))
enc = (results[iid].get('result') or {}).get('capabilities', {}).get('positionEncoding', 'utf-16')
send({'jsonrpc': '2.0', 'method': 'initialized', 'params': {}})
ready = pump(lambda: status['quiescent'] and (status['seen_busy'] or status['health'] != 'ok'), 900)
T_READY = time.time()
if trimmed and status['health'] != 'ok' and 'sysroot' in status['message'].lower():
    stop()   # 줄인 표준 라이브러리로는 작업 공간을 못 읽었다 — 통째로 읽게 처음부터 다시
    os.environ['CODE_LANES_RA_SYSROOT'] = 'full'
    os.execv(sys.executable, getattr(sys, 'orig_argv', None) or [sys.executable, '-I'] + sys.argv)
if status['health'] != 'ok':
    # 예: 의존 크레이트를 못 받아 cargo metadata 가 실패 → 의존 없이 읽음(그 타입을 거치는 부름 선이 빠질 수 있음)
    ml = [l.strip() for l in status['message'].splitlines() if l.strip()]
    why = ' / '.join(([ml[0]] if ml else []) + [l for l in ml if l.startswith('error')][:1])
    notes.append('Rust: rust-analyzer 가 작업 공간을 다 읽지 못했다(%s, 답이 모자랄 수 있음) — %s' % (status['health'], why[:400]))
    # 구멍 줄(AI 답에 그대로 실린다) — 의존 crate 가 하나도 없으면 ripgrep 에서 선 4,259개 중 290개가 빠졌다.
    # 표준 라이브러리 쪽만 못 읽었을 때는 cargo fetch 로 고쳐지지 않는다: 소스(rust-src)가 없으면 그것을 깔라고 하고, 소스는 있는데 표준 라이브러리가
    # 기대는 crate(hashbrown …)만 없는 것은 프로젝트의 부름에 닿지 않아 말하지 않는다.
    heads = [l for l in ml if l.startswith(('Failed ', 'Workspace '))]
    if not heads or any('sysroot' not in l for l in heads):
        notes.append('gap rs: Rust: rust-analyzer could not read the whole workspace (crates it depends on may not be downloaded), so calls through their types can be missing. Use search, or run `cargo fetch`: the next change to a Rust file reads them.')
    if any("can't load standard library" in l for l in ml):
        notes.append('gap rs: Rust: the source of the standard library is not installed, so calls through its types (Vec, Option, iterators) can be missing. Use search. To resolve them: `rustup component add rust-src`, then change a Rust file.')
if not ready:
    notes.append('Rust: rust-analyzer 가 %s 작업 공간을 다 읽지 못한 채 물었다(답이 모자랄 수 있음) — %s' % (
        '끝나서' if status['dead'] else '15분 안에', log_tail()))


def char_col(rel, line0, col):   # rsyn 열(글자 수) → 협상한 단위
    if enc == 'utf-32':
        return col
    ls = lines_of(rel)
    s = ls[line0][:col] if 0 <= line0 < len(ls) else ''
    return len(s.encode('utf-16-le')) // 2 if enc == 'utf-16' else len(s.encode())


def to_chars(rel, line0, c):
    if enc == 'utf-32':
        return c
    ls = lines_of(rel)
    s = ls[line0] if 0 <= line0 < len(ls) else ''
    if enc == 'utf-16':
        return len(s.encode('utf-16-le')[:2 * c].decode('utf-16-le', errors='ignore'))
    return len(s.encode()[:c].decode(errors='ignore'))


def answer(r, name):
    """답 → ('ok', (rel, 정의 줄)) | (까닭, None)."""
    locs = r if isinstance(r, list) else [r] if isinstance(r, dict) else []
    found = set()
    outside = False
    for x in locs:
        if not isinstance(x, dict):
            continue
        u = x.get('targetUri') or x.get('uri')
        rg = x.get('targetSelectionRange') or x.get('range')
        if not u or not rg:
            continue
        rel = rel_of(u)
        if rel is None:
            outside = True
            continue
        L = rg['start']['line']
        ls = lines_of(rel)
        nm = ls[L][to_chars(rel, L, rg['start']['character']):to_chars(rel, L, rg['end']['character'])] if 0 <= L < len(ls) else ''
        found.add((rel, L, nm))
    if not found:
        return ('outside' if outside else 'none', None)
    if len(found) > 1 or outside:   # 같은 자리를 겹쳐 답한 것만 하나로 본다
        return ('many', None)
    rel, L, nm = next(iter(found))
    if nm != name:
        return ('name≠', None)
    return ('ok', (rel, str(L + 1)))


def spread(batch):
    """물음 차례 — 파일마다 하나씩 돌려 가며 보낸다. 같은 파일의 지점을 줄줄이 보내면 엔진의 일꾼들이 같은 모듈 · 함수의 계산을
    함께 기다리고, 앞쪽 크레이트의 정의 표만 먼저 짓는다. 돌려 보내면 처음부터 여러 크레이트의 표 짓기가 나란히 시작된다.
    답은 지점 번호로 맞춰 받으므로 결과는 차례와 무관하다."""
    by = collections.OrderedDict()
    for k, b in enumerate(batch):
        by.setdefault(b[0], []).append(k)
    ring, out = collections.deque(iter(l) for l in by.values()), []
    while ring:   # 파일마다 하나씩 돌려 뽑는다 — 전체 지점 수에 비례하는 일(큰 파일 하나 + 파일 수천 개여도 느려지지 않는다)
        it = ring.popleft()
        k = next(it, None)
        if k is not None:
            out.append(k)
            ring.append(it)
    return out


def ask(batch, window=256, rounds=4):
    """창을 늘 가득 채워 묻는다 — 가장 오래된 물음을 기다리는 동안 먼저 온 답도 바로 받아 새 물음으로 메운다.
    오류 답(저장 중 ContentModified 등)은 다음 차례에 다시 묻는다."""
    got = [None] * len(batch)
    todo = spread(batch)
    for _ in range(rounds):
        retry, pending = [], {}
        it = iter(todo)

        def fill():
            while len(pending) < window:
                k = next(it, None)
                if k is None:
                    return
                f, l, c = batch[k][0], int(batch[k][1]), int(batch[k][2])
                pending[request('textDocument/definition', {'textDocument': {'uri': uri(f)},
                                                            'position': {'line': l - 1, 'character': char_col(f, l - 1, c)}})] = k
        fill()
        while pending:
            if not pump(lambda: bool(results.keys() & pending.keys()), 300):
                raise TimeoutError('rust-analyzer 가 답하지 않음')
            for rid in results.keys() & pending.keys():
                k = pending.pop(rid)
                r = results.pop(rid)
                if 'error' in r:
                    retry.append(k)
                    continue
                got[k] = answer(r.get('result'), batch[k][3])
            fill()
        todo = retry
        if not todo:
            break
    for k in todo:
        got[k] = ('error', None)
    return got, len(todo)


def kind_of(tag):
    """묻는 지점은 모두 부름 식의 함수 자리다(rsyn 꼬리표 method · path-unresolved · trait-path · self-in-trait) —
    줄 글자에 `이름(` 이 있는지 보지 않는다(중첩 제네릭 `f::<Vec<u8>>(` · 줄 바꿈에서 틀림)."""
    return 'call' if tag in ('method', 'path-unresolved', 'trait-path', 'self-in-trait') else 'use'


T_ASK = time.time()
try:
    ans, failed = ask(sites)
except (TimeoutError, OSError) as e:
    said = log_tail()
    stop()
    give_up('failed', 'Rust: rust-analyzer 가 도중에 멈춰 문법으로 못 푼 지점 %d곳을 확인하지 못했다 — %s %s' % (len(sites), e, said))
T_ANS = time.time()
if failed:
    notes.append('Rust: rust-analyzer 가 지점 %d곳에 끝내 오류로 답해 그 자리 선을 놓쳤다' % failed)
# 문법 읽개의 짐작 줄(7칸 INFERRED)은 엔진이 그 자리(쓴 파일, 줄, 이름)에 답을 냈으면 버린다 — 답이 그 정의면 아래에서
# 확정 줄로 들어가고(짐작 줄이 남으면 지도 만들기가 먼저 온 짐작만 남긴다), 딴 곳(프로젝트 밖 · 여러 곳)이면 짐작이 틀린 것이다.
# 엔진이 모른다('none' · 'error')고 한 자리의 짐작만 남는다.
guess = lambda x: len(x) > 6 and x[6] == 'INFERRED'
answered = {(s[0], s[1], s[3]) for s, (st, _) in zip(sites, ans) if st not in ('none', 'error')}
base = [x for x in base if not (guess(x) and (x[0], x[1], x[3]) in answered)]
# 겹침은 종류까지 같을 때만 — 문법 줄이 같은 (쓴 파일, 줄, 정의 파일, 이름)을 부름 아닌 것(use: 필드 이름 `span:` 등)으로만
# 적었어도, 엔진이 부름 식의 함수 자리로 푼 답은 부름 줄로 더한다(regex-syntax `span: ast.span().with_end(..)` 2곳을 버리던 것).
# 정의 줄까지 본다: 한 줄이 같은 파일의 `new` 둘을 부르면 두 줄이다(정의 줄 없는 문법 줄은 어느 것인지 모르니 엔진 답을 더한다).
have = {tuple(x[:6]) for x in base if not guess(x)}
add = []
for s, (st, at) in zip(sites, ans):
    f, l, n = s[0], s[1], s[3]
    k = kind_of(s[4] if len(s) > 4 else '')
    if st == 'ok' and at[0] != f and (f, l, at[0], n, k, at[1]) not in have:
        add.append([f, l, at[0], n, k, at[1]])
        have.add((f, l, at[0], n, k, at[1]))
# 같은 자리에 엔진이 모른 지점이 함께 있어 남은 짐작이 더한 확정 줄과 겹치면 짐작을 뺀다
sure = {(x[0], x[1], x[2], x[3]) for x in add}
base = [x for x in base if not (guess(x) and (x[0], x[1], x[2], x[3]) in sure)]
hwm = ''
try:
    hwm = [x for x in open('/proc/%d/status' % p.pid) if x.startswith('VmHWM')][0].split(':')[1].strip()
except (OSError, IndexError):
    pass
kill()   # 답을 다 받았다 — 정중한 끝내기를 기다리지 않는다
st = collections.Counter(a[0] for a in ans)
finish(add, 'Rust(rust-analyzer): 준비 %.1f초 · 지점 %d 묻기 %.1f초 · 답 %s · 더한 줄 %d · 최대 메모리 %s · 모두 %.1f초' % (
    T_READY - T0, len(sites), T_ANS - T_ASK, dict(st), len(add), hwm or '?', time.time() - T0))
