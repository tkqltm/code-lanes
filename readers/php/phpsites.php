<?php
// PHP 쓰임 표 읽개 — 읽는 저장소의 코드를 실행하지 않고 nikic/php-parser 로 읽기만 해서 쓰임 표(TSV)를 낸다.
// 쓰는 법: php -d short_open_tag=1 -d memory_limit=3G phpsites.php <사이트 뿌리> <쓰임 tsv> [--files <목록 파일>]
//   목록 파일 = 뿌리 기준 경로 한 줄에 하나(.php 만 씀). 없으면 뿌리를 훑는다(vendor · node_modules · 숨은 폴더 빼고).
// 표 한 줄 = 쓴 파일 \t 줄 \t 정의 파일 \t 이름 \t 종류 [\t 정의 줄] — code-lanesd 의 refgraph::sites 가 읽는다.
//   call   = 함수 부름(전역 이름 · 정의 하나, 여럿이면 include 로 닿는 것 하나) · new · 정적 부름 · $this->m() (클래스 · 부모 사슬)
//   import = include · require(경로 식을 풀어 파일 하나)
//   infer-call · infer-include = 이름만 맞춘 추정 — 표에 남기되 지도에는 그리지 않는다.
// 알림은 stderr 에 "알림: " 으로 시작하는 줄, 요약은 "PHP: " 줄.
// 정규식 안의 NUL 은 작은따옴표 글의 `\0` 으로 적는다 — 8.1 은 패턴에 든 진짜 NUL 글자를 거절한다(8.2 부터 받는다).
declare(strict_types=1);
$t0 = microtime(true);
$args = array_slice($argv, 1);
$listFile = null;
if (($i = array_search('--files', $args, true)) !== false) { $listFile = $args[$i + 1] ?? null; array_splice($args, $i, 2); }
if (count($args) !== 2) { fwrite(STDERR, "쓰는 법: php -d short_open_tag=1 phpsites.php <사이트 뿌리> <쓰임 tsv> [--files <목록 파일>]\n"); exit(2); }
[$root, $outPath] = $args;
$autoload = __DIR__ . '/vendor/autoload.php';
if (!is_file($autoload)) { fwrite(STDERR, "알림: PHP 읽개가 쓸 nikic/php-parser 가 없다 — 받는 법: `cd " . __DIR__ . " && composer install`\n"); exit(3); }
require $autoload;
use PhpParser\{Node, NodeTraverser, NodeVisitorAbstract, ParserFactory, ErrorHandler};
use PhpParser\NodeVisitor\NameResolver;

$root = rtrim((string)realpath($root), '/');
// 새 방식(CODE_LANES_WITHIN = 프로젝트 뿌리)이면 그 밖을 가리키는 링크는 프로젝트 파일이 아니다. 없으면(옛 방식) 예전처럼 따라가 읽는다
$within = (string)getenv('CODE_LANES_WITHIN') === '' ? null : rtrim((string)realpath((string)getenv('CODE_LANES_WITHIN')), '/');
$ours = fn(string $rel): bool => $within === null || str_starts_with((string)realpath("$root/$rel"), "$within/");
$files = [];
if ($listFile !== null) {
    foreach (file($listFile, FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES) ?: [] as $rel) if (preg_match('/\.php$/i', $rel) && is_file("$root/$rel") && $ours($rel)) $files[] = $rel;
} else {
    $dirs = new RecursiveCallbackFilterIterator(new RecursiveDirectoryIterator($root, FilesystemIterator::SKIP_DOTS),
        fn($f) => !($f->isDir() && (str_starts_with($f->getFilename(), '.') || in_array($f->getFilename(), ['vendor', 'node_modules'], true))));
    foreach (new RecursiveIteratorIterator($dirs) as $f) {
        $rel = substr($f->getPathname(), strlen($root) + 1);
        if (preg_match('/\.php$/i', $rel) && $ours($rel)) $files[] = $rel;
    }
}
sort($files);
$parser = (new ParserFactory)->create(ParserFactory::PREFER_PHP7);
$asts = []; $parseErr = [];
foreach ($files as $rel) {
    $eh = new ErrorHandler\Collecting();
    $ast = $parser->parse((string)file_get_contents("$root/$rel"), $eh);
    if ($eh->hasErrors()) $parseErr[$rel] = $eh->getErrors()[0]->getMessage();
    if ($ast === null) continue;
    $tr = new NodeTraverser(); $tr->addVisitor(new NameResolver(null, ['preserveOriginalNames' => true]));
    $asts[$rel] = $tr->traverse($ast);
}

// 1. 정의 모으기 — 함수 · 클래스(메서드 · 부모) · define 상수
$funcs = []; $classes = []; $consts = []; $defs = []; $condFunc = [];
// 변수 include 풀기에 쓰는 것: 파일 맨 위(함수 밖) 대입 · 함수의 매개변수 · 지역 대입 · 반환식
$gassign = [];  // 변수 이름 → [[식, 파일], …]
$fnBody = [];   // 함수 정의 id → ['params' => [[이름, 기본값 식|null], …], 'locals' => [이름 => [식, …]], 'returns' => [식, …], 'rel' => 파일]
function ps_defId(string $p, string $n, int $l): string { return "$p#$n#$l"; }
class Collect extends NodeVisitorAbstract {
    public ?string $cls = null;
    public int $cond = 0;  // if 안 · 함수 안에서 정의하면 조건부(function_exists 막이 등)
    public array $scope = [];  // 함수 id(전역 함수) · null(메서드 · 익명 함수) 쌓임 — 비면 파일 맨 위
    function __construct(public string $rel) {}
    function enterNode(Node $n) {
        global $funcs, $classes, $consts, $defs, $condFunc, $gassign, $fnBody;
        if ($n instanceof Node\Expr\Assign && $n->var instanceof Node\Expr\Variable && is_string($n->var->name)) {
            if (!$this->scope) $gassign[$n->var->name][] = [$n->expr, $this->rel];
            elseif (($f = end($this->scope)) !== null) $fnBody[$f]['locals'][$n->var->name][] = $n->expr;
        } elseif ($n instanceof Node\Stmt\Return_ && $n->expr && $this->scope && ($f = end($this->scope)) !== null) {
            $fnBody[$f]['returns'][] = $n->expr;
        }
        if ($n instanceof Node\Stmt\ClassMethod || $n instanceof Node\Expr\Closure || $n instanceof Node\Expr\ArrowFunction) $this->scope[] = null;
        if ($n instanceof Node\Stmt\If_) $this->cond++;
        if ($n instanceof Node\Stmt\Function_) {
            $name = strtolower($n->namespacedName ? $n->namespacedName->toString() : $n->name->toString());
            $id = ps_defId($this->rel, $n->name->toString(), $n->getStartLine());
            $funcs[$name][] = $id; $defs[$id] = [$this->rel, $n->name->toString(), $n->getStartLine()];
            $condFunc[$id] = $this->cond > 0;
            $fnBody[$id] = ['params' => array_map(fn($p) => [$p->var instanceof Node\Expr\Variable && is_string($p->var->name) ? $p->var->name : '', $p->default], $n->params), 'locals' => [], 'returns' => [], 'rel' => $this->rel];
            $this->scope[] = $id;
            $this->cond++;
        } elseif ($n instanceof Node\Stmt\ClassLike && $n->name !== null) {
            $name = strtolower($n->namespacedName ? $n->namespacedName->toString() : $n->name->toString());
            $this->cls = $name;
            $id = ps_defId($this->rel, $n->name->toString(), $n->getStartLine());
            $parent = ($n instanceof Node\Stmt\Class_ && $n->extends) ? strtolower($n->extends->toString()) : null;
            $classes[$name][] = ['id' => $id, 'parent' => $parent, 'methods' => [], 'file' => $this->rel];
            $defs[$id] = [$this->rel, $n->name->toString(), $n->getStartLine()];
        } elseif ($n instanceof Node\Stmt\ClassMethod && $this->cls !== null) {
            $k = count($classes[$this->cls]) - 1;
            $id = ps_defId($this->rel, $n->name->toString(), $n->getStartLine());
            $classes[$this->cls][$k]['methods'][strtolower($n->name->toString())] = $id;
            $defs[$id] = [$this->rel, $n->name->toString(), $n->getStartLine()];
        } elseif ($n instanceof Node\Expr\FuncCall && $n->name instanceof Node\Name && strtolower($n->name->toString()) === 'define'
            && isset($n->args[0], $n->args[1]) && $n->args[0]->value instanceof Node\Scalar\String_) {
            $consts[$n->args[0]->value->value][] = [$n->args[1]->value, $this->rel];
        }
    }
    function leaveNode(Node $n) {
        if ($n instanceof Node\Stmt\ClassLike) $this->cls = null;
        if ($n instanceof Node\Stmt\If_ || $n instanceof Node\Stmt\Function_) $this->cond--;
        if ($n instanceof Node\Stmt\Function_ || $n instanceof Node\Stmt\ClassMethod || $n instanceof Node\Expr\Closure || $n instanceof Node\Expr\ArrowFunction) array_pop($this->scope);
    }
}
foreach ($asts as $rel => $ast) { $t = new NodeTraverser(); $t->addVisitor(new Collect($rel)); $t->traverse($ast); }

// 2. 경로 식 풀기 — 문자열 · 이어 붙이기 · 상수 · __DIR__ · dirname(__FILE__). 모르는 것은 \0(자리 표시).
//    상수 정의가 여럿이면 값마다 따로(갈래 목록, 16개까지) — 하나로 뭉치면 엉뚱한 파일에 맞는다.
function ps_evalPath(Node $e, string $rel, int $depth = 0): array {
    global $consts;
    if ($depth > 12) return ["\0"];
    if ($e instanceof Node\Scalar\String_) return [$e->value];
    if ($e instanceof Node\Scalar\Encapsed) { $s = ''; foreach ($e->parts as $p) $s .= $p instanceof Node\Scalar\EncapsedStringPart ? $p->value : "\0"; return [$s]; }
    if ($e instanceof Node\Expr\BinaryOp\Concat) {
        $out = [];
        foreach (ps_evalPath($e->left, $rel, $depth + 1) as $a) foreach (ps_evalPath($e->right, $rel, $depth + 1) as $b) $out[$a . $b] = 1;
        return array_slice(array_keys($out), 0, 16);
    }
    // 웹 문서 뿌리 = 사이트 뿌리로 본다(가정: 사이트가 웹 뿌리에 올려져 있음)
    if ($e instanceof Node\Expr\Variable && $e->name === 'DOCUMENT_ROOT') return [''];
    if ($e instanceof Node\Expr\ArrayDimFetch && $e->var instanceof Node\Expr\Variable && in_array($e->var->name, ['_SERVER', 'HTTP_SERVER_VARS'], true)
        && $e->dim instanceof Node\Scalar\String_ && $e->dim->value === 'DOCUMENT_ROOT') return [''];
    if ($e instanceof Node\Scalar\MagicConst\Dir) return ['/' . (dirname($rel) === '.' ? '' : dirname($rel))];
    if ($e instanceof Node\Scalar\MagicConst\File) return ['/' . $rel];
    if ($e instanceof Node\Expr\FuncCall && $e->name instanceof Node\Name && strtolower($e->name->toString()) === 'dirname' && isset($e->args[0])) {
        return array_values(array_unique(array_map(fn($in) => str_contains($in, "\0") ? "\0" : dirname($in), ps_evalPath($e->args[0]->value, $rel, $depth + 1))));
    }
    if ($e instanceof Node\Expr\ConstFetch) {
        $out = [];
        foreach ($consts[$e->name->toString()] ?? [] as $v) foreach (ps_evalPath($v[0], $v[1], $depth + 1) as $x) $out[$x] = 1;
        return $out ? array_slice(array_keys($out), 0, 16) : ["\0"];
    }
    return ["\0"];
}
$fileSet = array_flip($files);
function ps_resolveInclude(string $pat, string $rel): array {
    global $files, $fileSet;
    $pat = preg_replace('/\0+/', "\0", $pat);
    if ($pat === "\0" || $pat === '') return [];
    if (!str_contains($pat, "\0")) {  // 다 풀림: '/' 로 시작하면(__DIR__ · __FILE__ 에서 옴) 뿌리 기준, 아니면 부르는 파일 폴더 먼저(PHP 는 ./ · 상대 경로를 실행 폴더에서 찾는다) 그다음 뿌리
        $here = (dirname($rel) === '.' ? '' : dirname($rel) . '/') . $pat;
        foreach (str_starts_with($pat, '/') ? [$pat] : [$here, $pat] as $c) {
            $c = ps_normPath($c); if (isset($fileSet[$c])) return [$c];
        }
        return [];
    }
    // 모르는 자리가 있으면 알려진 조각을 차례로 맞춘다(끝은 반드시 맞아야 함)
    $parts = explode("\0", $pat); $last = array_pop($parts);
    if (strlen(trim($last, '/.')) < 3) return [];
    $re = '#' . implode('.*', array_map(fn($p) => preg_quote(ltrim($p, '/'), '#'), $parts)) . '.*' . preg_quote(ltrim($last, '/'), '#') . '$#';
    $re = str_replace('#.*', '#^(?:.*/)?', $re);
    return array_values(array_filter($files, fn($f) => preg_match($re, $f)));
}
function ps_normPath(string $p): string { $o = []; foreach (explode('/', $p) as $s) { if ($s === '' || $s === '.') continue; if ($s === '..') array_pop($o); else $o[] = $s; } return implode('/', $o); }

// 3. 부름 · include 모으기
$rows = []; $inc = []; $stat = array_fill_keys(['함수 부름(우리 정의)', '함수 정의 하나', '함수 여럿→include 로 하나', '함수 여럿→무조건 정의 하나', '함수 여럿 못 가림', 'PHP 내장 함수', '모르는 함수', 'new/정적/this 풂', 'new/정적/this 못 풂', '$obj->m() 이름 하나(추정, 안 그림)', '$obj->m() 못 풂', 'include 하나', 'include 파일 이름만 맞음(추정, 안 그림)', 'include 여럿', 'include 못 풂', 'include 폴더 통째(닿음만, 안 그림)'], 0);
$pending = [];  // 여럿 정의 함수 — include 사슬이 다 모인 뒤 가린다
// 정의로 가는 줄(함수 · 메서드 · 클래스)
function ps_call(string $from, string $id, int $line, string $kind = 'call') {
    global $rows, $defs; [$f, $name, $l] = $defs[$id];
    $rows[] = [$from, $line, $f, $name, $kind, $l];
}
// 파일로 가는 줄(include)
function ps_inc(string $from, string $to, int $line, string $kind = 'import') {
    global $rows; $rows[] = [$from, $line, $to, basename($to), $kind];
}
function ps_methodOf(string $cls, string $m, int $hop = 0): ?string {
    global $classes;
    if ($hop > 10 || count($classes[$cls] ?? []) !== 1) return null;
    $c = $classes[$cls][0];
    return $c['methods'][$m] ?? ($c['parent'] ? ps_methodOf($c['parent'], $m, $hop + 1) : null);
}
$methodNames = [];
foreach ($classes as $cl) foreach ($cl as $c) foreach ($c['methods'] as $m => $id) $methodNames[$m][] = $id;
class Calls extends NodeVisitorAbstract {
    public array $clsStack = [];
    function __construct(public string $rel) {}
    function enterNode(Node $n) {
        global $funcs, $classes, $stat, $pending, $inc, $methodNames;
        $line = $n->getStartLine();
        if ($n instanceof Node\Stmt\ClassLike) $this->clsStack[] = $n->name ? strtolower($n->namespacedName->toString()) : null;
        if ($n instanceof Node\Expr\FuncCall && $n->name instanceof Node\Name) {
            $name = strtolower($n->name->toString());
            $short = strtolower($n->name->getLast());
            $cands = $funcs[$name] ?? $funcs[$short] ?? [];
            if ($cands) {
                $stat['함수 부름(우리 정의)']++;
                if (count($cands) === 1) { $stat['함수 정의 하나']++; ps_call($this->rel, $cands[0], $line); }
                else $pending[] = [$this->rel, $cands, $line];
            } elseif (function_exists($short)) $stat['PHP 내장 함수']++;  // 이 PHP 실행기 자체의 함수 목록(읽는 저장소의 코드 아님)
            else $stat['모르는 함수']++;
        } elseif (($n instanceof Node\Expr\New_ || $n instanceof Node\Expr\StaticCall) && $n->class instanceof Node\Name) {
            $cn = strtolower($n->class->toString());
            if (in_array($cn, ['self', 'static'])) $cn = end($this->clsStack) ?: '';
            elseif ($cn === 'parent') { $cur = end($this->clsStack); $cn = ($cur && count($classes[$cur] ?? []) === 1) ? (string)$classes[$cur][0]['parent'] : ''; }
            if (!isset($classes[$cn])) return;
            $target = $n instanceof Node\Expr\New_ ? (count($classes[$cn]) === 1 ? (ps_methodOf($cn, '__construct') ?? $classes[$cn][0]['id']) : null)
                : ($n->name instanceof Node\Identifier ? ps_methodOf($cn, strtolower($n->name->toString())) : null);
            if ($target) { $stat['new/정적/this 풂']++; ps_call($this->rel, $target, $line); } else $stat['new/정적/this 못 풂']++;
        } elseif (($n instanceof Node\Expr\MethodCall || $n instanceof Node\Expr\NullsafeMethodCall) && $n->name instanceof Node\Identifier) {
            $m = strtolower($n->name->toString());
            if ($n->var instanceof Node\Expr\Variable && $n->var->name === 'this' && ($cur = end($this->clsStack))) {
                $t = ps_methodOf($cur, $m);
                if ($t) { $stat['new/정적/this 풂']++; ps_call($this->rel, $t, $line); return; }
            }
            if (!isset($methodNames[$m])) return;  // 우리 코드에 없는 메서드(바깥 꾸러미 · 내장 클래스)
            if (count($methodNames[$m]) === 1) { $stat['$obj->m() 이름 하나(추정, 안 그림)']++; ps_call($this->rel, $methodNames[$m][0], $line, 'infer-call'); }
            else $stat['$obj->m() 못 풂']++;
        } elseif ($n instanceof Node\Expr\Include_) {
            $got = []; $nameOnly = true;
            foreach (ps_evalPath($n->expr, $this->rel) as $alt) {
                // 폴더를 하나도 모르고 파일 이름만 아는 갈래('\0/x.php')는 추정 — 같은 이름 파일이 하나뿐이어도 그 파일이라는 보장이 없다
                if (!preg_match('#^\0+/?[^/\0]+$#', preg_replace('/\0+/', "\0", $alt))) $nameOnly = false;
                foreach (ps_resolveInclude($alt, $this->rel) as $x) $got[$x] = 1;
            }
            $got = array_keys($got);
            if (!$got) {  // '알려진 폴더/모르는 이름' 꼴(그누보드 extend/ 를 readdir 로 훑어 include 등): 그 폴더 .php 모두에 닿을 수 있음 — 같은 이름 함수 가리기에만, 선은 안 그림
                $dirs = [];
                foreach (ps_evalPath($n->expr, $this->rel) as $alt) {
                    $alt = preg_replace('/\0+/', "\0", $alt);
                    if (!preg_match('#^([^\0]*)/\0$#', $alt, $m) || trim($m[1], '/.') === '') continue;
                    $here = (dirname($this->rel) === '.' ? '' : dirname($this->rel) . '/') . $m[1];
                    foreach (str_starts_with($m[1], '/') ? [$m[1]] : [$here, $m[1]] as $c) { $dirs[ps_normPath($c)] = 1; }
                }
                $inDir = [];
                foreach ($GLOBALS['files'] as $f) if (isset($dirs[dirname($f)])) $inDir[] = $f;
                if ($inDir) { $stat['include 폴더 통째(닿음만, 안 그림)']++; foreach ($inDir as $f) $inc[$this->rel][] = $f; return; }
            }
            if ((count($got) !== 1 || $nameOnly) && ps_hasVar($n->expr)) {  // 실행 때 정해지는 경로 — include 사슬이 다 모인 뒤(4b) 변수가 정해지는 곳을 따라가 본다
                $GLOBALS['varInc'][] = [$this->rel, $line, $n->expr, count($got) === 1 ? $got[0] : null, count($got)];
                return;
            }
            if (count($got) === 1 && $nameOnly) { $stat['include 파일 이름만 맞음(추정, 안 그림)']++; ps_inc($this->rel, $got[0], $line, 'infer-include'); }
            elseif (count($got) === 1) { $stat['include 하나']++; $inc[$this->rel][] = $got[0]; ps_inc($this->rel, $got[0], $line); }
            elseif ($got) $stat['include 여럿']++;
            else $stat['include 못 풂']++;
        }
    }
    function leaveNode(Node $n) { if ($n instanceof Node\Stmt\ClassLike) array_pop($this->clsStack); }
}
foreach ($asts as $rel => $ast) { $t = new NodeTraverser(); $t->addVisitor(new Calls($rel)); $t->traverse($ast); }

// 4. 같은 이름 함수가 여럿이면: 부르는 파일에서 include 로 닿는 파일(앞으로) 또는 그 파일을 include 하는 파일(뒤로 — 페이지가 먼저 공통을 부른 뒤 스킨을 부르는 꼴)에 든 정의가 하나일 때만
$back = []; foreach ($inc as $a => $bs) foreach ($bs as $b) $back[$b][] = $a;
function ps_reach(string $f, array $g): array { $seen = [$f => 1]; $q = [$f]; while ($q) { $x = array_pop($q); foreach ($g[$x] ?? [] as $y) if (!isset($seen[$y])) { $seen[$y] = 1; $q[] = $y; } } return $seen; }
$cacheF = []; $cacheB = [];
foreach ($pending as [$rel, $cands, $line]) {
    $cacheF[$rel] ??= ps_reach($rel, $inc);
    $in = array_values(array_filter($cands, fn($id) => isset($cacheF[$rel][$defs[$id][0]])));
    if (count($in) !== 1) {  // 이 파일을 include 하는 쪽이 앞서 include 한 것까지
        $cacheB[$rel] ??= ps_reach($rel, $back);
        $all = []; foreach (array_keys($cacheB[$rel]) as $up) { $cacheF[$up] ??= ps_reach($up, $inc); $all += $cacheF[$up]; }
        $in = array_values(array_filter($cands, fn($id) => isset($all[$defs[$id][0]])));
    }
    if (count($in) > 1) {  // 닿는 정의가 여럿이면: 조건 없이 정의한 것이 하나뿐일 때 그것(조건부가 먼저 실리면 뒤의 무조건 정의가 '다시 선언' 오류로 죽으므로)
        $hard = array_values(array_filter($in, fn($id) => !$condFunc[$id]));
        if (count($hard) === 1) { $stat['함수 여럿→무조건 정의 하나']++; ps_call($rel, $hard[0], $line); continue; }
    }
    if (count($in) === 1) { $stat['함수 여럿→include 로 하나']++; ps_call($rel, $in[0], $line); } else $stat['함수 여럿 못 가림']++;
}

// 4b. 실행 때 정해지는 include 경로($board_skin_path.'/list.skin.php' 꼴).
//     변수가 정해지는 곳 = 이 파일과 include 사슬로 함께 실리는 파일의 맨 위 대입. 함수 부름은 반환식에 인자를 넣어 푼다. 모르는 자리는 \0.
//     고정된 폴더를 하나 이상 얻은 꼴만 받는다(파일 이름만 맞추기는 추정 — 안 그림). 후보 = 그 꼴에 맞는 파일 모두, 실행 때 그 가운데 하나라 include-any 로 적는다.
function ps_hasVar(Node $e): bool {
    global $funcs;
    return (new PhpParser\NodeFinder)->findFirst($e, fn($x) => ($x instanceof Node\Expr\Variable && is_string($x->name) && !in_array($x->name, ['DOCUMENT_ROOT', '_SERVER', 'HTTP_SERVER_VARS'], true))
        || ($x instanceof Node\Expr\FuncCall && $x->name instanceof Node\Name && isset($funcs[strtolower($x->name->toString())]))) !== null;
}
const PS_ALTS = 64;  // 한 식의 갈래 수 상한(상수 정의 여럿 × 테마 · 모바일 갈래)
function ps_union(array $lists): array { $o = []; foreach ($lists as $l) foreach ($l as $x) $o[$x] = 1; return array_slice(array_map('strval', array_keys($o)), 0, PS_ALTS); }
function ps_cat(array $as, array $bs): array { $o = []; foreach ($as as $a) foreach ($bs as $b) $o[$a . $b] = 1; return array_slice(array_map('strval', array_keys($o)), 0, PS_ALTS); }
// ctx = ['rel' => 식이 적힌 파일, 'R' => 대입을 볼 파일 집합, 'env' => null(맨 위) | ['fid' => 함수 id, 'vals' => [매개변수 => 값들]], 'seen' => 되부름 막이]
function ps_eval2(Node $e, array $ctx, int $depth = 0): array {
    global $consts, $gassign, $fnBody, $funcs;
    if ($depth > 24) return ["\0"];
    $d = $depth + 1;
    if ($e instanceof Node\Scalar\String_) return [$e->value];
    if ($e instanceof Node\Scalar\LNumber) return [(string)$e->value];
    if ($e instanceof Node\Scalar\Encapsed) {
        $out = [''];
        foreach ($e->parts as $p) $out = ps_cat($out, $p instanceof Node\Scalar\EncapsedStringPart ? [$p->value] : ps_eval2($p, $ctx, $d));
        return $out;
    }
    if ($e instanceof Node\Expr\BinaryOp\Concat) return ps_cat(ps_eval2($e->left, $ctx, $d), ps_eval2($e->right, $ctx, $d));
    if ($e instanceof Node\Expr\Ternary) return ps_union([ps_eval2($e->if ?? $e->cond, $ctx, $d), ps_eval2($e->else, $ctx, $d)]);
    if ($e instanceof Node\Expr\ErrorSuppress) return ps_eval2($e->expr, $ctx, $d);
    if ($e instanceof Node\Expr\Variable && $e->name === 'DOCUMENT_ROOT') return [''];
    if ($e instanceof Node\Expr\ArrayDimFetch && $e->var instanceof Node\Expr\Variable && in_array($e->var->name, ['_SERVER', 'HTTP_SERVER_VARS'], true)
        && $e->dim instanceof Node\Scalar\String_ && $e->dim->value === 'DOCUMENT_ROOT') return [''];
    if ($e instanceof Node\Scalar\MagicConst\Dir) return ['/' . (dirname($ctx['rel']) === '.' ? '' : dirname($ctx['rel']))];
    if ($e instanceof Node\Scalar\MagicConst\File) return ['/' . $ctx['rel']];
    if ($e instanceof Node\Expr\ConstFetch) {
        $defs = $consts[$e->name->toString()] ?? [];
        return $defs ? ps_union(array_map(fn($v) => ps_eval2($v[0], ['rel' => $v[1], 'R' => $ctx['R'], 'Rkey' => $ctx['Rkey'] ?? '', 'env' => null, 'seen' => $ctx['seen']], $d), $defs)) : ["\0"];
    }
    if ($e instanceof Node\Expr\Variable && is_string($e->name)) {
        $v = $e->name;
        if ($ctx['env'] !== null) {  // 함수 안: 매개변수, 그다음 지역 대입
            if (isset($ctx['env']['vals'][$v])) return $ctx['env']['vals'][$v];
            $key = $ctx['env']['fid'] . '$' . $v; $locals = $GLOBALS['fnBody'][$ctx['env']['fid']]['locals'][$v] ?? [];
            if (!$locals || isset($ctx['seen'][$key])) return ["\0"];
            $c2 = $ctx; $c2['seen'][$key] = 1;
            return ps_union(array_map(fn($x) => ps_eval2($x, $c2, $d), $locals));
        }
        $key = 'g$' . $v;
        if (isset($ctx['seen'][$key])) return ["\0"];
        static $gmemo = [];  // 같은 파일 집합(Rkey)에서 같은 전역 변수는 한 번만 푼다
        $mk = $key . '|' . ($ctx['Rkey'] ?? '');
        if (isset($gmemo[$mk])) return $gmemo[$mk];
        $uses = array_values(array_filter($gassign[$v] ?? [], fn($a) => isset($ctx['R'][$a[1]])));
        return $gmemo[$mk] = $uses ? ps_union(array_map(fn($a) => ps_eval2($a[0], ['rel' => $a[1], 'R' => $ctx['R'], 'Rkey' => $ctx['Rkey'] ?? '', 'env' => null, 'seen' => $ctx['seen'] + [$key => 1]], $d), $uses)) : ["\0"];
    }
    if ($e instanceof Node\Expr\FuncCall && $e->name instanceof Node\Name) {
        $name = strtolower($e->name->toString());
        if ($name === 'dirname' && isset($e->args[0])) return array_values(array_unique(array_map(fn($in) => str_contains($in, "\0") ? "\0" : dirname($in), ps_eval2($e->args[0]->value, $ctx, $d))));
        $cands = $funcs[$name] ?? $funcs[strtolower($e->name->getLast())] ?? [];
        if (count($cands) !== 1 || !isset($fnBody[$cands[0]]) || isset($ctx['seen']['f' . $cands[0]])) return ["\0"];
        $fb = $fnBody[$cands[0]]; $vals = [];
        foreach ($fb['params'] as $i => [$pn, $def]) {
            $arg = $e->args[$i] ?? null;
            $vals[$pn] = $arg instanceof Node\Arg && !$arg->unpack ? ps_eval2($arg->value, $ctx, $d) : ($def ? ps_eval2($def, ['rel' => $fb['rel'], 'R' => $ctx['R'], 'Rkey' => $ctx['Rkey'] ?? '', 'env' => null, 'seen' => $ctx['seen']], $d) : ["\0"]);
        }
        if (!$fb['returns']) return ["\0"];
        static $fmemo = [];  // 같은 함수 · 같은 인자 값 · 같은 파일 집합이면 한 번만
        $mk = $cands[0] . '|' . md5(serialize($vals)) . '|' . ($ctx['Rkey'] ?? '');
        if (isset($fmemo[$mk])) return $fmemo[$mk];
        $fctx = ['rel' => $fb['rel'], 'R' => $ctx['R'], 'Rkey' => $ctx['Rkey'] ?? '', 'env' => ['fid' => $cands[0], 'vals' => $vals], 'seen' => $ctx['seen'] + ['f' . $cands[0] => 1]];
        return $fmemo[$mk] = ps_union(array_map(fn($r) => ps_eval2($r, $fctx, $d), $fb['returns']));
    }
    return ["\0"];
}
// 경로 꼴(\0 = 모르는 자리)이 고정된 폴더를 하나 이상 가졌고 파일 이름을 다 알면 맞는 파일들, 아니면 null
function ps_matchPattern(string $pat, string $rel): ?array {
    static $memo = [];
    $pat = preg_replace('/\0+/', "\0", $pat);
    $key = $pat . "\n" . (str_starts_with($pat, "\0") || str_starts_with($pat, '/') ? '' : dirname($rel));
    if (!array_key_exists($key, $memo)) $memo[$key] = ps_matchFiles($pat, $rel);
    return $memo[$key] === null ? null : array_values(array_filter($memo[$key], fn($f) => $f !== $rel));
}
function ps_matchFiles(string $pat, string $rel): ?array {
    global $files;
    $cut = strrpos($pat, '/');
    if ($cut === false || str_contains(substr($pat, $cut), "\0") || strlen(substr($pat, $cut + 1)) < 3 || str_contains($pat, '..')) return null;
    $known = array_filter(preg_split('#[/\0]#', substr($pat, 0, $cut)), fn($s) => $s !== '' && $s !== '.');
    if (!$known) return null;
    $pieces = explode("\0", $pat);
    // 맨 앞의 모르는 자리(사이트 뿌리 값 등)만 여러 폴더를 건너고, 가운데 모르는 자리(스킨 이름 등)는 폴더 한 칸 안에서만 맞춘다
    $body = fn(array $ps) => implode('[^/]*', array_map(fn($p) => preg_quote($p, '#'), $ps));
    if ($pieces[0] === '') { array_shift($pieces); $pieces[0] = ltrim($pieces[0], '/'); $res = ['#^(?:.*/)?' . $body($pieces) . '$#']; }
    elseif (str_starts_with($pat, '/')) { $pieces[0] = ltrim($pieces[0], '/'); $res = ['#^' . $body($pieces) . '$#']; }
    else { $here = dirname($rel) === '.' ? '' : dirname($rel) . '/'; $res = ['#^' . preg_quote($here, '#') . $body($pieces) . '$#', '#^' . $body($pieces) . '$#']; }
    $out = [];
    foreach ($files as $f) foreach ($res as $re) if (preg_match($re, $f)) { $out[] = $f; break; }  // 자기 파일은 부르는 쪽(ps_matchPattern)에서 뺀다
    return $out;
}
$varInc = $varInc ?? []; $varStat = ['줄' => count($varInc), '폴더 얻음' => 0, '후보 수' => []]; $dump = getenv('PS_DUMP') ? fopen(getenv('PS_DUMP'), 'w') : null;
// 여러 번 돈다: 앞에서 풀린 '여럿 중 하나' include 를 거꾸로 따라가면, 스킨 파일 안의 include 도 그 스킨을 부른 페이지의 변수를 본다
$anyBack = []; $left = $varInc; $tVar = microtime(true);
for ($round = 0; $round < 4 && $left; $round++) {
    $back2 = $back; foreach ($anyBack as $b => $as) foreach (array_keys($as) as $a) $back2[$b][] = $a;
    $cacheB2 = []; $still = []; $grew = false;
    foreach ($left as $vi) {
        [$rel, $line, $expr] = $vi;
        $cacheF[$rel] ??= ps_reach($rel, $inc); $cacheB2[$rel] ??= ps_reach($rel, $back2);
        $R = $cacheF[$rel]; foreach (array_keys($cacheB2[$rel]) as $up) { $cacheF[$up] ??= ps_reach($up, $inc); $R += $cacheF[$up]; }
        ksort($R);
        $pats = ps_eval2($expr, ['rel' => $rel, 'R' => $R, 'Rkey' => md5(implode("\n", array_keys($R))), 'env' => null, 'seen' => []]);
        $got = []; $ok = false;
        foreach ($pats as $p) { $m = ps_matchPattern($p, $rel); if ($m !== null) { $ok = true; foreach ($m as $f) $got[$f] = 1; } }
        if (!($ok && $got)) { $still[] = $vi; continue; }
        if ($dump) fwrite($dump, json_encode([$rel, $line, array_map(fn($p) => str_replace("\0", '*', $p), $pats), count($got), array_slice(array_keys($got), 0, 6), $round], JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES) . "\n");
        $varStat['폴더 얻음']++; $varStat['후보 수'][] = count($got);
        foreach (array_keys($got) as $f) { ps_inc($rel, $f, $line, 'include-any'); $anyBack[$f][$rel] = 1; }
        $grew = true;
    }
    $left = $still;
    if (!$grew) break;
}
$varStat['초'] = microtime(true) - $tVar;
foreach ($left as [$rel, $line, $expr, $oneByName, $nOld]) {
    if ($dump) fwrite($dump, json_encode([$rel, $line, ['(못 풂)'], 0, []], JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES) . "\n");
    // 못 풀면 앞의 판정 그대로
    if ($oneByName !== null && $nOld === 1) { $stat['include 파일 이름만 맞음(추정, 안 그림)']++; ps_inc($rel, $oneByName, $line, 'infer-include'); }
    elseif ($nOld > 1) $stat['include 여럿']++;
    else $stat['include 못 풂']++;
}

// 5. 쓰임 표 · 알림 · 요약
$out = '';
foreach ($rows as $r) $out .= implode("\t", array_map(fn($x) => str_replace(["\t", "\n"], ' ', (string)$x), $r)) . "\n";
file_put_contents($outPath, $out);
if ($parseErr) {
    $eg = array_slice(array_keys($parseErr), 0, 3);
    fwrite(STDERR, "알림: PHP 로 읽지 못한 파일 " . count($parseErr) . "개는 읽은 데까지만 썼다(예: " . implode(', ', $eg) . ") — PHP 가 아닌 코드(ASP 등)가 .php 이름으로 남았거나 문법 오류\n");
}
if ($varStat['줄']) {
    $c = $varStat['후보 수']; sort($c);
    fwrite(STDERR, sprintf("PHP 변수 include: %d줄 가운데 폴더를 얻어 후보를 찾음 %d줄 · 줄당 후보 가운데값 %s · 최대 %s · %.1f초\n",
        $varStat['줄'], $varStat['폴더 얻음'], $c ? $c[intdiv(count($c), 2)] : '-', $c ? end($c) : '-', $varStat['초']));
}
$calls = $stat['함수 부름(우리 정의)'];
$sure = $stat['함수 정의 하나'] + $stat['함수 여럿→include 로 하나'] + $stat['함수 여럿→무조건 정의 하나'];
fwrite(STDERR, sprintf("PHP: 파일 %d · 함수 부름 %d/%d 확정 · new·정적·this %d · include 하나 %d · 못 푼 include %d · \$obj->m() 못 풂 %d · %.1f초\n",
    count($files), $sure, $calls, $stat['new/정적/this 풂'], $stat['include 하나'], $stat['include 못 풂'] + $stat['include 여럿'], $stat['$obj->m() 이름 하나(추정, 안 그림)'] + $stat['$obj->m() 못 풂'], microtime(true) - $t0));
