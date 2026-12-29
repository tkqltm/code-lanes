package main

import (
	"bufio"
	"bytes"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"
)

// 타입 단언 `x.(T)` 의 결과는 x 의 타입을 몰라도 T 다 — Go 규칙이고 T 는 소스에 적혀 있다. 바깥 모듈은 빈 꾸러미라 x 가 invalid 가 되기 쉽다.
// x 쪽의 쓰임 줄(여기서는 필드 Box)은 그대로 남아야 한다.
func TestAssertedTypeSurvivesUnknownOperand(t *testing.T) {
	dir := t.TempDir()
	write := func(name, text string) {
		p := filepath.Join(dir, name)
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("go.mod", "module ex.com/m\n\ngo 1.22\n")
	write("a/a.go", `package a

import "github.com/outside/dep"

type T struct{}

func (T) Run() {}

type Holder struct{ Box dep.Thing }
`)
	write("b/b.go", `package b

import (
	"ex.com/m/a"
	"github.com/outside/dep"
)

func F(w dep.Writer) {
	v := w.(*a.T)
	v.Run()
	if u, ok := w.Get().(a.T); ok {
		u.Run()
	}
	w.Get().(*a.T).Run()
}

func G(h a.Holder) {
	h.Box.(*a.T).Run()
}

func H(x any) {
	x.(*a.T).Run()
}
`)
	t.Chdir(dir)
	*ext = "fake"
	setup()
	var out bytes.Buffer
	w := bufio.NewWriter(&out)
	compute(w, nil, nil)
	w.Flush()
	var got []string
	for _, l := range strings.Split(out.String(), "\n") {
		if f := strings.Split(l, "\t"); len(f) == 6 && f[0] == "b/b.go" && (f[4] == "call" || f[4] == "field") {
			got = append(got, f[1]+" "+f[3]+" "+f[4])
		}
	}
	want := []string{"10 Run call", "12 Run call", "14 Run call", "18 Box field", "18 Run call", "22 Run call"}
	if strings.Join(sorted(got), "|") != strings.Join(want, "|") {
		t.Fatalf("got %q want %q", sorted(got), want)
	}
}

// 속 모르는 묻힌 필드(바깥 꾸러미)가 있는 타입을 go/types 는 어떤 인터페이스든 채운다고 답한다. 부를 그 메서드의 매개변수 · 결과 수가 다르면 구현이 아니다.
func TestDispatchSkipsMethodOfOtherShape(t *testing.T) {
	dir := t.TempDir()
	files := map[string]string{
		"go.mod": "module ex.com/s\n\ngo 1.22\n",
		"a/good.go": `package a

import "github.com/outside/dep"

type Good struct{ dep.Thing }

func (Good) Close() error { return nil }
`,
		"a/odd.go": `package a

import "github.com/outside/dep"

type Odd struct{ dep.Thing }

func (*Odd) Close() {}
`,
		"b/b.go": `package b

type Closer interface{ Close() error }

func Use(c Closer) {
	c.Close()
}
`,
		"b/c.go": `package b

import "ex.com/s/a"

var _ = []any{a.Good{}, a.Odd{}}
`,
	}
	for name, text := range files {
		p := filepath.Join(dir, name)
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	t.Chdir(dir)
	*ext = "fake"
	setup()
	var out, disp bytes.Buffer
	w, d := bufio.NewWriter(&out), bufio.NewWriter(&disp)
	compute(w, d, nil)
	w.Flush()
	d.Flush()
	var got []string
	for _, l := range strings.Split(disp.String(), "\n") {
		if f := strings.Split(l, "\t"); len(f) == 6 && f[0] == "b/b.go" {
			got = append(got, f[2]+" "+f[3])
		}
	}
	if strings.Join(sorted(got), "|") != "a/good.go Close" {
		t.Fatalf("got %q", sorted(got))
	}
}

// 속 모르는 묻힌 필드가 있는 타입에 인터페이스 메서드와 이름이 같은 필드만 있으면 구현이 아니다 — 필드는 인터페이스를 채우지 못한다.
func TestDispatchSkipsFieldOfSameName(t *testing.T) {
	dir := t.TempDir()
	files := map[string]string{
		"go.mod": "module ex.com/f\n\ngo 1.22\n",
		"a/a.go": `package a

import "github.com/outside/dep"

type Config struct {
	dep.Thing
	Token string
}

type Real struct{}

func (Real) Token() string { return "" }
`,
		"b/b.go": `package b

type Tokener interface{ Token() string }

func Use(v any) {
	if t, ok := v.(Tokener); ok {
		t.Token()
	}
}
`,
		"b/c.go": `package b

import "ex.com/f/a"

var _ = []any{a.Config{}, a.Real{}}
`,
	}
	for name, text := range files {
		p := filepath.Join(dir, name)
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	t.Chdir(dir)
	*ext = "fake"
	setup()
	var out, disp bytes.Buffer
	w, d := bufio.NewWriter(&out), bufio.NewWriter(&disp)
	compute(w, d, nil)
	w.Flush()
	d.Flush()
	var got []string
	for _, l := range strings.Split(disp.String(), "\n") {
		if f := strings.Split(l, "\t"); len(f) == 6 && f[0] == "b/b.go" {
			got = append(got, f[2]+" "+f[3]+" "+f[5])
		}
	}
	if strings.Join(sorted(got), "|") != "a/a.go Token 12" {
		t.Fatalf("got %q", sorted(got))
	}
}

func sorted(v []string) []string {
	sort.Strings(v)
	return v
}

// 같은 파일 안 부름은 -local 을 줄 때만 낸다. 받는 쪽 변수의 타입으로 메서드를 가르고, 부르지 않고 건네기만 한 함수와 필드는 내지 않는다.
func TestLocalFlagAddsSameFileCallsOnly(t *testing.T) {
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "go.mod"), []byte("module ex.com/m\n\ngo 1.22\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "a.go"), []byte(`package m

type A struct{ n int }

type B struct{}

func (a *A) run() {}

func (b *B) run() {}

func help() {}

func pick() (*A, error) { return &A{n: 1}, nil }

func F() {
	x, _ := pick()
	x.run()
	x.n = 2
	g := help
	g()
}
`), 0o644); err != nil {
		t.Fatal(err)
	}
	t.Chdir(dir)
	*ext = "fake"
	setup()
	t.Cleanup(func() { *sameFile = false })
	for _, c := range []struct {
		on   bool
		want []string
	}{{false, nil}, {true, []string{"a.go\t16\ta.go\tpick\tcall\t13", "a.go\t17\ta.go\trun\tcall\t7"}}} {
		*sameFile = c.on
		var out bytes.Buffer
		w := bufio.NewWriter(&out)
		compute(w, nil, nil)
		w.Flush()
		var got []string
		for _, l := range strings.Split(out.String(), "\n") {
			if strings.HasPrefix(l, "a.go\t") {
				got = append(got, l)
			}
		}
		if strings.Join(sorted(got), "|") != strings.Join(c.want, "|") {
			t.Fatalf("local=%v got %q want %q", c.on, sorted(got), c.want)
		}
	}
}

// 아주 큰 파일(빈 자리가 많으면 git 에 몇 KB 로 들어간다)과 끝없는 장치는 읽지 않고, 나머지 파일의 답은 그대로 나온다.
func TestHugeFilesAreLeftOut(t *testing.T) {
	dir := t.TempDir()
	for name, text := range map[string]string{
		"go.mod": "module ex.com/m\n\ngo 1.22\n",
		"a.go":   "package m\n\nfunc help() {}\n",
		"b.go":   "package m\n\nfunc F() { help() }\n",
		"big.go": "package m\n\nfunc G() { help() }\n",
	} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	t.Chdir(dir)
	*ext = "fake"
	setup()
	from := func() []string {
		var out bytes.Buffer
		w := bufio.NewWriter(&out)
		compute(w, nil, nil)
		w.Flush()
		seen := map[string]bool{}
		for _, l := range strings.Split(out.String(), "\n") {
			if f, _, ok := strings.Cut(l, "\t"); ok {
				seen[f] = true
			}
		}
		var got []string
		for f := range seen {
			got = append(got, f)
		}
		return sorted(got)
	}
	if got := strings.Join(from(), " "); got != "b.go big.go" {
		t.Fatalf("got %q", got)
	}
	clear(parsed)
	if err := os.Truncate(filepath.Join(dir, "big.go"), maxFile+1); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("/dev/zero", filepath.Join(dir, "zero.go")); err != nil {
		t.Fatal(err)
	}
	if got := strings.Join(from(), " "); got != "b.go" {
		t.Fatalf("got %q", got)
	}
}

// 함수를 담은 꾸러미 변수는 같은 파일 안에서 부른 것(call)도 값으로 건넨 것(funcval)도 낸다 — 타입을 모르는 감싸개(바깥 꾸러미)로 만든 것도.
// 함수가 아닌 변수는 내지 않고, 그 이름을 가린 매개변수의 부름은 away 다.
func TestLocalFlagFollowsFunctionsKeptInPackageVars(t *testing.T) {
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "go.mod"), []byte("module ex.com/m\n\ngo 1.22\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "a.go"), []byte(`package m

import "ex.org/mw"

var get = wrap(func(n int) {})

var far = mw.Chain(func(n int) {})

var limit = 3

func wrap(f func(int)) func(int) { return f }

func take(v any) {}

func F(get func(int)) { get(limit) }

func G() {
	get(1)
	take(get)
	take(far)
	take(limit)
}
`), 0o644); err != nil {
		t.Fatal(err)
	}
	t.Chdir(dir)
	*ext = "fake"
	setup()
	*sameFile = true
	t.Cleanup(func() { *sameFile = false })
	var out bytes.Buffer
	w := bufio.NewWriter(&out)
	compute(w, nil, nil)
	w.Flush()
	var got []string
	for _, l := range strings.Split(out.String(), "\n") {
		if c := strings.Split(l, "\t"); len(c) == 6 && (c[3] == "get" || c[3] == "far" || c[3] == "limit") {
			got = append(got, l)
		}
	}
	want := []string{"a.go\t15\ta.go\tget\taway\t", "a.go\t18\ta.go\tget\tcall\t5", "a.go\t19\ta.go\tget\tfuncval\t5", "a.go\t20\ta.go\tfar\tfuncval\t7"}
	if strings.Join(sorted(got), "|") != strings.Join(want, "|") {
		t.Fatalf("got %q want %q", sorted(got), want)
	}
}

// 이름은 이 파일의 함수와 같지만 그리로 가지 않는 부름은 away, 타입을 못 푼 부름은 아무 줄도 없다. 한 꾸러미의 두 파일이 같은 함수를 선언하면 저마다 제 파일의 것
func TestLocalFlagSaysWhichCallsGoElsewhere(t *testing.T) {
	dir := t.TempDir()
	for name, text := range map[string]string{
		"go.mod": "module ex.com/m\n\ngo 1.22\n",
		"a.go": `package m

type T struct{}

func (t *T) step() {}

func limit() int { return 3 }

func apply(limit func() int) int { return limit() }

func again(t *T, u *Gone) { t.step(); u.step() }

type N int

func turn(n int) N { return N(n) }
`,
		"b.go": `package m

type T struct{}

func (t *T) step() {}

func limit() int { return 4 }

func more(t *T) { t.step(); limit() }
`,
		"c.go": `package m

func broken() int { return limit() }

func half() { broken(); var a []int = [1, 2] }

func lost() { broken() }
`,
	} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	t.Chdir(dir)
	*ext = "fake"
	setup()
	*sameFile = true
	t.Cleanup(func() { *sameFile = false })
	var out bytes.Buffer
	w := bufio.NewWriter(&out)
	compute(w, nil, nil)
	w.Flush()
	var got []string
	for _, l := range strings.Split(out.String(), "\n") {
		if c := strings.Split(l, "\t"); len(c) == 6 && (c[4] == "call" || c[4] == "away") {
			got = append(got, l)
		}
	}
	want := []string{
		"a.go\t11\ta.go\tstep\tcall\t5", "a.go\t15\ta.go\tN\taway\t", "a.go\t9\ta.go\tlimit\taway\t",
		"b.go\t9\tb.go\tlimit\tcall\t7", "b.go\t9\tb.go\tstep\tcall\t5",
		"c.go\t3\ta.go\tlimit\tcall\t7", "c.go\t5\tc.go\tbroken\tcall\t3",
	}
	if strings.Join(sorted(got), "|") != strings.Join(want, "|") {
		t.Fatalf("got %q want %q", sorted(got), want)
	}
}

// 표준 꾸러미 이름처럼 보이는 가져오기(첫 토막에 점이 없다)로 GOROOT/src 밖의 폴더를 읽게 할 수 없다. 표준 타입 캐시는 모든 프로젝트가 함께 쓰므로
// 거기에도 남지 않고, 같은 파일을 만들고 있는 다른 프로세스의 임시 파일도 건드리지 않는다. 옛 방식(within 없음)은 그대로다.
func TestStdImportStaysInGoroot(t *testing.T) {
	dir := t.TempDir()
	for name, text := range map[string]string{
		"go/src/good/sub/g.go": "package sub\n\ntype T struct{}\n",
		"private/p.go":         "package private\n\ntype Secret struct{}\n",
		"cache/good%sub.x.tmp": "딴 프로세스가 쓰는 중",
	} {
		p := filepath.Join(dir, name)
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	oldRoot, oldCache, oldWithin := goroot, *cacheDir, *within
	t.Cleanup(func() { goroot, *cacheDir, *within = oldRoot, oldCache, oldWithin; clear(stdPkgs) })
	goroot, *cacheDir, *within = filepath.Join(dir, "go"), filepath.Join(dir, "cache"), filepath.Join(dir, "proj")
	clear(stdPkgs)
	for _, p := range []string{"a/../../../private", "good/../good/sub", "good/sub/", "good//sub", "./good/sub", "/good/sub", "good%sub", `good\sub`, "good/sub\x00", "", ".", ".."} {
		if stdImport(p) != nil {
			t.Errorf("%q 를 읽었다", p)
		}
	}
	if tp := stdImport("good/sub"); tp == nil || tp.Scope().Lookup("T") == nil {
		t.Fatal("표준 꾸러미를 못 읽었다")
	}
	var have []string
	ents, _ := os.ReadDir(*cacheDir)
	for _, e := range ents {
		have = append(have, e.Name())
	}
	if got := strings.Join(have, " "); got != "good%sub.x good%sub.x.tmp" {
		t.Errorf("캐시 폴더: %q", got)
	}
	if b, _ := os.ReadFile(filepath.Join(*cacheDir, "good%sub.x.tmp")); string(b) != "딴 프로세스가 쓰는 중" {
		t.Errorf("남의 임시 파일이 바뀌었다: %q", b)
	}
	*within = ""
	clear(stdPkgs)
	if stdImport("a/../../../private") == nil {
		t.Error("옛 방식은 그대로여야 한다")
	}
}
