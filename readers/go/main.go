// code-lanes-golite — Go 코드 지도 읽개(가벼운 타입 풀이). 컴파일 · go 명령 · 의존 꾸러미 내려받기 없이 프로젝트 소스만 go/types 로 푼다.
// code-lanesd build 가 go.mod 폴더마다 그 폴더에서 돌린다. 만들기: 이 폴더에서 `go build -o <code-lanesd 옆>/code-lanes-golite .`
//
//	-ext=fake    바깥 꾸러미는 빈 껍데기
//	-ext=stdsrc  표준 라이브러리는 GOROOT 소스에서 선언만(함수 본문 무시), 그 밖의 바깥은 빈 껍데기
//	-j N         의존 순서대로 같은 층의 꾸러미를 N 개씩 함께 푼다
//	-dispatch F  인터페이스 메서드 부름 → 그 인터페이스를 채우는 이 모듈 타입의 메서드 파일(CHA)을 F 에 적는다
//	             (이 모듈 인터페이스는 dispatch, 표준 라이브러리 인터페이스는 dispatch-std)
//	-local       같은 파일 안 함수 · 메서드 부름도 낸다(쓴 파일 = 정의 파일). 이 파일에 같은 이름의 함수가 있지만 그리로 가지 않는 부름은
//	             종류 away 로 적는다 — 이름만 보고 이은 줄을 지우라는 뜻이고, 타입을 못 푼 부름은 아무 줄도 내지 않는다.
//	             함수를 담은 꾸러미 변수(var h = wrap(func…))는 부름(call)과 값으로 건넨 것(funcval)을 다 낸다
//	-cache D     표준 라이브러리 타입을 D/<Go 판>/<OS_CPU>/ 에 남겨, Go 가 없는 컴퓨터에서도 같은 답을 낸다
//
// 출력(표준 출력): 쓴파일 \t 줄 \t 정의파일 \t 이름 \t 종류 \t 정의 줄 — 경로는 돌린 폴더 기준.
// 위치는 //line 지시문을 따르지 않은 실제 .go 파일 · 줄이다(ragel 같은 생성 파일도 지도의 원 · 정의 줄과 같은 자리).
// 종류: call · funcval · pkgvar · errvar · field · type · const.
package main

import (
	"bufio"
	"flag"
	"fmt"
	"go/ast"
	"go/build"
	"go/build/constraint"
	"go/parser"
	"go/token"
	"go/types"
	"io/fs"
	"math/bits"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"golang.org/x/tools/go/gcexportdata"
)

type pkg struct {
	path  string
	files []*ast.File
	sig   []string // 파일마다 "경로@파싱 번호" — 같은 파일이 같은 파싱이면 같다
	deps  []string
	cut   map[string]bool // 순환을 끊으려고 빈 꾸러미로 가져오는 의존
	tp    *types.Package
	info  *types.Info
	done  chan struct{}
	ver   int64     // 이 꾸러미를 푼 차례(다시 풀 때마다 새 값) — 가져다 쓰는 꾸러미의 캐시 열쇠
	key   string    // 풀 때의 입력(파일 · 끊은 순환 · 의존의 ver)
	hit   *pkgEntry // 앞 바퀴의 같은 입력 결과를 이어 썼으면 그 캐시
	prep  *pkgPrep  // 인터페이스 부름 표를 위한 이 꾸러미의 구현 후보 · 인스턴스 기록
}

// 타입 단언 `x.(T)` 의 타입은 x 가 무엇이든 T 다. 그런데 go/types 는 x 의 타입이 invalid 면(바깥 모듈은 빈 꾸러미라 흔하다) 결과까지 버린다 —
// 푸는 동안만 x 를 `(func(interface{}) interface{})(nil)(x)` 로 감싸 그 자리에 타입이 있게 한다. x 안의 쓰임은 그대로 풀리고, T 는 소스에 적힌 것이라 짐작이 아니다.
// 나무는 다음 바퀴 · 띄워 둔 길이 다시 쓰므로 푼 뒤 돌려준 함수로 되돌린다.
func keepAsserted(files []*ast.File) (undo func()) {
	var asserts []*ast.TypeAssertExpr
	var xs []ast.Expr
	for _, f := range files {
		ast.Inspect(f, func(n ast.Node) bool {
			if a, ok := n.(*ast.TypeAssertExpr); ok && a.Type != nil { // Type 이 없으면 `x.(type)` — 건드리지 않는다
				asserts, xs = append(asserts, a), append(xs, a.X)
			}
			return true
		})
	}
	for i, a := range asserts {
		p := xs[i].Pos()
		anyOf := func() *ast.FieldList {
			return &ast.FieldList{List: []*ast.Field{{Type: &ast.InterfaceType{Interface: p, Methods: &ast.FieldList{Opening: p, Closing: p}}}}}
		}
		fn := &ast.CallExpr{Fun: &ast.ParenExpr{Lparen: p, X: &ast.FuncType{Func: p, Params: anyOf(), Results: anyOf()}, Rparen: p}, Lparen: p, Args: []ast.Expr{&ast.Ident{NamePos: p, Name: "nil"}}, Rparen: p}
		a.X = &ast.CallExpr{Fun: fn, Lparen: p, Args: []ast.Expr{xs[i]}, Rparen: xs[i].End()}
	}
	return func() {
		for i, a := range asserts {
			a.X = xs[i]
		}
	}
}

// 한 꾸러미에서 모은 CHA 재료 — 꾸러미를 푼 입력이 같으면 같다. recs 는 훑은 차례 그대로(차례가 결과에 든다).
type pkgPrep struct {
	scope []types.Type // 이 꾸러미에 선언된 이름 있는 타입(인터페이스 · 별칭 빼고)
	recs  []prepRec
}

type prepRec struct {
	call *ast.CallExpr // 부름식 → 그것을 감싼 함수(fn)
	fn   *types.Func
	fobj *types.Func     // 제네릭 함수의 인스턴스 기록(원 함수)
	tobj *types.TypeName // 제네릭 타입의 인스턴스 기록
	rec  instRec
	nt   types.Type // 구체 인스턴스 타입(구현 후보가 될 수 있는 것)
	key  string     // nt 의 글(겹침 거름)
}

func prepOf(pk *pkg) *pkgPrep {
	pp := &pkgPrep{}
	sc := pk.tp.Scope()
	for _, n := range sc.Names() {
		if tn, ok := sc.Lookup(n).(*types.TypeName); ok && !tn.IsAlias() {
			if _, isIface := tn.Type().Underlying().(*types.Interface); !isIface {
				pp.scope = append(pp.scope, tn.Type())
			}
		}
	}
	for _, af := range pk.files {
		for _, d := range af.Decls {
			var fn *types.Func
			if fd, ok := d.(*ast.FuncDecl); ok {
				fn = declFunc(pk.tp, fd)
			}
			var roots []ast.Node // 받는 쪽(func (t *T[K]) ...)의 T[K] 는 메서드 자신의 타입 매개변수라 빼고 본다
			if fd, ok := d.(*ast.FuncDecl); ok {
				roots = append(roots, fd.Type)
				if fd.Body != nil {
					roots = append(roots, fd.Body)
				}
			} else {
				roots = append(roots, d)
			}
			for _, root := range roots {
				ast.Inspect(root, func(n ast.Node) bool {
					switch x := n.(type) {
					case *ast.CallExpr:
						if fn != nil {
							pp.recs = append(pp.recs, prepRec{call: x, fn: fn})
						}
					case *ast.Ident:
						in, ok := pk.info.Instances[x]
						if !ok {
							return true
						}
						args := make([]types.Type, in.TypeArgs.Len())
						for i := range args {
							args[i] = in.TypeArgs.At(i)
						}
						switch o := pk.info.Uses[x].(type) {
						case *types.Func:
							pp.recs = append(pp.recs, prepRec{fobj: o.Origin(), rec: instRec{args, fn}})
						case *types.TypeName:
							r := prepRec{tobj: o, rec: instRec{args, fn}}
							if nt, ok := in.Type.(*types.Named); ok && !hasTP(nt, 0) && !types.IsInterface(nt) {
								r.nt, r.key = nt, types.TypeString(nt, nil)
							}
							pp.recs = append(pp.recs, r)
						}
					}
					return true
				})
			}
		}
	}
	return pp
}

var (
	fset      = token.NewFileSet()
	mod       string
	ext       = flag.String("ext", "stdsrc", "fake | stdsrc")
	jobs      = flag.Int("j", runtime.NumCPU(), "함께 푸는 꾸러미 수")
	dispOut   = flag.String("dispatch", "", "인터페이스 부름 → 구현 파일 TSV")
	cacheDir  = flag.String("cache", "", "표준 라이브러리 타입을 남겨 두는 폴더(빈 값이면 남기지 않음)")
	sameFile  = flag.Bool("local", false, "같은 파일 안 함수 · 메서드 부름도 쓰임 표에 낸다(쓴 파일 = 정의 파일)")
	within    = flag.String("within", "", "이 폴더 밖을 가리키는 .go 링크는 읽지 않는다")
	expMu     sync.Mutex
	expMap    = map[string]*types.Package{}
	nCacheHit atomic.Int64
	nErr      atomic.Int64
	cutEdges  = map[string]bool{} // 순환이라 끊은 의존 간선(바퀴가 여럿이어도 한 번만 센다)
	fakeMu    sync.Mutex
	fakes     = map[string]*types.Package{}
	stdMu     sync.Mutex
	stdPkgs   = map[string]*stdEntry{}
	goroot    string
	ctx       = build.Default
	parsed    = map[string]*ast.File{}
	gens      = map[string]int{} // 파싱한 파일 → 몇 번째 파싱인가(다시 파싱하면 달라진다 — 꾸러미 캐시의 열쇠)
	parseGen  int
	parsedMu  sync.Mutex
)

type stdEntry struct {
	once sync.Once
	tp   *types.Package
}

// 프로젝트 꾸러미 묶음(한 바퀴)
type world struct {
	pkgs map[string]*pkg
}

func (w *world) Import(p string) (*types.Package, error) {
	if pk, ok := w.pkgs[p]; ok {
		<-pk.done // 의존을 다 기다린 뒤에야 풀기 시작하므로 이미 끝나 있다(순환 간선은 pkgImp 가 미리 끊는다)
		if pk.tp == nil {
			return fake(p), nil
		}
		return pk.tp, nil
	}
	if *ext == "stdsrc" && isStd(p) {
		if t := stdImport(p); t != nil {
			return t, nil
		}
	}
	return fake(p), nil
}

// 꾸러미마다 쓰는 가져오기: 순환이라 끊은 의존은 빈 꾸러미로 준다(기다리지 않는다)
type pkgImp struct {
	w  *world
	pk *pkg
}

func (pi pkgImp) Import(p string) (*types.Package, error) {
	if pi.pk.cut[p] || p == pi.pk.path { // 자기 자신을 가져오는 잘못된 파일도 기다리지 않는다
		return fake(p), nil
	}
	return pi.w.Import(p)
}

func isStd(p string) bool {
	first := strings.SplitN(p, "/", 2)[0]
	return !strings.Contains(first, ".") && p != "C"
}

// GOROOT/src 안의 폴더 하나를 그대로 가리키는 이름인가 — "a/../../x" 처럼 밖으로 나가는 것과, 캐시 파일 이름(/ 를 % 로 바꾼 것)이 딴 꾸러미와 겹칠 글자를 가린다
func plainStd(p string) bool {
	return p != "." && p == path.Clean(p) && p[0] != '/' && p != ".." && !strings.HasPrefix(p, "../") && !strings.ContainsAny(p, "%\\\x00")
}

func fake(p string) *types.Package {
	fakeMu.Lock()
	defer fakeMu.Unlock()
	if f, ok := fakes[p]; ok {
		return f
	}
	name := p[strings.LastIndex(p, "/")+1:]
	if regexp.MustCompile(`^v\d+$`).MatchString(name) && strings.Contains(p, "/") {
		q := p[:strings.LastIndex(p, "/")]
		name = q[strings.LastIndex(q, "/")+1:]
	}
	name = strings.TrimPrefix(strings.NewReplacer("-", "_", ".", "_").Replace(name), "go_")
	f := types.NewPackage(p, name)
	f.MarkComplete()
	fakes[p] = f
	return f
}

// 표준 라이브러리: GOROOT/src 에서 선언만 읽어 푼다(함수 본문 무시). 한 번 푼 것은 이 실행 안에서 다시 쓴다.
type stdImporter struct{}

func (stdImporter) Import(p string) (*types.Package, error) {
	if t := stdImport(p); t != nil {
		return t, nil
	}
	return fake(p), nil
}

func stdImport(p string) *types.Package {
	if p == "unsafe" {
		return types.Unsafe
	}
	if *within != "" && !plainStd(p) {
		return nil
	}
	stdMu.Lock()
	e, ok := stdPkgs[p]
	if !ok {
		e = &stdEntry{}
		stdPkgs[p] = e
	}
	stdMu.Unlock()
	e.once.Do(func() {
		cf := ""
		if *cacheDir != "" {
			cf = filepath.Join(*cacheDir, strings.ReplaceAll(p, "/", "%")+".x")
			if b, err := os.Open(cf); err == nil {
				expMu.Lock()
				tp, err := gcexportdata.Read(bufio.NewReader(b), fset, expMap, p)
				expMu.Unlock()
				b.Close()
				if err == nil {
					e.tp = tp
					nCacheHit.Add(1)
					return
				}
			}
		}
		defer func() {
			if cf != "" && e.tp != nil {
				os.MkdirAll(*cacheDir, 0o755)
				// 여러 읽개가 캐시 폴더 하나를 함께 쓴다 — 임시 이름이 같으면 서로 덮어써 섞인 파일이 남는다. 권한은 os.Create 와 같게(CreateTemp 는 0600)
				tmp := fmt.Sprintf("%s.%d-%d.tmp", cf, os.Getpid(), time.Now().UnixNano())
				if f, err := os.OpenFile(tmp, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o666); err == nil {
					bw := bufio.NewWriter(f)
					wrote := gcexportdata.Write(bw, fset, e.tp) == nil && bw.Flush() == nil
					if f.Close() != nil || !wrote || os.Rename(tmp, cf) != nil {
						os.Remove(tmp)
					}
				}
			}
		}()
		dir := filepath.Join(goroot, "src", p)
		if _, err := os.Stat(dir); err != nil {
			dir = filepath.Join(goroot, "src", "vendor", p)
			if _, err := os.Stat(dir); err != nil {
				return
			}
		}
		ents, err := os.ReadDir(dir)
		if err != nil {
			return
		}
		sctx := ctx
		sctx.CgoEnabled = false
		sctx.BuildTags = nil
		var files []*ast.File
		for _, en := range ents {
			n := en.Name()
			if en.IsDir() || !strings.HasSuffix(n, ".go") || strings.HasSuffix(n, "_test.go") {
				continue
			}
			if ok, _ := sctx.MatchFile(dir, n); !ok {
				continue
			}
			src, err := os.ReadFile(filepath.Join(dir, n))
			if err != nil {
				continue
			}
			// 자리 이름에 이 컴퓨터의 Go 폴더를 적지 않는다 — 타입 캐시(-cache)를 묶음에 실으면 만든 사람의 홈 경로가 따라간다
			f, err := parser.ParseFile(fset, "/GOROOT/src/"+p+"/"+n, src, parser.SkipObjectResolution)
			if f == nil || err != nil && f.Name == nil {
				continue
			}
			for _, d := range f.Decls { // 본문은 버린다 — 선언만 있으면 된다
				if fd, ok := d.(*ast.FuncDecl); ok {
					fd.Body = nil
				}
			}
			files = append(files, f)
		}
		conf := types.Config{Importer: stdImporter{}, Error: func(error) {}, IgnoreFuncBodies: true, FakeImportC: true}
		tp, _ := conf.Check(p, fset, files, nil)
		e.tp = tp
	})
	return e.tp
}

func parse(p string) *ast.File {
	parsedMu.Lock()
	f, ok := parsed[p]
	parsedMu.Unlock()
	if ok {
		return f
	}
	f, err := parser.ParseFile(fset, p, nil, parser.SkipObjectResolution)
	if f == nil || (err != nil && f.Name == nil) {
		f = nil
	}
	parsedMu.Lock()
	parsed[p] = f
	parseGen++
	gens[p] = parseGen
	parsedMu.Unlock()
	return f
}

// 함수를 담을 수 있는 꾸러미 변수인가 — 타입이 함수이거나(http.HandlerFunc 처럼 이름 붙은 것도), 바깥 꾸러미의 감싸개라 타입을 모르는 것
func holdsFunc(v *types.Var) bool {
	if v.IsField() || v.Pkg() == nil || v.Parent() != v.Pkg().Scope() {
		return false
	}
	switch t := v.Type().Underlying().(type) {
	case *types.Signature:
		return true
	case *types.Basic:
		return t.Kind() == types.Invalid
	}
	return false
}

// 파일이 선언한 함수 · 메서드 — "받는 쪽 타입.이름"(함수는 ".이름") → 이름 자리, 그리고 부름 꼴에 나올 수 있는 이름들(함수 · 메서드 · 타입 · 꾸러미 변수)
func declared(af *ast.File) (map[string]token.Pos, map[string]bool) {
	own, names := map[string]token.Pos{}, map[string]bool{}
	for _, d := range af.Decls {
		if g, ok := d.(*ast.GenDecl); ok {
			for _, s := range g.Specs {
				if ts, ok := s.(*ast.TypeSpec); ok {
					names[ts.Name.Name] = true // T(x) 는 부름 꼴이지만 타입을 바꾸는 것이다
				}
				if vs, ok := s.(*ast.ValueSpec); ok && g.Tok == token.VAR {
					for _, n := range vs.Names {
						names[n.Name] = true // h(x) — 함수를 담은 변수일 수 있다
					}
				}
			}
			continue
		}
		fd, ok := d.(*ast.FuncDecl)
		if !ok {
			continue
		}
		recv := ""
		if fd.Recv != nil && len(fd.Recv.List) > 0 {
			recv = baseName(fd.Recv.List[0].Type)
		}
		names[fd.Name.Name] = true
		if key := recv + "." + fd.Name.Name; own[key] == token.NoPos {
			own[key] = fd.Name.Pos()
		}
	}
	return own, names
}

// 받는 쪽 식(*T · T[K] · (T))의 타입 이름
func baseName(e ast.Expr) string {
	for {
		switch x := e.(type) {
		case *ast.StarExpr:
			e = x.X
		case *ast.ParenExpr:
			e = x.X
		case *ast.IndexExpr:
			e = x.X
		case *ast.IndexListExpr:
			e = x.X
		case *ast.Ident:
			return x.Name
		default:
			return ""
		}
	}
}

// 메서드의 받는 쪽 타입 이름(함수면 빈 글)
func recvName(f *types.Func) string {
	r := f.Type().(*types.Signature).Recv()
	if r == nil {
		return ""
	}
	t := types.Unalias(r.Type())
	if p, ok := t.(*types.Pointer); ok {
		t = types.Unalias(p.Elem())
	}
	if n, ok := t.(*types.Named); ok {
		return n.Obj().Name()
	}
	return ""
}

// 통째로 읽지 않을 파일 — 64MiB 를 넘거나 보통 파일이 아니다(가리키는 쪽을 본다). 하나가 읽개의 메모리 상한을 넘겨 Go 답이 모두 사라졌다
const maxFile = 64 << 20

func tooBig(p string) bool {
	fi, err := os.Stat(p)
	return err == nil && (!fi.Mode().IsRegular() || fi.Size() > maxFile)
}

func readMod() ([]byte, error) {
	if tooBig("go.mod") {
		return nil, os.ErrInvalid
	}
	return os.ReadFile("go.mod")
}

// 링크를 다 따라간 자리가 within 밖인가(within 이 비면 아니다)
func leaves(p, within string) bool {
	if within == "" {
		return false
	}
	top, err := filepath.EvalSymlinks(within)
	if err != nil {
		return true
	}
	real, err := filepath.EvalSymlinks(p)
	if err != nil {
		return true
	}
	r, err := filepath.Rel(top, real)
	return err != nil || r == ".." || strings.HasPrefix(r, "../")
}

var (
	root string
	t0   time.Time
	// 시작할 때 낸 알림(표준 오류에도 찍는다) — 띄워 둔 모드는 이것을 파일에 남겨 code-lanesd 가 한 번 돌릴 때와 같은 알림을 읽게 한다
	startNotes []string
)

var lapAt = time.Now()

// GOLITE_LAPS 가 있으면 단계마다 걸린 시간을 표준 오류에 찍는다(재는 용도)
func lap(name string) {
	if os.Getenv("GOLITE_LAPS") != "" {
		fmt.Fprintf(os.Stderr, "lap %-10s %6.1fms\n", name, float64(time.Since(lapAt).Microseconds())/1000)
		lapAt = time.Now()
	}
}

func note(s string) {
	s = strings.TrimRight(s, "\n")
	startNotes = append(startNotes, s)
	fmt.Fprintln(os.Stderr, s)
}

func main() {
	flag.Parse()
	t0 = time.Now()
	setup()
	if *serveMode {
		serve()
		return
	}
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	var disp *bufio.Writer
	if *dispOut != "" {
		if f, err := os.Create(*dispOut); err == nil {
			disp = bufio.NewWriter(f)
			defer func() { disp.Flush(); f.Close() }()
		}
	}
	fmt.Fprint(os.Stderr, compute(out, disp, nil))
}

// 플래그를 읽은 뒤 한 번만 하는 준비 — 모듈 이름 · GOROOT · 표준 타입 캐시 폴더
func setup() {
	root, _ = os.Getwd()
	if b, err := readMod(); err == nil {
		for _, l := range strings.Split(string(b), "\n") {
			if strings.HasPrefix(l, "module ") {
				mod = strings.TrimSpace(strings.TrimPrefix(l, "module "))
			}
		}
	}
	goroot = os.Getenv("GOROOT")
	if goroot == "" {
		goroot = runtime.GOROOT()
	}
	if *cacheDir != "" { // 표준 라이브러리 타입 파일은 Go 판마다 따로 둔다(판이 바뀌면 새로 만든다)
		ver := ""
		if goroot != "" { // goroot 가 비면 상대 경로가 되어 분석하는 저장소의 VERSION 을 읽게 된다
			if b, err := os.ReadFile(filepath.Join(goroot, "VERSION")); err == nil {
				ver = strings.TrimSpace(strings.SplitN(string(b), "\n", 2)[0])
			}
		}
		if !regexp.MustCompile(`^go[0-9][0-9A-Za-z.+-]*$`).MatchString(ver) {
			ver = ""
		}
		if ver == "" { // Go 가 없으면 남겨 둔 판이 하나뿐일 때 그것을 쓴다
			if ents, _ := os.ReadDir(*cacheDir); len(ents) == 1 && ents[0].IsDir() {
				ver = ents[0].Name()
			}
		}
		if ver == "" {
			ver = runtime.Version()
		}
		*cacheDir = filepath.Join(*cacheDir, ver, ctx.GOOS+"_"+ctx.GOARCH) // 표준 타입은 OS · CPU 종류에 따라 다르다
	}
	if _, err := os.Stat(filepath.Join(goroot, "src", "sync", "atomic")); err != nil && *ext == "stdsrc" {
		if ents, _ := os.ReadDir(*cacheDir); *cacheDir != "" && len(ents) > 0 {
			note(fmt.Sprintln("GOROOT 소스가 없다 — 표준 라이브러리는 남겨 둔 타입 파일만 쓴다:", *cacheDir))
		} else {
			note(fmt.Sprintln("GOROOT 소스도 남겨 둔 타입 파일도 없어 표준 라이브러리는 빈 껍데기로 푼다:", goroot))
			*ext = "fake"
		}
	}
	ctx.GOROOT = goroot
	ctx.CgoEnabled = true
}

// 읽을 파일을 찾고 풀어 쓰임 표(out)와 인터페이스 부름 표(disp, nil 이면 안 냄)를 쓴다. 돌려주는 글은 표준 오류에 찍을 요약.
// rs 가 nil 이면 한 번 돌리는 길(아무것도 남기지 않음), 있으면 띄워 둔 길 — 바뀌지 않은 파일의 파싱과 바뀌지 않은 꾸러미의 타입 풀이 · 쓰임 줄을 이어 쓴다.
func compute(out *bufio.Writer, disp *bufio.Writer, rs *resState) string {
	lapAt = time.Now()
	defer rs.turnMemo()
	var report strings.Builder
	var paths []string
	extra := map[string]bool{}
	fileTags := map[string][]string{} // 파일 → 그 파일 조건에 나오는 사용자 꼬리표
	filepath.WalkDir(root, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return nil
		}
		base := d.Name()
		if d.IsDir() {
			if p != root {
				if strings.HasPrefix(base, ".") || strings.HasPrefix(base, "_") || base == "vendor" || base == "testdata" || base == "node_modules" {
					return filepath.SkipDir
				}
				if _, e := os.Stat(filepath.Join(p, "go.mod")); e == nil {
					return filepath.SkipDir
				}
			}
			return nil
		}
		if strings.HasSuffix(base, ".go") && !strings.HasSuffix(base, "_test.go") {
			if d.Type()&fs.ModeSymlink != 0 && leaves(p, *within) || tooBig(p) {
				return nil
			}
			paths = append(paths, p)
			for _, t := range headerTags(p, d, rs) {
				extra[t] = true
				fileTags[p] = append(fileTags[p], t)
			}
		}
		return nil
	})
	lap("walk")
	var custom []string
	for t := range extra {
		if !knownTag(t) {
			custom = append(custom, t)
		}
	}
	sort.Strings(custom)
	rootSlash := root + string(filepath.Separator)
	rel := func(f string) string {
		if strings.HasPrefix(f, rootSlash) && filepath.Clean(f) == f { // 뿌리 안의 깨끗한 경로는 앞을 떼면 된다(Rel 과 같은 값)
			return f[len(rootSlash):]
		}
		r, err := filepath.Rel(root, f)
		if err != nil || strings.HasPrefix(r, "..") {
			return ""
		}
		return r
	}
	importPath := func(dir string) string {
		rd, _ := filepath.Rel(root, dir)
		if rd == "." {
			return mod
		}
		return mod + "/" + filepath.ToSlash(rd)
	}
	// 바퀴마다 꾸러미 파일 목록을 만든다
	sets := func(tags []string) map[string][]string {
		c := ctx
		c.BuildTags = tags
		out := map[string][]string{}
		for _, p := range paths {
			dir := filepath.Dir(p)
			var ok bool
			if tags == nil && rs != nil {
				ok = rs.matchFile(p)
			} else {
				ok, _ = c.MatchFile(dir, filepath.Base(p))
			}
			if !ok {
				continue
			}
			out[importPath(dir)] = append(out[importPath(dir)], p)
		}
		return out
	}
	base := sets(nil)
	// 꼬리표 바퀴: 꼬리표 없이는 빠지는 파일마다 그 파일을 넣는 가장 작은 꼬리표 묶음을 찾는다.
	// 이미 고른 바퀴가 그 파일을 넣으면 새 바퀴를 만들지 않는다 — 서로 배타적인 꼬리표(prod/dev)는 다른 바퀴가 된다.
	lap("sets")
	assigns, uncovered := tagAssignments(paths, fileTags)
	projPkg := map[string]bool{} // 이 모듈의 꾸러미(어느 바퀴에서든)
	for _, p := range paths {
		projPkg[importPath(filepath.Dir(p))] = true
	}
	// 모든 파일을 한 번만 함께 읽는다
	var wg sync.WaitGroup
	sem := make(chan struct{}, *jobs)
	for _, p := range paths {
		wg.Add(1)
		sem <- struct{}{}
		go func(p string) { defer wg.Done(); parse(p); <-sem }(p)
	}
	wg.Wait()
	if rs != nil { // 없어진 파일의 파싱 · 도장은 버린다
		here := make(map[string]bool, len(paths))
		for _, p := range paths {
			here[p] = true
		}
		for p := range parsed {
			if !here[p] {
				delete(parsed, p)
				delete(gens, p)
				delete(rs.hdr, p)
			}
		}
		for p := range rs.hdr {
			if !here[p] {
				delete(rs.hdr, p)
			}
		}
	}
	// 따로 고른 꼬리표 바퀴를 합쳐 본다: 합쳐도 맡은 파일이 다 들어가고, 같은 꾸러미에 같은 이름 선언이 겹치지 않으면(prod/dev 같은 갈래가 아니면) 한 바퀴로
	lap("parse")
	assigns = mergeAssignments(assigns, paths, fileTags, sets)
	seen := map[string]bool{}
	dseen := map[string]bool{}
	dsites := map[string]int{} // 인터페이스 부름 지점 → 구현 수
	nFiles := map[string]bool{}
	pass := func(set map[string][]string, only map[string]bool) {
		cached := rs != nil && only == nil && len(assigns) == 0 // 꼬리표 바퀴가 있으면 그 바퀴가 같은 꾸러미를 다시 풀므로 캐시는 꼬리표 없는 저장소에서만
		w := &world{pkgs: map[string]*pkg{}}
		outside := false // 뿌리 밖(rel 이 빈 글)에 놓인 파일이 있다 — 서로 다른 꾸러미가 같은 줄을 낼 수 있어 꾸러미별 겹침 거르기를 쓰지 않는다
		for ip, fl := range set {
			if only != nil && !only[ip] {
				continue
			}
			pk := &pkg{path: ip, done: make(chan struct{})}
			for _, p := range fl {
				f := parsed[p]
				if f == nil {
					continue
				}
				if len(pk.files) > 0 && pk.files[0].Name.Name != f.Name.Name {
					continue
				}
				pk.files = append(pk.files, f)
				pk.sig = append(pk.sig, p+"@"+strconv.Itoa(gens[p]))
				nFiles[rel(p)] = true
				if rel(p) == "" {
					outside = true
				}
			}
			w.pkgs[ip] = pk
		}
		// 모듈 안 꾸러미만 따라 다른 바퀴에서 이미 푼 꾸러미를 가져와야 하는 경우(only 가 있을 때)는 base 바퀴 결과를 쓴다
		for _, pk := range w.pkgs {
			ds := map[string]bool{}
			for _, f := range pk.files {
				for _, im := range f.Imports {
					q := strings.Trim(im.Path.Value, "\"`")
					if _, ok := w.pkgs[q]; ok && q != pk.path {
						ds[q] = true
					}
				}
			}
			for q := range ds {
				pk.deps = append(pk.deps, q)
			}
			sort.Strings(pk.deps)
		}
		// 순환 끊기: 정렬된 차례로 깊이 우선으로 돌며 되돌아가는 간선만 빈 꾸러미로 가져오게 한다(남은 그래프는 순환이 없다)
		state := map[string]int{}
		var dfs func(ip string)
		dfs = func(ip string) {
			state[ip] = 1
			pk := w.pkgs[ip]
			var keep []string
			for _, d := range pk.deps {
				switch state[d] {
				case 1:
					if pk.cut == nil {
						pk.cut = map[string]bool{}
					}
					pk.cut[d] = true
					cutEdges[ip+" -> "+d] = true
					continue
				case 0:
					dfs(d)
				}
				keep = append(keep, d)
			}
			pk.deps = keep
			state[ip] = 2
		}
		wips := make([]string, 0, len(w.pkgs))
		for ip := range w.pkgs {
			wips = append(wips, ip)
		}
		sort.Strings(wips)
		for _, ip := range wips {
			if state[ip] == 0 {
				dfs(ip)
			}
		}
		// 의존이 끝나면 바로 푼다(층을 기다리지 않음) — 순환은 없다고 보되, 있으면 빈 꾸러미로 넘어간다
		var cw sync.WaitGroup
		for _, pk := range w.pkgs {
			cw.Add(1)
			go func(pk *pkg) {
				defer cw.Done()
				defer close(pk.done)
				for _, d := range pk.deps { // 자리(sem)를 잡기 전에 의존이 끝나기를 기다린다 — 자리를 쥔 채 기다리는 일이 없다
					<-w.pkgs[d].done
				}
				if cached {
					// 입력(파일의 파싱 · 끊은 순환 · 의존 꾸러미의 풀이)이 앞 바퀴와 같으면 앞 풀이를 그대로 쓴다 — 가져다 쓴 꾸러미가 새로 풀렸으면 그 ver 가 달라 다시 푼다
					pk.key = pkgKey(pk, w)
					if c := rs.pkgs[pk.path]; c != nil && c.key == pk.key {
						pk.tp, pk.info, pk.ver, pk.hit = c.tp, c.info, c.ver, c
						return
					}
					pk.ver = rs.ver.Add(1)
					rs.rechecked.Add(1)
				}
				sem <- struct{}{}
				defer func() { <-sem }()
				pk.info = &types.Info{Uses: map[*ast.Ident]types.Object{}, Selections: map[*ast.SelectorExpr]*types.Selection{}}
				if disp != nil {
					pk.info.Instances = map[*ast.Ident]types.Instance{}
				}
				conf := types.Config{Importer: pkgImp{w, pk}, Error: func(error) { nErr.Add(1) }, FakeImportC: true, DisableUnusedImportCheck: true}
				undo := keepAsserted(pk.files)
				pk.tp, _ = conf.Check(pk.path, fset, pk.files, pk.info)
				undo()
			}(pk)
		}
		cw.Wait()
		lap("check")
		// CHA 용 구현 후보: 이 모듈에 선언된 이름 있는 타입(인터페이스 빼고) + 코드에 나온 제네릭 타입의 구체 인스턴스(Set[int]).
		// 또 제네릭 함수 · 타입이 어디서(감싼 함수) 어떤 타입 인자로 쓰였는지 모아, 타입 매개변수가 든 인터페이스 부름(binder[H, S])을 구체 타입으로 바꿔 본다.
		var impls []types.Type
		funcInst := map[*types.Func][]instRec{}
		typeInst := map[*types.TypeName][]instRec{}
		encl := map[*ast.CallExpr]*types.Func{}
		var mapsMu sync.Mutex
		mapsMemo := map[*types.Func][]map[*types.TypeParam]types.Type{}
		getMaps := func(F *types.Func) []map[*types.TypeParam]types.Type {
			if F == nil {
				return nil
			}
			mapsMu.Lock()
			defer mapsMu.Unlock()
			if v, ok := mapsMemo[F]; ok {
				return v
			}
			v := concreteMaps(F, funcInst, typeInst, 0, map[*types.Func]bool{}, mapsMemo)
			mapsMemo[F] = v
			return v
		}
		if disp != nil {
			seenT := map[string]bool{}
			for _, ip := range wips {
				pk := w.pkgs[ip]
				if pk.tp == nil {
					continue
				}
				if pk.hit != nil && pk.hit.prep != nil { // 앞 바퀴와 같은 입력이면 이 꾸러미의 구현 후보 · 인스턴스 기록도 같다
					pk.prep = pk.hit.prep
				} else {
					pk.prep = prepOf(pk)
				}
				impls = append(impls, pk.prep.scope...)
				for _, r := range pk.prep.recs {
					switch {
					case r.call != nil:
						encl[r.call] = r.fn
					case r.fobj != nil:
						funcInst[r.fobj] = append(funcInst[r.fobj], r.rec)
					default:
						typeInst[r.tobj] = append(typeInst[r.tobj], r.rec)
						if r.nt != nil && !seenT[r.key] {
							seenT[r.key] = true
							impls = append(impls, r.nt)
						}
					}
				}
			}
		}
		lap("dispprep")
		ips := make([]string, 0, len(w.pkgs))
		for ip := range w.pkgs {
			ips = append(ips, ip)
		}
		sort.Strings(ips)
		results := make([][]string, len(ips))
		dres := make([][]string, len(ips))
		var ew sync.WaitGroup
		for i, ip := range ips {
			ew.Add(1)
			go func(i int, pk *pkg) {
				defer ew.Done()
				sem <- struct{}{}
				defer func() { <-sem }()
				var lines, dl []string
				reuse := pk.hit != nil && pk.hit.hasLines // 앞 바퀴와 같은 입력이면 쓰임 줄도 같다(정의 쪽 파일도 그대로)
				local := map[implKey]uint8{}              // 이 꾸러미 몫에서 새로 물은 구현 여부(바퀴가 끝나면 rs 에 합친다)
				defer rs.keepLocal(local)
				for fi, af := range pk.files {
					from := rel(fset.PositionFor(af.Pos(), false).Filename)
					calls := rs.callsOf(pk.sig[fi], af)
					callee := map[*ast.Ident]bool{}
					var own map[string]token.Pos // 이 파일이 선언한 함수 · 메서드("받는 쪽 타입.이름")와 그 이름들
					var ownNames map[string]bool
					if !reuse && *sameFile {
						own, ownNames = declared(af)
					}
					if !reuse {
						for _, c := range calls {
							fn := ast.Unparen(c.Fun)
							switch x := fn.(type) {
							case *ast.IndexExpr:
								fn = x.X
							case *ast.IndexListExpr:
								fn = x.X
							}
							switch x := fn.(type) {
							case *ast.Ident:
								callee[x] = true
							case *ast.SelectorExpr:
								callee[x.Sel] = true
							}
						}
					}
					ast.Inspect(af, func(n ast.Node) bool {
						if reuse {
							return false // 쓰임 줄은 앞 바퀴 것을 쓴다 — 나무를 더 훑지 않는다
						}
						id, ok := n.(*ast.Ident)
						if !ok {
							return true
						}
						o := pk.info.Uses[id]
						if o == nil {
							return true
						}
						named := callee[id] && ownNames[id.Name]
						to, at := "", token.NoPos
						if o.Pkg() != nil && o.Pos().IsValid() {
							switch x := o.(type) {
							case *types.Func:
								o = x.Origin()
							case *types.Var:
								o = x.Origin()
							}
							at = o.Pos()
							to = rel(fset.PositionFor(at, false).Filename)
						}
						f, isFunc := o.(*types.Func)
						if named && isFunc && to != from && o.Pkg() == pk.tp {
							// 한 꾸러미의 두 파일이 같은 함수를 선언했다(연습 문제 폴더) — go/types 는 먼저 읽은 쪽만 알지만 이 파일의 부름은 이 파일의 것이다
							if p, ok := own[recvName(f)+"."+f.Name()]; ok {
								to, at = from, p
							}
						}
						v, _ := o.(*types.Var)
						holder := v != nil && to == from && *sameFile && holdsFunc(v)
						if named && (to != from || !isFunc) && !holder {
							lines = append(lines, fmt.Sprintf("%s\t%d\t%s\t%s\taway\t\n", from, fset.PositionFor(id.Pos(), false).Line, from, id.Name))
						}
						if to == "" {
							return true
						}
						// 같은 파일 안은 부름만 — 지도 선이 아니라 "누가 부르나" 답에 쓴다
						if to == from && (!isFunc || !callee[id] || !*sameFile) && !holder {
							return true
						}
						kind := ""
						switch x := o.(type) {
						case *types.Func:
							kind = "funcval"
							if callee[id] {
								kind = "call"
							}
						case *types.Var:
							switch {
							case callee[id]:
								kind = "call"
							case x.IsField():
								kind = "field"
							case holder:
								kind = "funcval"
							case x.Parent() == x.Pkg().Scope():
								kind = "pkgvar"
								if types.Identical(x.Type(), types.Universe.Lookup("error").Type()) {
									kind = "errvar"
								}
							default:
								return true
							}
						case *types.TypeName:
							kind = "type"
						case *types.Const:
							kind = "const"
						default:
							return true
						}
						lines = append(lines, fmt.Sprintf("%s\t%d\t%s\t%s\t%s\t%d\n", from, fset.PositionFor(id.Pos(), false).Line, to, o.Name(), kind, fset.PositionFor(at, false).Line)) // 6칸째 = 정의 줄(지도 노드 이름, 채점기는 5칸만 봄)
						return true
					})
					if disp == nil {
						continue
					}
					// 인터페이스 메서드 부름 → 이 모듈에서 그 인터페이스를 채우는 타입의 메서드(CHA)
					for _, c := range calls {
						se, ok := ast.Unparen(c.Fun).(*ast.SelectorExpr)
						if !ok {
							continue
						}
						sel := pk.info.Selections[se]
						if sel == nil || sel.Kind() != types.MethodVal {
							continue
						}
						m := sel.Obj().(*types.Func)
						recvT := sel.Recv()
						iface, ok := recvT.Underlying().(*types.Interface)
						if !ok {
							if pt, ok2 := recvT.(*types.Pointer); ok2 {
								iface, ok = pt.Elem().Underlying().(*types.Interface)
							}
						}
						if !ok { // 구조체에 묻힌 인터페이스의 메서드(c.Run() — c 가 a.Runner 를 품음)도 인터페이스 부름이다
							if r := m.Type().(*types.Signature).Recv(); r != nil {
								if it, ok2 := r.Type().Underlying().(*types.Interface); ok2 {
									iface, ok, recvT = it, true, r.Type()
								}
							}
						}
						if !ok {
							continue
						}
						if m.Pkg() == nil || !(projPkg[m.Pkg().Path()] || (*ext == "stdsrc" && isStd(m.Pkg().Path()))) {
							continue // 껍데기(바깥 꾸러미) 인터페이스는 속이 비어 구현을 가릴 수 없다
						}
						line := fset.PositionFor(se.Sel.Pos(), false).Line
						key := fmt.Sprintf("%s:%d:%s", from, line, m.Name())
						dkind := "dispatch" // 이 모듈의 인터페이스
						if isStd(m.Pkg().Path()) {
							dkind = "dispatch-std" // 표준 라이브러리 인터페이스(io.Writer 등) — CHA 로는 헛선이 섞여(한 Go 저장소에서 48 중 17) 따로 표시
						}
						ifaces := []*types.Interface{iface}
						if _, isTP := recvT.(*types.TypeParam); !isTP && hasTP(recvT, 0) {
							for _, cm := range getMaps(encl[c]) {
								if it, ok := subst(recvT, cm, 0).Underlying().(*types.Interface); ok {
									ifaces = append(ifaces, it)
								}
							}
						}
						n := 0
						got := map[string]bool{}
						for ii, it := range ifaces {
							for _, T := range impls {
								var recv types.Type
								switch rs.implements(local, T, it, cached && ii == 0 && it == iface) {
								case implByValue:
									recv = T
								case implByPointer:
									recv = types.NewPointer(T)
								default:
									continue
								}
								obj, _, _ := types.LookupFieldOrMethod(recv, true, m.Pkg(), m.Name())
								if obj == nil || !obj.Pos().IsValid() {
									continue
								}
								f, ok := obj.(*types.Func)
								if !ok { // 필드는 인터페이스를 채우지 못한다(속 모르는 묻힌 타입이 있으면 go/types 가 채운다고 답한다)
									continue
								}
								sig := f.Type().(*types.Signature) // 묻힌 인터페이스로 채운 타입은 다시 인터페이스 부름일 뿐 — 진짜 구현은 다른 후보가 낸다
								if r := sig.Recv(); r != nil && types.IsInterface(r.Type()) {
									continue
								}
								if !sameShape(sig, m.Type().(*types.Signature)) {
									continue
								}
								to := rel(fset.PositionFor(obj.Pos(), false).Filename)
								if to == "" || got[to] {
									continue
								}
								got[to] = true
								n++
								dl = append(dl, fmt.Sprintf("%s\t%d\t%s\t%s\t%s\t%d\n", from, line, to, m.Name(), dkind, fset.PositionFor(obj.Pos(), false).Line))
							}
						}
						dl = append(dl, fmt.Sprintf("#site\t%s\t%d\n", key, n))
					}
				}
				if reuse {
					lines = pk.hit.lines
				}
				results[i], dres[i] = lines, dl
			}(i, w.pkgs[ip])
		}
		ew.Wait()
		lap("rows")
		if cached { // 이 바퀴의 풀이 · 쓰임 줄을 다음 바퀴에 남긴다(없어진 꾸러미는 빠진다)
			next := make(map[string]*pkgEntry, len(w.pkgs))
			for i, ip := range ips {
				pk := w.pkgs[ip]
				next[ip] = &pkgEntry{key: pk.key, tp: pk.tp, info: pk.info, ver: pk.ver, lines: results[i], hasLines: true, prep: pk.prep}
			}
			rs.pkgs = next
		}
		lap("cache")
		for i := range ips {
			if cached && !outside {
				// 꼬리표 바퀴가 없고 파일마다 한 꾸러미에만 들어 꾸러미끼리 같은 줄이 없다 — 꾸러미별로 겹침을 거른 글을 이어 붙이면 아래의 전체 겹침 거르기와 같은 글이다.
				// 입력이 같아 줄을 그대로 쓴 꾸러미는 앞 바퀴에 만든 글도 그대로 쓴다.
				e := rs.pkgs[ips[i]]
				if h := w.pkgs[ips[i]].hit; h != nil && h.merged {
					e.mtext, e.merged = h.mtext, true
				} else {
					e.mtext, e.merged = joinUnique(results[i]), true
				}
				out.WriteString(e.mtext)
			} else {
				for _, l := range results[i] {
					if !seen[l] {
						seen[l] = true
						out.WriteString(l)
					}
				}
			}
			var dtext strings.Builder
			dlocal := map[string]struct{}{}
			for _, l := range dres[i] {
				if strings.HasPrefix(l, "#site\t") {
					f := strings.Split(strings.TrimSpace(l), "\t")
					var n int
					fmt.Sscan(f[2], &n)
					if old, ok := dsites[f[1]]; !ok || n > old {
						dsites[f[1]] = n
					}
					continue
				}
				if cached && !outside {
					if _, ok := dlocal[l]; !ok {
						dlocal[l] = struct{}{}
						dtext.WriteString(l)
					}
					continue
				}
				if !dseen[l] {
					dseen[l] = true
					disp.WriteString(l)
				}
			}
			if cached && !outside && disp != nil {
				disp.WriteString(dtext.String())
			}
		}
	}
	pass(base, nil)
	lap("merge")
	nPass2 := 0
	for _, a := range assigns {
		tagged := sets(a)
		// 꼬리표를 켜면 파일 목록이 바뀌는 꾸러미와, 그것을 (거쳐) 가져다 쓰는 꾸러미만 다시 푼다
		changed := map[string]bool{}
		for ip, fl := range tagged {
			if strings.Join(fl, "|") != strings.Join(base[ip], "|") {
				changed[ip] = true
			}
		}
		rdeps := map[string][]string{}
		for ip, fl := range tagged {
			for _, p := range fl {
				if f := parsed[p]; f != nil {
					for _, im := range f.Imports {
						q := strings.Trim(im.Path.Value, "\"`")
						rdeps[q] = append(rdeps[q], ip)
					}
				}
			}
		}
		need := map[string]bool{}
		var stack []string
		for ip := range changed {
			stack = append(stack, ip)
		}
		for len(stack) > 0 {
			ip := stack[len(stack)-1]
			stack = stack[:len(stack)-1]
			if need[ip] {
				continue
			}
			need[ip] = true
			stack = append(stack, rdeps[ip]...)
		}
		// 다시 푸는 꾸러미가 가져다 쓰는 나머지 꾸러미도 함께 풀어야 하므로(같은 바퀴 안에서만 서로 가져온다) 의존도 넣는다
		var add func(string)
		add = func(ip string) {
			for _, p := range tagged[ip] {
				if f := parsed[p]; f != nil {
					for _, im := range f.Imports {
						q := strings.Trim(im.Path.Value, "\"`")
						if _, ok := tagged[q]; ok && !need[q] {
							need[q] = true
							add(q)
						}
					}
				}
			}
		}
		for ip := range need {
			add(ip)
		}
		nPass2 += len(need)
		pass(tagged, need)
	}
	if disp != nil {
		one, zero, many := 0, 0, 0
		for _, n := range dsites {
			switch {
			case n == 0:
				zero++
			case n == 1:
				one++
			default:
				many++
			}
		}
		fmt.Fprintf(&report, "인터페이스 메서드 부름 지점(모듈 안 인터페이스) %d = 구현 하나 %d · 여럿 %d · 없음 %d\n", len(dsites), one, many, zero)
	}
	fmt.Fprintf(&report, "가벼운 타입 풀이(%s, -j %d): 파일 %d · 꾸러미 %d(+꼬리표 바퀴 %d번 %v · 다시 푼 꾸러미 %d · 꼬리표로도 못 넣은 파일 %d · 사용자 꼬리표 %d) · 끊은 순환 %d · 무시한 오류 %d · 껍데기 %d · 표준 %d(남겨 둔 것에서 %d) · %.2f초\n",
		*ext, *jobs, len(nFiles), len(base), len(assigns), assigns, nPass2, uncovered, len(custom), len(cutEdges), nErr.Load(), len(fakes), len(stdPkgs), nCacheHit.Load(), time.Since(t0).Seconds())
	return report.String()
}

// 파일 머리의 빌드 조건에 나오는 사용자 꼬리표(알려진 운영체제 · 구조 · go1.x 가 아닌 것)를 나온 차례대로.
// 띄워 둔 길(rs)이면 크기 · 바뀐 시각이 같은 파일은 다시 읽지 않는다(일반 파일만 — 링크는 가리키는 쪽이 바뀌어도 링크의 도장은 그대로다).
func headerTags(p string, d fs.DirEntry, rs *resState) []string {
	var stamp fileStamp
	cacheable := false
	if rs != nil {
		if d.Type().IsRegular() && !rs.forced[p] {
			if fi, err := d.Info(); err == nil {
				stamp, cacheable = fileStamp{fi.Size(), fi.ModTime().UnixNano()}, true
				if h, ok := rs.hdr[p]; ok && h.stamp == stamp {
					return h.tags
				}
			}
		}
		delete(parsed, p) // 바뀌었거나 믿을 수 없는 파일 — 파싱을 다시 한다
		delete(rs.hdr, p)
	}
	b, e := os.ReadFile(p)
	if e != nil {
		return nil
	}
	var tags []string
	head := ""
	if !strings.HasPrefix(string(b), "package ") {
		head = strings.SplitN(string(b), "\npackage ", 2)[0]
	}
	for _, ln := range strings.Split(head, "\n") {
		ln = strings.TrimSpace(ln)
		if !constraint.IsGoBuild(ln) && !constraint.IsPlusBuild(ln) {
			continue
		}
		x, err := constraint.Parse(ln)
		if err != nil {
			continue
		}
		x.Eval(func(t string) bool { // Eval 은 && · || 양쪽을 다 본다
			if !knownTag(t) {
				tags = append(tags, t)
			}
			return true
		})
	}
	if rs != nil && cacheable {
		rs.hdr[p] = hdrEntry{stamp, tags}
	}
	return tags
}

func knownTag(t string) bool {
	switch t {
	case "aix", "android", "darwin", "dragonfly", "freebsd", "hurd", "illumos", "ios", "js", "linux", "nacl", "netbsd", "openbsd", "plan9", "solaris", "wasip1", "windows", "zos", "unix", // go/build syslist.go knownOS
		"386", "amd64", "amd64p32", "arm", "armbe", "arm64", "arm64be", "loong64", "mips", "mipsle", "mips64", "mips64le", "mips64p32", "mips64p32le", "ppc", "ppc64", "ppc64le", "riscv", "riscv64", "s390", "s390x", "sparc", "sparc64", "wasm", // knownArch
		"cgo", "ignore", "gc", "gccgo", "race", "msan", "asan", "purego", "appengine", "tools", "generate":
		return true
	}
	return strings.HasPrefix(t, "go1") || strings.HasPrefix(t, "goexperiment")
}

type instRec struct {
	args   []types.Type
	caller *types.Func // 이 인스턴스를 쓴 함수(그 함수도 제네릭이면 거슬러 올라가 구체 타입을 찾는다)
}

// 선언(FuncDecl)에 해당하는 함수 객체 — Defs 표 없이 꾸러미 범위와 받는 타입의 메서드에서 찾는다
func declFunc(tp *types.Package, fd *ast.FuncDecl) *types.Func {
	if tp == nil {
		return nil
	}
	if fd.Recv == nil || len(fd.Recv.List) == 0 {
		f, _ := tp.Scope().Lookup(fd.Name.Name).(*types.Func)
		return f
	}
	t := fd.Recv.List[0].Type
	for done := false; !done; {
		switch x := t.(type) {
		case *ast.StarExpr:
			t = x.X
		case *ast.ParenExpr:
			t = x.X
		case *ast.IndexExpr:
			t = x.X
		case *ast.IndexListExpr:
			t = x.X
		default:
			done = true
		}
	}
	id, ok := t.(*ast.Ident)
	if !ok {
		return nil
	}
	tn, ok := tp.Scope().Lookup(id.Name).(*types.TypeName)
	if !ok {
		return nil
	}
	nt, ok := tn.Type().(*types.Named)
	if !ok {
		return nil
	}
	for i := 0; i < nt.NumMethods(); i++ {
		if m := nt.Method(i); m.Name() == fd.Name.Name {
			return m
		}
	}
	return nil
}

// 제네릭 함수(또는 제네릭 타입의 메서드) F 의 타입 매개변수 → 실제로 쓰인 구체 타입 묶음들
func concreteMaps(F *types.Func, funcInst map[*types.Func][]instRec, typeInst map[*types.TypeName][]instRec, depth int, busy map[*types.Func]bool, memo map[*types.Func][]map[*types.TypeParam]types.Type) []map[*types.TypeParam]types.Type {
	if F == nil || depth > 3 || busy[F] { // 거슬러 오르는 길에 같은 함수가 또 나오면(재귀 · 서로 부름) 거기서 멈춘다
		return nil
	}
	if v, ok := memo[F]; ok {
		return v
	}
	busy[F] = true
	defer delete(busy, F)
	sig, _ := F.Type().(*types.Signature)
	if sig == nil {
		return nil
	}
	var tps *types.TypeParamList
	var recs []instRec
	switch {
	case sig.TypeParams().Len() > 0:
		tps, recs = sig.TypeParams(), funcInst[F.Origin()]
	case sig.RecvTypeParams().Len() > 0:
		r := sig.Recv().Type()
		if p, ok := r.(*types.Pointer); ok {
			r = p.Elem()
		}
		nt, ok := r.(*types.Named)
		if !ok {
			return nil
		}
		tps, recs = sig.RecvTypeParams(), typeInst[nt.Origin().Obj()]
	default:
		return nil
	}
	var out []map[*types.TypeParam]types.Type
	seen := map[string]bool{}
	add := func(args []types.Type) {
		if len(args) != tps.Len() {
			return
		}
		k := ""
		for _, a := range args {
			if hasTP(a, 0) {
				return
			}
			k += types.TypeString(a, nil) + ";"
		}
		if seen[k] {
			return
		}
		seen[k] = true
		m := map[*types.TypeParam]types.Type{}
		for i, a := range args {
			m[tps.At(i)] = a
		}
		out = append(out, m)
	}
	for _, r := range recs {
		open := false
		for _, a := range r.args {
			if hasTP(a, 0) {
				open = true
			}
		}
		if !open {
			add(r.args)
			continue
		}
		if r.caller == F {
			continue // 자기 안에서 자기 타입 매개변수로 쓴 것 — 새 정보가 없다
		}
		for _, cm := range concreteMaps(r.caller, funcInst, typeInst, depth+1, busy, memo) {
			args := make([]types.Type, len(r.args))
			for i, a := range r.args {
				args[i] = subst(a, cm, 0)
			}
			add(args)
		}
	}
	return out
}

// 매개변수 · 결과의 수(가변 인자 여부)가 다른 메서드는 그 인터페이스 메서드의 구현이 아니다. 속 모르는 묻힌 필드(바깥 꾸러미)가 있는 타입은
// go/types 가 무엇이든 채운다고 답해서 여기서 거른다. 수는 소스에 적힌 것이라 타입을 몰라도 맞다.
func sameShape(a, b *types.Signature) bool {
	return a.Params().Len() == b.Params().Len() && a.Results().Len() == b.Results().Len() && a.Variadic() == b.Variadic()
}

// 타입 안에 타입 매개변수가 있는가
func hasTP(t types.Type, depth int) bool {
	if depth > 8 {
		return false
	}
	switch x := t.(type) {
	case *types.TypeParam:
		return true
	case *types.Pointer:
		return hasTP(x.Elem(), depth+1)
	case *types.Slice:
		return hasTP(x.Elem(), depth+1)
	case *types.Array:
		return hasTP(x.Elem(), depth+1)
	case *types.Map:
		return hasTP(x.Key(), depth+1) || hasTP(x.Elem(), depth+1)
	case *types.Chan:
		return hasTP(x.Elem(), depth+1)
	case *types.Named:
		ta := x.TypeArgs()
		for i := 0; i < ta.Len(); i++ {
			if hasTP(ta.At(i), depth+1) {
				return true
			}
		}
	}
	return false
}

// 타입 매개변수를 구체 타입으로 바꾼다(이름 있는 제네릭 타입은 새로 인스턴스를 만든다)
func subst(t types.Type, m map[*types.TypeParam]types.Type, depth int) types.Type {
	if depth > 8 {
		return t
	}
	switch x := t.(type) {
	case *types.TypeParam:
		if v, ok := m[x]; ok {
			return v
		}
	case *types.Pointer:
		if e := subst(x.Elem(), m, depth+1); e != x.Elem() {
			return types.NewPointer(e)
		}
	case *types.Slice:
		if e := subst(x.Elem(), m, depth+1); e != x.Elem() {
			return types.NewSlice(e)
		}
	case *types.Array:
		if e := subst(x.Elem(), m, depth+1); e != x.Elem() {
			return types.NewArray(e, x.Len())
		}
	case *types.Map:
		k, v := subst(x.Key(), m, depth+1), subst(x.Elem(), m, depth+1)
		if k != x.Key() || v != x.Elem() {
			return types.NewMap(k, v)
		}
	case *types.Chan:
		if e := subst(x.Elem(), m, depth+1); e != x.Elem() {
			return types.NewChan(x.Dir(), e)
		}
	case *types.Named:
		ta := x.TypeArgs()
		if ta.Len() > 0 {
			args := make([]types.Type, ta.Len())
			changed := false
			for i := range args {
				args[i] = subst(ta.At(i), m, depth+1)
				if args[i] != ta.At(i) {
					changed = true
				}
			}
			if changed {
				if r, err := types.Instantiate(nil, x.Origin(), args, false); err == nil {
					return r
				}
			}
		}
	}
	return t
}

// 꼬리표 바퀴 고르기: 꼬리표 없이 빠지는 파일마다 그 파일을 넣는 가장 작은 사용자 꼬리표 묶음을 go/build 로 찾고,
// 이미 고른 바퀴가 그 파일을 넣으면 그대로 쓴다. 바퀴 하나는 곧 `go build -tags=...` 한 번과 같다.
func tagAssignments(paths []string, fileTags map[string][]string) ([][]string, int) {
	type want struct {
		p    string
		tags []string
	}
	var wants []want
	uncovered := 0
	for _, p := range paths {
		ts := append([]string(nil), fileTags[p]...)
		if len(ts) == 0 {
			continue
		}
		sort.Strings(ts)
		u := ts[:0]
		for i, t := range ts {
			if i == 0 || t != ts[i-1] {
				u = append(u, t)
			}
		}
		ts = u
		dir, bn := filepath.Dir(p), filepath.Base(p)
		if ok, _ := ctx.MatchFile(dir, bn); ok {
			continue
		}
		if len(ts) > 10 {
			ts = ts[:10]
		}
		masks := make([]int, 0, 1<<len(ts))
		for m := 1; m < 1<<len(ts); m++ {
			masks = append(masks, m)
		}
		sort.SliceStable(masks, func(i, j int) bool { return bits.OnesCount(uint(masks[i])) < bits.OnesCount(uint(masks[j])) })
		var found []string
		for _, m := range masks {
			var s []string
			for i, t := range ts {
				if m&(1<<i) != 0 {
					s = append(s, t)
				}
			}
			c := ctx
			c.BuildTags = s
			if ok, _ := c.MatchFile(dir, bn); ok {
				found = s
				break
			}
		}
		if found == nil {
			uncovered++
			continue
		}
		wants = append(wants, want{p, found})
	}
	sort.SliceStable(wants, func(i, j int) bool {
		if len(wants[i].tags) != len(wants[j].tags) {
			return len(wants[i].tags) > len(wants[j].tags)
		}
		return strings.Join(wants[i].tags, ",") < strings.Join(wants[j].tags, ",")
	})
	var assigns [][]string
	for _, w := range wants {
		dir, bn := filepath.Dir(w.p), filepath.Base(w.p)
		covered := false
		for _, a := range assigns {
			c := ctx
			c.BuildTags = a
			if ok, _ := c.MatchFile(dir, bn); ok {
				covered = true
				break
			}
		}
		if !covered {
			assigns = append(assigns, w.tags)
		}
	}
	return assigns, uncovered
}

// 꼬리표 바퀴 합치기 — 합친 바퀴가 각 바퀴가 맡던 파일을 다 넣고, 꾸러미 안 최상위 선언 이름이 겹치지 않을 때만
func mergeAssignments(assigns [][]string, paths []string, fileTags map[string][]string, sets func([]string) map[string][]string) [][]string {
	if len(assigns) < 2 {
		return assigns
	}
	needy := map[string]bool{} // 꼬리표 없이는 빠지는 파일
	for _, p := range paths {
		if len(fileTags[p]) == 0 {
			continue
		}
		if ok, _ := ctx.MatchFile(filepath.Dir(p), filepath.Base(p)); !ok {
			needy[p] = true
		}
	}
	covers := func(a []string) map[string]bool {
		m := map[string]bool{}
		c := ctx
		c.BuildTags = a
		for p := range needy {
			if ok, _ := c.MatchFile(filepath.Dir(p), filepath.Base(p)); ok {
				m[p] = true
			}
		}
		return m
	}
	type group struct {
		tags []string
		need map[string]bool
	}
	var groups []group
	for _, a := range assigns {
		need := covers(a)
		merged := false
		for gi := range groups {
			u := append(append([]string(nil), groups[gi].tags...), a...)
			sort.Strings(u)
			k := u[:0]
			for i, t := range u {
				if i == 0 || t != u[i-1] {
					k = append(k, t)
				}
			}
			u = k
			cu := covers(u)
			ok := true
			for p := range groups[gi].need {
				ok = ok && cu[p]
			}
			for p := range need {
				ok = ok && cu[p]
			}
			if ok && conflictFree(sets(u)) {
				groups[gi].tags = u
				for p := range need {
					groups[gi].need[p] = true
				}
				merged = true
				break
			}
		}
		if !merged {
			groups = append(groups, group{a, need})
		}
	}
	out := make([][]string, len(groups))
	for i, g := range groups {
		out[i] = g.tags
	}
	return out
}

// 꾸러미마다 최상위 선언(함수 · 메서드 · 타입 · 변수 · 상수) 이름이 겹치지 않는가 — 문법만 본다
func conflictFree(set map[string][]string) bool {
	for _, fl := range set {
		seen := map[string]bool{}
		mark := func(n string) bool {
			if n == "_" {
				return true
			}
			if seen[n] {
				return false
			}
			seen[n] = true
			return true
		}
		for _, p := range fl {
			f := parsed[p]
			if f == nil {
				continue
			}
			for _, d := range f.Decls {
				switch x := d.(type) {
				case *ast.FuncDecl:
					n := x.Name.Name
					if n == "init" {
						continue
					}
					if x.Recv != nil && len(x.Recv.List) > 0 {
						t := x.Recv.List[0].Type
						for done := false; !done; {
							switch y := t.(type) {
							case *ast.StarExpr:
								t = y.X
							case *ast.ParenExpr:
								t = y.X
							case *ast.IndexExpr:
								t = y.X
							case *ast.IndexListExpr:
								t = y.X
							default:
								done = true
							}
						}
						if id, ok := t.(*ast.Ident); ok {
							n = id.Name + "." + n
						}
					}
					if !mark(n) {
						return false
					}
				case *ast.GenDecl:
					for _, sp := range x.Specs {
						switch y := sp.(type) {
						case *ast.TypeSpec:
							if !mark(y.Name.Name) {
								return false
							}
						case *ast.ValueSpec:
							for _, id := range y.Names {
								if !mark(id.Name) {
									return false
								}
							}
						}
					}
				}
			}
		}
	}
	return true
}
