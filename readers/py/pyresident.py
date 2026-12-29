# 코드 지도 파이썬 띄워 둔 읽개 — code-lanesd watch 가 하나 띄운다. pysites.py 의 read() 를 그대로 쓰되
# 파싱 결과(파일 도장이 같으면) · 파일마다 걸은 결과를 쥐고(ty 서버는 처음 물을 때 띄우고, 처음 짓기를 마치면 내린다 — LazyTy). 고칠 때마다 바뀐 파일을 들여다본 파일만 다시 걷고,
# ty 에는 바뀐 파일을 (거쳐) 가져오는 파일들의 못 푼 자리만 다시 묻는다(pysites.read 의 state). 새 파일 · 지운 파일이면 다 다시.
# 쓰는 법: python3 -I pyresident.py <소스 뿌리> <출력.tsv> <알림.txt> --files <목록> [--ty <ty>]
#   처음: 다 읽어 두 파일을 쓰고 stdout 에 "ready <초>".
#   stdin 한 줄 = "changed\tM:<경로>\tA:<경로>\tD:<경로>…"(M 고침 · A 새 파일 · D 지운 파일, 뿌리 기준) → 다시 쓰고 "done <초>".
#   실패하면 "error <까닭>" — code-lanesd 는 한 번 돌리는 읽개로 바꾸고 이 프로세스를 내린다.
# 떠 있는 ty 에게는 workspace/didChangeWatchedFiles 로 알린다(열지 않은 문서에 didChange 를 보내면 ty 가 무시한다). 내려가 있으면 알릴 것 없이 다음에 새로 띄운다.
# CODE_LANES_TY_CHUNK=N(기본 TY_CHUNK, 0 = 나누지 않음)이면 처음 짓는 동안 한 번에 N 곳이 넘는 물음은 같은 크기로 쪼개 조각마다 ty 서버를 새로 띄워 쌓인 답을 비운다 — 최고 메모리가 줄고(ptk ty 112 → 87MB) 처음 짓기가 조금 느려진다(서버를 띄울 때마다 표준 라이브러리를 다시 푼다 — 조각 사이마다 약 0.3초).
# CODE_LANES_PY_FORK=0 이면 처음 읽기의 문법 단계(파싱 · 걷기)를 자식 프로세스에서 하지 않고 이 프로세스에서 한다(기본은 자식 — ty 에 묻는 동안 파싱 나무를 쥐지 않아 ptk 에서 읽개 62 → 21MB).
# CODE_LANES_PY_WORKERS=N 이면 그 문법 단계를 자식 N 개가 파일을 나눠 맡는다(기본은 쓸 수 있는 코어 수 · 소스 크기(5MB 아래는 하나)에 맞춰 최대 2개 — 큰 저장소의 처음 읽기에서 문법 단계가 여럿으로 나뉘어 걷는 만큼 빨라지고, 결과는 한 프로세스에서 걸을 때와 같다. pysites.walk_in_child).
# CODE_LANES_TY_KEEP=1 이면 처음 짓기 뒤에도 ty 를 내리지 않는다(처음 고침의 반영이 ty 를 다시 띄우는 만큼 빨라지는 대신 ty 가 쥔 메모리를 계속 쥔다).
# CODE_LANES_TY_IDLE=N(기본 TY_IDLE = 0 = 안 내림)이면 고침을 반영하느라 띄운 ty 를 N 초 동안 아무 말이 없을 때 내린다 — 고친 뒤 놀 때 ty 가 쥔 100MB 넘는 것을 돌려준다(다음 고침은 ty 를 다시 띄우는 만큼, prompt-toolkit 에서 약 0.7초 늦다).
import os, select, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)   # -I 는 스크립트 폴더를 sys.path 에 넣지 않는다
import pysites as P  # noqa: E402

KIND = {'A': 1, 'M': 2, 'D': 3}   # LSP FileChangeType
TY_IDLE = 0   # 고침을 반영한 ty 를 이만큼(초) 아무 말이 없으면 내린다(0 = 안 내림). 켤 때 90 을 권한다 — golite 가 놀면 쥔 것을 내려놓는 시간과 같다
TY_CHUNK = 1500   # 처음 짓는 동안 한 번에 ty 에 묻는 곳의 상한(넘으면 같은 크기로 쪼갬) — ptk 3133곳은 1045곳씩 셋으로, ty 최고 메모리가 112 → 약 87MB
TY_PARTS_MAX = 16   # 조각 수의 윗선 — 묻는 곳이 아주 많으면(표준 라이브러리 52만 줄 4만 6천 곳 = 31조각) 조각마다 ty 를 다시 띄우는 시간(약 0.3초 · 표준 라이브러리 풀이)이 쌓인다.
# 윗선을 넘는 만큼은 조각을 키운다(4만 6천 곳은 약 2900곳씩) — ty 최고 메모리는 150 → 165MB 로 처음 읽기의 전체 최고(끝의 모음 단계)를 넘지 않고, 처음 짓기가 약 6초 줄었다. 2만 4천 곳 이하는 이 윗선과 무관하다
TY_CHUNK_BYTES = 900000   # 읽는 소스가 이만큼(바이트) 쌓일 때마다 조각 하나를 더 둔다(곳 수가 적어도) — ty 가 쥐는 것은 묻는 수만이 아니라 풀어 읽은 파일에도 따른다.
# 12만 줄 꾸러미(소스 5.75MB · 4864곳, 번갈아 8번): 조각 넷이면 ty 가 중앙 155MB(141~177)에 전체 최고 PSS 중앙 204MB(199~226), 일곱이면 ty 중앙 122MB(106~151)에 전체 최고 중앙 194MB(181~205) — 시간은 같다(조각이 늘어도 ty 를 다시 띄우는 약 0.3초가 얹힐 뿐)
TY_BYTES_PARTS_MAX = 8   # 소스 크기로 더하는 조각 수의 윗선


def ty_parts(count, chunk, source_bytes=0):
    """처음 짓는 동안 ty 에 묻는 곳 count 개(읽는 소스 source_bytes 바이트)를 몇 조각으로 쪼갤지(chunk <= 0 이면 쪼개지 않는다)."""
    if chunk <= 0:
        return 1
    return min(max(-(-count // chunk), min(-(-source_bytes // TY_CHUNK_BYTES), TY_BYTES_PARTS_MAX, count)), TY_PARTS_MAX)


def trim_heap():
    """놓였으나 운영체제에 안 돌아간 힙을 돌려준다(glibc malloc_trim) — 처음 읽기에서 쌓였다 놓인 쪽은 놀 때도 남는다(큰 저장소에서 약 20MB).
    glibc 가 아니면(musl · 맥) 부를 수 없어 그냥 둔다."""
    try:
        import ctypes
        ctypes.CDLL(None).malloc_trim(0)
    except Exception:
        pass


class LazyTy:
    """ty 서버를 처음 물을 때 띄운다 — 물을 자리가 없으면 띄우지 않는다(띄운 채 놀면 20MB 안팎, 큰 저장소를 묻고 나면 100MB 넘게 쥔다).
    free() 는 서버를 죽여 메모리를 돌려준다. 다음에 물을 때 새로 띄운다 — 새 서버는 디스크의 파일을 그대로 읽으므로 앞 서버의 답과 같다."""

    def __init__(self, ty, root):
        self.ty, self.root, self.lsp = ty, root, None
        self.extra, self.roots = [], None   # 알아낸 import 뿌리 — pysites.read 가 채운다(바뀌면 서버를 내리고 새로)
        self.source_bytes = 0               # 읽는 파일들의 크기 합 — pysites.read 가 채운다(조각 수를 정하는 데)
        v = os.environ.get('CODE_LANES_TY_CHUNK')
        self.chunk = int(v) if v and v.lstrip('-').isdigit() else TY_CHUNK
        self.building = True   # 처음 짓는 동안만 쪼갠다 — 고침 반영은 많이 물어도 한 서버로(서버를 다시 띄우는 시간이 고침 속도에 얹히지 않게)

    def definitions(self, sites):
        # 많이 물으면 ty 가 답을 쌓아 메모리가 묻는 수에 따라 는다(ptk 3133곳에서 112MB, 처음 500곳이 표준 라이브러리를 푸느라 74MB, 그 뒤 500곳마다 +6MB) —
        # CHUNK 곳이 넘으면 같은 크기로 쪼개 조각마다 서버를 내리고 새로 띄워 쌓인 것을 비운다(마지막 조각만 작아 서버를 헛되이 띄우지 않게 같은 크기).
        # 새 서버도 디스크의 파일을 그대로 읽으므로 지점마다 답은 같다. 0 이면 나누지 않는다. 물을 차례는 그대로다.
        out, failed = [], []
        parts = ty_parts(len(sites), self.chunk, self.source_bytes) if self.building else 1
        step = max(-(-len(sites) // max(parts, 1)), 1)
        for a in range(0, len(sites), step):
            if a:
                self.free()
            if self.lsp is None:
                lsp = P.Lsp([self.ty, 'server'], self.root, self.extra)
                try:
                    lsp.start()
                except BaseException:
                    lsp.close()
                    raise
                self.lsp = lsp
            o, f = self.lsp.definitions(sites[a:a + step])
            out.extend(o)
            failed.extend(a + k for k in f)
        return out, failed

    def uri(self, rel):
        import urllib.parse   # ty 에 알릴 때만 — 불러 오는 것이 읽개 메모리 0.4MB 라 쓰는 자리에서
        return 'file://' + urllib.parse.quote(os.path.join(self.root, rel))

    def send(self, msg):
        if self.lsp is not None:   # 안 떠 있으면 보낼 것이 없다 — 새로 띄운 서버가 디스크에서 읽는다
            self.lsp.send(msg)

    def free(self):
        lsp, self.lsp = self.lsp, None
        if lsp is not None:
            lsp.proc.kill()   # 쥔 것은 메모리 안의 계산뿐이라 곱게 끝낼 까닭이 없다
            lsp.proc.wait()

    def close(self):
        lsp, self.lsp = self.lsp, None
        if lsp is not None:
            lsp.close()


def put(path, text):
    tmp = path + '.tmp'
    with open(tmp, 'w', encoding='utf-8') as fh:
        fh.write(text)
    os.replace(tmp, path)


def lines(on_quiet, wait):
    """표준 입력의 줄을 하나씩. wait() 가 숫자(초)를 주면 그만큼 아무 말이 없을 때 on_quiet() 을 부르고 계속 기다린다(None 이면 끝없이 기다림).
    code-lanesd 는 한 줄을 보내고 답을 받은 뒤에 다음 줄을 보내므로, 줄 사이에 읽어 둔 것이 남아 select 가 헛도는 일은 없다(남았으면 먼저 낸다)."""
    buf, fd = b'', sys.stdin.fileno()
    while True:
        while b'\n' in buf:
            line, _, buf = buf.partition(b'\n')
            yield line.decode('utf-8', 'replace')
        ready, _, _ = select.select([fd], [], [], wait())
        if not ready:
            on_quiet()
            continue
        chunk = os.read(fd, 1 << 16)
        if not chunk:
            if buf:
                yield buf.decode('utf-8', 'replace')
            return
        buf += chunk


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
    if len(args) != 3 or not files_p:
        print('쓰는 법: python3 -I pyresident.py <소스 뿌리> <출력.tsv> <알림.txt> --files <목록> [--ty <ty>]', file=sys.stderr)
        sys.exit(2)
    root, out, notes_p = os.path.realpath(args[0]), args[1], args[2]
    files = P.read_list(root, files_p)
    cache, state = {}, {}
    # ty 는 처음 물을 때 띄운다. 처음 짓기를 마치면 내려놓고(CODE_LANES_TY_KEEP=1 이면 그대로 둔다) 다음에 물을 때 다시 띄운다 —
    # 처음 짓는 동안 최고 메모리가 ty 가 쥔 것(큰 저장소에서 100MB 넘게)만큼 줄고, 놀 때도 안 쥔다
    live = LazyTy(ty, root) if ty else None
    keep = os.environ.get('CODE_LANES_TY_KEEP') == '1'
    # 처음 읽기의 문법 단계(파싱 · 걷기)는 자식 프로세스가 한다 — ty 에 묻는 동안 읽개가 파싱 나무를 쥐고 있지 않게(CODE_LANES_PY_FORK=0 이면 같은 프로세스에서)
    fork = os.environ.get('CODE_LANES_PY_FORK') != '0'

    scratch = out + '.roots'   # 일부 이름만 주는 import 뿌리의 링크 폴더(우리 작업 폴더 안) — 끝날 때 치운다

    def unlay():
        if 'pyroots' in sys.modules:
            sys.modules['pyroots'].clear(scratch)

    def round_(first=False):
        t0 = time.time()
        rows, notes, summary = P.read(root, files, ty, live, cache, state, fork=first and fork, scratch=scratch)
        put(out, ''.join(map(P.tsv, rows)))
        put(notes_p, ''.join(n + '\n' for n in notes))
        print(summary, file=sys.stderr, flush=True)
        return time.time() - t0

    try:
        sec = round_(True)
    except Exception as e:
        print('error 처음 읽기 — %s' % e, flush=True)
        sys.exit(1)
    if live is not None:
        live.building = False
        if not keep:
            live.free()
    print('ready %.3f' % sec, flush=True)
    stamps = state.pop('stamps', None)
    if stamps is not None:   # ty 를 내린 뒤에 캐시를 채운다 — 첫 고침이 모든 파일을 다시 파싱 · 다시 걷지 않게(나무를 쥐는 메모리는 ty 가 없는 때 돌아온다)
        try:
            P.refill(root, files, cache, stamps)
        except Exception:
            cache.clear()   # 못 채우면 첫 고침이 전부 다시 읽는다 — 결과는 같다
    trim_heap()   # 처음 읽기에서 쌓였다 놓인 쪽을 돌려준다 — 캐시를 채운 뒤라 놓인 것이 가장 많은 때다
    v = os.environ.get('CODE_LANES_TY_IDLE')
    idle = float(v) if v and v.replace('.', '', 1).isdigit() else TY_IDLE
    used = [time.monotonic()]   # 마지막으로 말을 받은 때

    def forget():
        if live is not None and live.lsp is not None and idle > 0 and time.monotonic() - used[0] >= idle:
            live.free()

    # 안 내리면(기본) 옛 길 그대로 표준 입력을 읽는다
    rows = sys.stdin if idle <= 0 else lines(forget, lambda: None if live is None or live.lsp is None else max(used[0] + idle - time.monotonic(), 0.01))
    for line in rows:
        used[0] = time.monotonic()
        op, *items = line.rstrip('\n').split('\t')
        if op != 'changed' or any(len(x) < 3 or x[1] != ':' or x[0] not in KIND for x in items):
            print('error 모르는 명령 %s' % line.strip(), flush=True)
            continue
        try:
            changes = [(x[0], x[2:]) for x in items]
            state['changed'] = {rel for _, rel in changes}
            for k, rel in changes:
                cache.pop(rel, None)
                if rel.endswith('.py'):
                    if k == 'A' and rel not in files and P.is_ours(root, rel):
                        files.append(rel)
                    elif k == 'D' and rel in files:
                        files.remove(rel)
            files.sort()
            if live is not None and changes:
                # 링크 폴더로도 보이는 파일은 그 경로로도 알린다 — ty 는 둘을 다른 파일로 쥔다
                live.send({'jsonrpc': '2.0', 'method': 'workspace/didChangeWatchedFiles',
                           'params': {'changes': [{'uri': live.uri(x), 'type': KIND[k]} for k, rel in changes
                                                  for x in [rel] + (live.roots.aliases(rel) if live.roots else [])]}})
            print('done %.3f' % round_(), flush=True)
            used[0] = time.monotonic()
        except Exception:
            import traceback   # 오류일 때만 — 평소에는 불러 오지 않아 읽개가 0.9MB 덜 쥔다
            print('error ' + ' | '.join(traceback.format_exc().strip().splitlines()[-3:]), flush=True)
    if live is not None:
        live.close()
    unlay()


if __name__ == '__main__':
    main()
