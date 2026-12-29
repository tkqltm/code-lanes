#!/usr/bin/env python3
"""화면의 두 언어 훑기 — 띄워 둔 지도 서버의 화면을 눌러 보며 보이는 글을 모은다.

  python3 -I bench/screen_i18n.py --url http://127.0.0.1:PORT --lang en --rules <서버의 --layers 파일>
  python3 -I bench/screen_i18n.py --url ... --lang ko --dump <폴더>   # web/ 두 판의 덤프를 diff -r 로 견준다

en: 보이는 글 · title · aria-label · placeholder · 탭 제목에 사용자 자료가 아닌 한글이 있으면 실패(1).
ko: 모으기만 한다.
둘 다: 선에 적힌 글이 어느 창 폭에서든 지도에 안 보이면 실패(1). agent-browser 가 있어야 하고 나머지는 표준 라이브러리뿐.
사용자 자료 = 손으로 적은 규칙 파일의 글, 파일 경로, 근거 줄, 사건의 설명. 자동 초안 규칙의 글은 서버가 만든 것이라 넣지 않는다.
"""
import argparse
import json
import pathlib
import re
import subprocess
import sys
import time
import urllib.parse
import urllib.request

HANGUL = re.compile('[ᄀ-ᇿ㄰-㆏가-힣]')
AUTO = '(자동 초안)'
USER_KEYS = {'file', 'path', 'paths', 'text', 'prefixes', 'top_files', 'files', 'what'}
SESSION = 'i18n-screen'

# 글 노드와 속성을 [종류, 글] 로. 'label' = 자료 이름만 담는 SVG 칸(여러 줄로 나뉠 수 있다)
COLLECT = r"""
(() => {
  const out = [];
  const push = (kind, s) => { s = (s || '').replace(/\s+/g, ' ').trim(); if (s) out.push([kind, s]); };
  push('doctitle', document.title);
  const tw = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  let n;
  while ((n = tw.nextNode())) {
    const p = n.parentElement;
    if (!p || p.closest('script,style') || !p.checkVisibility()) continue;
    const label = p.matches('#map .lh, #map .nm, #map .ld, #map .bl, #map .bname, #map .flab text');
    push(label ? 'label' : 'text', n.nodeValue);
  }
  for (const e of document.querySelectorAll('[title],[aria-label],[placeholder],[alt]'))
    for (const a of ['title', 'aria-label', 'placeholder', 'alt']) if (e.hasAttribute(a)) push(a, e.getAttribute(a));
  return out;
})()
"""

# 적힌 글이 있는데 지도에 글이 없는 선. 한 갈래에 열두 번 넘게 되풀이되는 틀 글은 화면이 일부러 달지 않는다(DESIGN.md 선 이름표)
WIDTHS = (1280, 1440, 1920)
UNSAID = r"""
(async () => {
  const F = (await (await fetch('/api/map?repo=' + encodeURIComponent(%s))).json()).flow;
  const shown = new Set([...document.querySelectorAll('#map .flab')].flatMap((g) => g.dataset.keys.split('\n'))), missing = {};
  const of = new Map([...F.edges, ...(F.inner || [])].filter((e) => e.kind !== 'code' && !e.derived && e.label !== '부름' && (e.evidence || []).some((v) => v.text)).map((e) => [e.source + '>' + e.target, e]));
  for (const p of document.querySelectorAll('#map .edges .edge.k-flow')) {
    const [lane, a] = p.dataset.a.split('|'), b = p.dataset.b.split('|')[1], e = of.get(a + '>' + b), text = e && (e.labels ? e.labels[lane] : e.label);
    if (text && !shown.has(p.dataset.key)) (missing[lane + ' ' + text] = missing[lane + ' ' + text] || new Set()).add(a + ' -> ' + b);
  }
  return Object.entries(missing).filter(([, s]) => s.size <= 12).map(([k, s]) => k + ': ' + [...s].join(', '));
})()
"""


def browser(*args):
    run = subprocess.run(['agent-browser', '--session', SESSION, '--json', *args], capture_output=True, text=True, timeout=120)
    for line in reversed(run.stdout.splitlines()):
        if line.startswith('{'):
            answer = json.loads(line)
            if not answer.get('success'):
                raise RuntimeError(f'agent-browser {args[0]}: {answer.get("error")}')
            return answer.get('data') or {}
    raise RuntimeError(f'agent-browser {args[0]}: {run.stderr.strip() or run.stdout.strip()}')


def js(code):
    return browser('eval', code).get('result')


def wait(cond, seconds=90):
    end = time.time() + seconds
    while time.time() < end:
        if js(f'!!({cond})'):
            return
        time.sleep(0.3)
    raise RuntimeError(f'기다려도 안 됨: {cond}')


def settle(selector, quiet=30, seconds=300):
    """selector 칸들이 다 찰 때까지 — 끝내 안 차는 칸(지도가 안 그려지는 저장소)은 더 안 늘면 넘어간다."""
    end, seen, since = time.time() + seconds, -1, time.time()
    while time.time() < end:
        filled, total = js(f"(() => {{ const a = [...document.querySelectorAll({json.dumps(selector)})];"
                           " return [a.filter((x) => x.textContent).length, a.length]; })()")
        if total and filled == total:
            return
        if filled != seen:
            seen, since = filled, time.time()
        elif time.time() - since > quiet:
            print(f'{selector}: {total}칸 중 {filled}칸만 참', file=sys.stderr)
            return
        time.sleep(0.5)


def click(selector, index=0):
    return js(f"(() => {{ const e = document.querySelectorAll({json.dumps(selector)})[{index}]; if (!e) return false;"
              " e.dispatchEvent(new MouseEvent('click', { bubbles: true })); return true; })()")


def find(query):
    js(f"(() => {{ const i = document.querySelector('#find'); i.value = {json.dumps(query)}; i.dispatchEvent(new Event('input', {{ bubbles: true }})); }})()")


def home():
    js("document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))")


def get(base, path):
    try:
        with urllib.request.urlopen(base + path, timeout=120) as r:
            return json.load(r)
    except Exception:  # 없는 길이면 허용 목록이 비어 훑기가 더 엄해질 뿐이다
        return None


def strings(value, keys=None, under=False):
    if isinstance(value, dict):
        for k, v in value.items():
            yield from strings(v, keys, under or (keys is not None and k in keys))
    elif isinstance(value, list):
        for v in value:
            yield from strings(v, keys, under)
    elif isinstance(value, str) and (keys is None or under):
        yield value


def user_words(base, rules, repo):
    """그 저장소 화면에 그대로 나와도 되는 글(긴 것 먼저)."""
    words = set()
    conf = rules.get(repo) or {}
    stages = (conf.get('flow') or {}).get('stages') or []
    if not any(AUTO in (s.get('desc') or '') for s in stages):
        words.update(strings(conf))
    q = urllib.parse.quote(repo)
    words.update(strings(get(base, f'/api/map?repo={q}'), USER_KEYS))
    words.update(strings(get(base, f'/api/trace/recent?n=200&repo={q}'), USER_KEYS))
    # 화면이 단계 이름 앞의 차례 표시를 떼고 보인다
    words.update(re.sub(r'^\s*\d+\s*(?:단계)?\s*[·.:)\-]?\s*', '', w) for w in list(words))
    return sorted((w for w in words if HANGUL.search(w)), key=len, reverse=True)


def leftover(kind, text, words):
    """사용자 글을 뺀 뒤에도 한글이 남으면 True."""
    if not HANGUL.search(text):
        return False
    if kind == 'label':  # 칸 폭 때문에 잘린 조각
        piece = re.sub(r'[\s·…]', '', text)
        if any(piece in re.sub(r'[\s·…]', '', w) for w in words):
            return False
    for w in words:
        text = text.replace(w, '')
    return bool(HANGUL.search(text))


def page_states(repo, base):
    """(장면 이름) 을 하나씩 만들어 놓고 돌려준다. 돌려받은 쪽이 글을 모은다."""
    browser('open', f'{base}/{urllib.parse.quote(repo)}')
    wait("document.querySelector('#map .node') && document.querySelector('#status').dataset.state === 'live'"
         " && document.querySelector('#events').children.length && document.fonts.status === 'loaded'")
    settle('#projects .pf')
    time.sleep(1.5)
    yield 'map'
    js("document.querySelectorAll('#tools details').forEach((d) => { d.open = true; })")
    yield 'legend'
    js("document.querySelectorAll('#tools details').forEach((d) => { d.open = false; })")
    for name, selector in [('node', '#map .node:not(.is-alone)'), ('alone', '#map .node.is-alone'),
                           ('stage', '#map .shead'), ('edge', '#map .ehit'), ('lane', '#map .ltitle'), ('slot', '#map .slot'),
                           ('box', '#map .pbox'), ('out', '#map .outbox')]:
        home()
        if click(selector):
            time.sleep(1.2)
            js("document.querySelectorAll('#detailBody details').forEach((d) => { d.open = true; })")
            yield name
    home()
    if click('#events li.go'):
        time.sleep(0.6)
        yield 'step'
        if click('#events li.go.is-step'):
            time.sleep(0.3)
    find('zzzz-no-such')
    yield 'find-none'
    find('a')
    yield 'find'
    find('')
    if click('#lanes button', 1):
        yield 'one-lane'
        click('#lanes button', 0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--url', required=True)
    ap.add_argument('--lang', choices=['en', 'ko'], default='en')
    ap.add_argument('--rules', help='서버에 준 --layers 파일')
    ap.add_argument('--repos', help='쉼표로. 없으면 /api/repos 전부')
    ap.add_argument('--dump', help='장면마다 글을 적을 폴더')
    args = ap.parse_args()
    base = args.url.rstrip('/')
    rules = json.loads(pathlib.Path(args.rules).read_text(encoding='utf-8')) if args.rules else {}
    repos = args.repos.split(',') if args.repos else get(base, '/api/repos')['repos']
    dump = pathlib.Path(args.dump) if args.dump else None
    if dump:
        dump.mkdir(parents=True, exist_ok=True)
    bad, scenes = {}, 0

    def check(name, words):
        nonlocal scenes
        lines = js(COLLECT)
        scenes += 1
        if dump:
            (dump / f'{name}.txt').write_text(''.join(f'{k}\t{s}\n' for k, s in lines), encoding='utf-8')
        if args.lang == 'en':
            for kind, text in lines:
                if leftover(kind, text, words):
                    bad.setdefault((kind, text), name)

    browser('set', 'viewport', '1920', '1080')
    browser('open', base + '/')
    js(f"localStorage.setItem('code-lanes.lang', {json.dumps(args.lang)})")
    browser('open', base + '/')
    wait("document.querySelectorAll('#entry li[data-repo]').length")
    settle('#entry li[data-repo] .facts', 60, 600)
    time.sleep(1.5)
    words = {repo: user_words(base, rules, repo) for repo in repos}
    check('entry', sorted({w for ws in words.values() for w in ws}, key=len, reverse=True))
    for repo in repos:
        for scene in page_states(repo, base):
            more = words[repo]
            if scene in ('node', 'alone'):  # 옆 칸의 파일 · 근거 줄
                node = js("(document.querySelector('#map .node.is-selected') || { dataset: {} }).dataset.node || ''")
                detail = get(base, f'/api/node?repo={urllib.parse.quote(repo)}&id={urllib.parse.quote(node)}') if node else None
                more = sorted(set(words[repo]) | {w for w in strings(detail, USER_KEYS) if HANGUL.search(w)}, key=len, reverse=True)
            check(f'{repo}.{scene}', more)
        home()
        for width in WIDTHS:
            browser('set', 'viewport', str(width), '1080')
            time.sleep(1.5)
            for line in js(UNSAID % json.dumps(repo)):
                bad.setdefault(('line-text', line), f'{repo}.{width}')
        errors = browser('errors').get('errors') or []
        if errors:
            bad.setdefault(('page-error', json.dumps(errors, ensure_ascii=False)[:400]), repo)
            browser('errors', '--clear')
        print(f'{repo}: 장면 {scenes} · 걸린 글 {len(bad)}', file=sys.stderr)
    browser('close')
    for (kind, text), where in bad.items():
        print(f'{where}\t{kind}\t{text}')
    print(f'저장소 {len(repos)} · 장면 {scenes} · 걸린 글 {len(bad)}')
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
