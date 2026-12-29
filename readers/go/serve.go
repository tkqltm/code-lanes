// 띄워 둔 모드(-serve) — code-lanesd watch 가 go.mod 폴더마다 하나 띄워 두고 바뀐 파일만 알린다.
// 처음 한 번은 한 번 돌릴 때와 같은 일을 하고(표준 타입 · 파싱 · 타입 풀이), 그 결과를 쥔 채 다음 바퀴에서
// 바뀌지 않은 파일의 파싱 · 바뀌지 않은 꾸러미(파일 · 의존이 그대로인)의 타입 풀이와 쓰임 줄을 이어 쓴다.
// 인터페이스 부름 표(-dispatch)는 모든 꾸러미의 구현 후보를 보므로 매 바퀴 다시 낸다.
// 어느 바퀴든 표는 처음부터 한 번 돌린 것과 같아야 한다 — 어긋날 수 있는 상황(꼬리표 바퀴가 있는 저장소 · 오류)에서는 캐시를 쓰지 않거나 프로세스를 내려 code-lanesd 가 새로 띄운다.
//
// 쓰는 법: code-lanes-golite -serve -out <쓰임.tsv> -dispatch <구현.tsv> -notes <알림.txt> [-ext … -cache … -within … -local]  (폴더 = go.mod 폴더)
//
//	처음: 다 읽어 세 파일을 쓰고 stdout 에 "ready <초>".
//	stdin 한 줄 = "changed\tM:<경로>\tA:<경로>\tD:<경로>…"(이 폴더 기준 경로) → 파일을 다시 쓰고 "done <초> <다시 푼 꾸러미 수>".
//	실패하면 "error <까닭>" 을 내고 끝낸다 — code-lanesd 는 새로 띄우거나 한 번 돌리는 길로 돌아간다.
package main

import (
	"bufio"
	"bytes"
	"flag"
	"fmt"
	"go/ast"
	"go/types"
	"os"
	"path/filepath"
	"runtime/debug"
	"runtime/pprof"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

var (
	serveMode = flag.Bool("serve", false, "띄워 둔 모드 — 바뀐 파일을 stdin 으로 받는다")
	outFile   = flag.String("out", "", "-serve: 쓰임 표를 쓸 파일")
	notesFile = flag.String("notes", "", "-serve: 시작할 때의 알림을 쓸 파일")
	idleDrop  = flag.Duration("idle", 90*time.Second, "-serve: 이만큼 아무 말이 없으면 쥔 것을 내려놓는다(다음 바퀴는 처음부터 푼 것과 같다)")
)

type fileStamp struct{ size, mtime int64 }

type hdrEntry struct {
	stamp fileStamp
	tags  []string
}

type pkgEntry struct {
	key      string
	tp       *types.Package
	info     *types.Info
	ver      int64
	lines    []string
	hasLines bool
	prep     *pkgPrep
	// 쓰임 줄을 겹침 없이 이은 글 — 입력이 같아 줄을 다시 안 만든 꾸러미는 이 글도 그대로 쓴다(바퀴마다 모든 줄을 겹침 표에 넣던 일을 덜어낸다)
	mtext  string
	merged bool
}

// 한 꾸러미의 줄들에서 겹치는 줄을 걸러(처음 나온 차례) 이은 글
func joinUnique(lines []string) string {
	var b strings.Builder
	seen := make(map[string]struct{}, len(lines))
	for _, l := range lines {
		if _, ok := seen[l]; !ok {
			seen[l] = struct{}{}
			b.WriteString(l)
		}
	}
	return b.String()
}

// 띄워 둔 길이 바퀴 사이에 쥐는 것
type resState struct {
	forced    map[string]bool // 이번 바퀴에 바뀌었다고 들은 파일(절대 경로)
	memoMu    sync.Mutex
	memo      map[implKey]uint8 // (구현 후보 타입, 인터페이스) → implNone · implByValue · implByPointer — 바퀴 사이에 이어 쓴다
	fresh     []map[implKey]uint8
	rounds    int
	callsCur  map[string][]*ast.CallExpr // "경로@파싱 번호" → 부름식들
	callsPrev map[string][]*ast.CallExpr
	match     map[string]matchEntry
	hdr       map[string]hdrEntry
	pkgs      map[string]*pkgEntry
	ver       atomic.Int64
	rechecked atomic.Int64
}

func newResState() *resState {
	return &resState{forced: map[string]bool{}, hdr: map[string]hdrEntry{}, pkgs: map[string]*pkgEntry{}, memo: map[implKey]uint8{}, callsCur: map[string][]*ast.CallExpr{}, match: map[string]matchEntry{}}
}

const (
	implNone uint8 = iota
	implByValue
	implByPointer
)

type implKey struct {
	t  types.Type
	it *types.Interface
}

// T 가 인터페이스 it 을 채우는가(값 · 포인터 · 아니다). 띄워 둔 길(rs)에서 인터페이스가 이 바퀴 밖에서 온 원래 것(keep)이면 결과를 이어 쓴다 —
// 같은 타입 · 같은 인터페이스(포인터가 같다 = 그 꾸러미가 다시 풀리지 않았다)면 답이 같다. 바뀐 꾸러미의 타입은 새 포인터라 새로 묻는다.
// 바퀴 중에 rs.memo 는 읽기만 하고(자물쇠 없이), 새로 안 것은 local 에 담는다.
func (rs *resState) implements(local map[implKey]uint8, t types.Type, it *types.Interface, keep bool) uint8 {
	ask := func() uint8 {
		switch {
		case types.Implements(t, it):
			return implByValue
		case types.Implements(types.NewPointer(t), it):
			return implByPointer
		}
		return implNone
	}
	if rs == nil || !keep {
		return ask()
	}
	k := implKey{t, it}
	if v, ok := rs.memo[k]; ok {
		return v
	}
	if v, ok := local[k]; ok {
		return v
	}
	v := ask()
	local[k] = v
	return v
}

func (rs *resState) keepLocal(local map[implKey]uint8) {
	if rs == nil || len(local) == 0 {
		return
	}
	rs.memoMu.Lock()
	rs.fresh = append(rs.fresh, local)
	rs.memoMu.Unlock()
}

// 바퀴가 끝나면 새로 안 것을 합친다. 오래 쌓인(없어진 꾸러미의 타입을 붙든) 것은 일정 바퀴마다 비운다 — 다음 바퀴는 처음부터 묻는 것과 같다.
func (rs *resState) turnMemo() {
	if rs == nil {
		return
	}
	rs.memoMu.Lock()
	defer rs.memoMu.Unlock()
	rs.rounds++
	rs.callsPrev, rs.callsCur = rs.callsCur, make(map[string][]*ast.CallExpr, len(rs.callsCur))
	if rs.rounds%memoLife == 0 {
		rs.memo = make(map[implKey]uint8, len(rs.memo))
		rs.fresh = nil
		return
	}
	for _, l := range rs.fresh {
		for k, v := range l {
			rs.memo[k] = v
		}
	}
	rs.fresh = nil
}

const memoLife = 200

// 파일(경로@파싱 번호)의 부름식들 — 같은 파싱이면 같으므로 바퀴 사이에 이어 쓴다
func (rs *resState) callsOf(sig string, af *ast.File) []*ast.CallExpr {
	find := func() []*ast.CallExpr {
		var calls []*ast.CallExpr
		ast.Inspect(af, func(n ast.Node) bool {
			if c, ok := n.(*ast.CallExpr); ok {
				calls = append(calls, c)
			}
			return true
		})
		return calls
	}
	if rs == nil {
		return find()
	}
	rs.memoMu.Lock()
	c, ok := rs.callsCur[sig]
	if !ok {
		if c, ok = rs.callsPrev[sig]; ok {
			rs.callsCur[sig] = c
		}
	}
	rs.memoMu.Unlock()
	if ok {
		return c
	}
	c = find()
	rs.memoMu.Lock()
	rs.callsCur[sig] = c
	rs.memoMu.Unlock()
	return c
}

// 꼬리표 없이 이 파일이 지금 목적지(운영체제 · 구조)에 맞는가 — 크기 · 바뀐 시각이 같으면 앞 답을 쓴다
func (rs *resState) matchFile(p string) bool {
	h, known := rs.hdr[p]
	if known {
		if m, ok := rs.match[p]; ok && m.stamp == h.stamp {
			return m.ok
		}
	}
	ok, _ := ctx.MatchFile(filepath.Dir(p), filepath.Base(p))
	if known {
		rs.match[p] = matchEntry{h.stamp, ok}
	}
	return ok
}

type matchEntry struct {
	stamp fileStamp
	ok    bool
}

// 꾸러미를 푼 입력 — 같으면 같은 결과다
func pkgKey(pk *pkg, w *world) string {
	var b strings.Builder
	b.WriteString(strings.Join(pk.sig, ","))
	b.WriteString(";cut=")
	cuts := make([]string, 0, len(pk.cut))
	for d := range pk.cut {
		cuts = append(cuts, d)
	}
	sort.Strings(cuts)
	b.WriteString(strings.Join(cuts, ","))
	b.WriteString(";deps=")
	for _, d := range pk.deps {
		fmt.Fprintf(&b, "%s@%d,", d, w.pkgs[d].ver)
	}
	return b.String()
}

func writeAtomic(path string, data []byte) error {
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, data, 0o644); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

func serve() {
	if *outFile == "" {
		fmt.Println("error -serve 에는 -out 이 필요하다")
		os.Exit(1)
	}
	var mu sync.Mutex
	rs := newResState()
	last := time.Now()
	dropped := false
	round := func(forced []string) (float64, int64, error) {
		t := time.Now()
		rs.forced = make(map[string]bool, len(forced))
		for _, f := range forced {
			rs.forced[f] = true
		}
		rs.rechecked.Store(0)
		var ub, db bytes.Buffer
		uw, dw := bufio.NewWriter(&ub), (*bufio.Writer)(nil)
		if *dispOut != "" {
			dw = bufio.NewWriter(&db)
		}
		report := compute(uw, dw, rs)
		lap("compute")
		uw.Flush()
		if err := writeAtomic(*outFile, ub.Bytes()); err != nil {
			return 0, 0, err
		}
		if dw != nil {
			dw.Flush()
			if err := writeAtomic(*dispOut, db.Bytes()); err != nil {
				return 0, 0, err
			}
		}
		lap("write")
		if rs.rounds == 0 { // 첫 바퀴의 요약만 — 바퀴마다 찍으면 서버 기록이 길어진다
			fmt.Fprint(os.Stderr, report)
		}
		return time.Since(t).Seconds(), rs.rechecked.Load(), nil
	}
	if *notesFile != "" {
		if err := writeAtomic(*notesFile, []byte(strings.Join(startNotes, "\n")+"\n")); err != nil {
			fmt.Printf("error %v\n", err)
			os.Exit(1)
		}
	}
	sec, _, err := round(nil)
	if err != nil {
		fmt.Printf("error %v\n", err)
		os.Exit(1)
	}
	fmt.Printf("ready %.3f\n", sec)
	// 첫 바퀴가 푸는 동안 쌓인 쓰레기와 쉬는 쪽을 운영체제에 돌려준다(처음 지을 때 이 읽개 꼭대기 52 → 놀 때 43MB). ready 를 낸 뒤라 받는 쪽은 기다리지 않는다
	debug.FreeOSMemory()
	if pf := os.Getenv("GOLITE_PROF"); pf != "" { // 재는 용도 — 바퀴를 도는 동안의 CPU 기록
		if f, err := os.Create(pf); err == nil {
			pprof.StartCPUProfile(f)
			defer pprof.StopCPUProfile()
		}
	}
	// 놀면 쥔 것을 내려놓는다 — 다음 바퀴는 처음부터 푸는 것과 같아 결과는 같고 늦기만 하다
	go func() {
		for {
			time.Sleep(time.Second)
			mu.Lock()
			if !dropped && time.Since(last) > *idleDrop {
				rs = newResState()
				resetCaches()
				dropped = true
				debug.FreeOSMemory()
			}
			mu.Unlock()
		}
	}()
	sc := bufio.NewScanner(os.Stdin)
	sc.Buffer(make([]byte, 1<<20), 1<<28)
	for sc.Scan() {
		mu.Lock()
		parts := strings.Split(sc.Text(), "\t")
		if parts[0] != "changed" {
			fmt.Printf("error 모르는 명령 %s\n", parts[0])
			os.Exit(1)
		}
		var forced []string
		for _, c := range parts[1:] {
			if c == "" {
				continue
			}
			if len(c) < 3 || c[1] != ':' || !strings.ContainsRune("MAD", rune(c[0])) {
				fmt.Printf("error 모르는 바뀜 %s\n", c)
				os.Exit(1)
			}
			forced = append(forced, filepath.Join(root, c[2:]))
		}
		if fset.Base() > 1<<30 { // 위치 공간(파싱한 파일 크기의 합)이 차 간다 — 내려 새로 띄우게 한다
			fmt.Println("error 위치 공간이 가득 차 간다")
			os.Exit(1)
		}
		sec, n, err := round(forced)
		if err != nil {
			fmt.Printf("error %v\n", err)
			os.Exit(1)
		}
		fmt.Printf("done %.3f %d\n", sec, n)
		last, dropped = time.Now(), false
		mu.Unlock()
	}
}

// 내려놓은 뒤 처음부터 풀 때 옛 파싱이 남지 않게
func resetCaches() {
	parsedMu.Lock()
	for k := range parsed {
		delete(parsed, k)
	}
	for k := range gens {
		delete(gens, k)
	}
	parsedMu.Unlock()
}
