// 코드 지도 Java 읽개 — javac 타입 분석(JavacTask parse · enter · analyze)으로 부름 지점 → 정의 파일을 낸다.
// 다른 파일은 이미 컴파일된 class(모듈 target/classes 등) + 의존 jar(classpath 파일)로 본다. 소스 뿌리도 -sourcepath 로 넘겨,
// 소스가 class 보다 새것이면(빌드 뒤 고친 파일 · class 가 없는 파일) javac 가 그 소스를 읽는다(-Xprefer:newer 가 기본) —
// 한 번 돌리는 판과 띄워 둔 판이 같은 규칙(파일 트리만 보고 정함)으로 낡은 class 를 덮는다.
// 쓰는 법: java --add-exports jdk.compiler/com.sun.tools.javac.{api,code,tree}=ALL-UNNAMED(셋 따로) \
//            JavaSites.java <저장소 뿌리> <파일 목록> <classpath 파일> <출력.tsv> <알림.txt> [--live] [--threads N] [--release N]
//   파일 목록: 뿌리 기준 .java 경로 한 줄에 하나. classpath 파일: 경로를 ':' 나 줄바꿈으로 나눈다(상대 경로는 뿌리 기준).
//   출력 한 줄 = 쓴 파일 \t 줄 \t 정의 파일 \t 이름 \t call|recv (code-lanesd refgraph::sites 꼴). 같은 파일 안 부름은 뺀다.
//     call = 메서드 · 생성자 부름(메서드 참조 포함), recv = x.m( 의 맨 이름 x 가 필드일 때 그 필드를 둔 파일.
//   --live: 처음 다 읽어 두 파일을 쓰고 stdout 에 "ready <초>". stdin 한 줄 = "changed\tM:<경로>\tA:<경로>\tD:<경로>…"
//           (M 고침 · A 새 파일 · D 지운 파일) → 두 파일을 다시 쓰고 "done <초> <다시 분석한 파일 수>". 실패하면 "error <까닭>". stdin 이 닫히면 끝.
//   다시 분석: 바뀐 파일은 늘. 그 파일의 바깥 모양(비공개가 아닌 타입 · 메서드 · 필드 선언, 상위 타입)이 바뀌었거나 파일이 새로 생기고 지워졌으면,
//   분석 때 그 파일의 타입을 만난 파일(이름 · 식의 타입 · 그 상위 타입까지)도 — 그 파일들의 모양이 바뀌면 거기서 다시 넓힌다.
//   새 맨 위 타입 이름이 생기면 그 이름을 글자로 쓴 파일도 다시 본다(전에는 못 풀었던 곳).
import com.sun.source.tree.*;
import com.sun.source.util.*;
import com.sun.tools.javac.api.JavacTaskImpl;
import com.sun.tools.javac.code.Symbol;
import com.sun.tools.javac.tree.JCTree;
import javax.lang.model.element.*;
import javax.lang.model.type.*;
import javax.tools.*;
import java.io.*;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;
import java.util.concurrent.*;
import java.util.regex.*;

public class JavaSites {
    static final Pattern PKG = Pattern.compile("(?m)^\\s*package\\s+([\\w.]+)\\s*;");
    static final Pattern TOP = Pattern.compile("(?m)^(?:(?:public|final|abstract|sealed|non-sealed|strictfp)\\s+)*(?:class|interface|enum|record|@interface)\\s+(\\w+)");
    static final int CHUNK = 250; // 한 javac 작업에 넣는 파일 수(실마다 나눠 돌리는 단위)

    static Path root;
    static List<String> files = new ArrayList<>();               // 뿌리 기준, 차례대로
    static final Map<String, List<String>> names = new HashMap<>();   // 파일 → 맨 위 타입 FQN(글자로 찾음)
    static final Map<String, String> unitOf = new HashMap<>();        // 파일 → 소스 뿌리(패키지와 경로가 맞을 때) 또는 "dir:<폴더>"
    static Map<String, List<String>> fqnToFile = new HashMap<>();
    static final Map<String, Info> infos = new ConcurrentHashMap<>();
    static List<String> options;
    static int threads = 2;
    static ExecutorService pool;
    static final ThreadLocal<StandardJavaFileManager> FM = new ThreadLocal<>();
    static final JavaCompiler JC = ToolProvider.getSystemJavaCompiler();
    static List<String> cpMissing = new ArrayList<>();

    record Row(int line, String fqn, String name, boolean recv) {}

    static final class Info {
        final List<Row> rows; final Set<String> deps; final long shape; final boolean err;
        Info(List<Row> rows, Set<String> deps, long shape, boolean err) { this.rows = rows; this.deps = deps; this.shape = shape; this.err = err; }
    }

    public static void main(String[] a) throws Exception {
        List<String> args = new ArrayList<>(List.of(a));
        boolean live = args.remove("--live");
        String release = opt(args, "--release");
        String th = opt(args, "--threads");
        if (th != null) threads = Math.max(1, Integer.parseInt(th));
        if (args.size() != 5) {
            System.err.println("쓰는 법: java --add-exports … JavaSites.java <저장소 뿌리> <파일 목록> <classpath 파일> <출력.tsv> <알림.txt> [--live] [--threads N] [--release N]");
            System.exit(2);
        }
        if (JC == null) {
            System.out.println("error JDK 가 아니라 javac 가 없다 — JDK 17 이상의 java 를 쓴다");
            System.exit(1);
        }
        root = Paths.get(args.get(0)).toRealPath();
        String out = args.get(3), notesPath = args.get(4);
        for (String f : Files.readAllLines(Paths.get(args.get(1)))) if (f.endsWith(".java") && Files.isRegularFile(root.resolve(f))) files.add(f);
        Collections.sort(files);
        String cp = classpath(Paths.get(args.get(2)));
        pool = Executors.newFixedThreadPool(threads, r -> { Thread t = new Thread(r); t.setDaemon(true); return t; });
        long t0 = System.nanoTime();
        try {
            for (String f : files) index(f);
            rebuild();
            options = new ArrayList<>(List.of("-proc:none", "-implicit:none", "-nowarn", "-Xlint:none", "-Xmaxerrs", "1000000",
                    "-XDshould-stop.ifError=ATTR", "-XDshould-stop.ifNoError=ATTR", "-classpath", cp, "-sourcepath", sourcepath()));
            if (release != null) options.addAll(List.of("--release", release));
            runAll(units(files));
            write(out, notesPath);
        } catch (Throwable e) {
            if (!live) throw e;
            System.out.println("error 처음 읽기 — " + one(e));
            System.exit(1);
        }
        double sec = (System.nanoTime() - t0) / 1e9;
        System.err.printf("Java: 파일 %d · 줄 %d · %.1f초%n", files.size(), infos.values().stream().mapToInt(i -> i.rows.size()).sum(), sec);
        if (!live) { pool.shutdownNow(); return; }
        System.out.printf("ready %.3f%n", sec);
        System.out.flush();
        System.gc(); // 처음 다 읽은 뒤의 큰 힙을 줄인다
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        for (String line; (line = in.readLine()) != null; ) {
            String[] p = line.split("\t");
            if (!p[0].equals("changed")) { System.out.println("error 모르는 명령 " + p[0]); System.out.flush(); continue; }
            try {
                List<String[]> ch = new ArrayList<>();
                for (int i = 1; i < p.length; i++) {
                    if (p[i].length() < 3 || p[i].charAt(1) != ':' || "MAD".indexOf(p[i].charAt(0)) < 0) throw new IllegalArgumentException("모르는 바뀜 " + p[i]);
                    ch.add(new String[] {p[i].substring(0, 1), p[i].substring(2)});
                }
                long t = System.nanoTime();
                int n = update(ch);
                long w = System.nanoTime();
                write(out, notesPath);
                System.err.printf("Java: 쓰기 %.2f초%n", (System.nanoTime() - w) / 1e9);
                System.out.printf("done %.3f %d%n", (System.nanoTime() - t) / 1e9, n);
                System.out.flush();
                long g = System.nanoTime();
                System.gc(); // 답한 뒤 힙을 줄인다(쉬는 동안 메모리를 OS 에 돌려줌)
                System.err.printf("Java: 힙 줄이기 %.2f초%n", (System.nanoTime() - g) / 1e9);
            } catch (Throwable e) {
                System.out.println("error " + one(e));
            }
            System.out.flush();
        }
        System.exit(0); // 실이 남아 있어도 끝낸다(code-lanesd 가 내려가 stdin 이 닫힘)
    }

    static String opt(List<String> args, String k) {
        int i = args.indexOf(k);
        if (i < 0 || i + 1 >= args.size()) return null;
        String v = args.get(i + 1);
        args.remove(i + 1);
        args.remove(i);
        return v;
    }

    static String one(Throwable e) {
        StringWriter w = new StringWriter();
        e.printStackTrace(new PrintWriter(w));
        String[] ls = w.toString().split("\n");
        return String.join(" | ", Arrays.asList(ls).subList(0, Math.min(4, ls.length))).replace('\t', ' ');
    }

    static String classpath(Path p) throws IOException {
        List<String> out = new ArrayList<>();
        for (String e : Files.readString(p).split("[:\\n]")) {
            e = e.trim();
            if (e.isEmpty()) continue;
            Path q = root.resolve(e);
            if (!Files.exists(q)) cpMissing.add(e);
            out.add(q.toString());
        }
        return String.join(File.pathSeparator, out);
    }

    // 패키지 + 맨 위 타입 이름(글자로 찾음) → 파일. 소스 뿌리 = 경로에서 패키지 폴더를 뗀 곳(맞지 않으면 그 폴더 묶음).
    static void index(String rel) throws IOException {
        String text = read(rel);
        Matcher m = PKG.matcher(text);
        String pkg = m.find() ? m.group(1) : "";
        String base = rel.substring(rel.lastIndexOf('/') + 1).replace(".java", "");
        Set<String> ns = new LinkedHashSet<>(List.of(base));
        Matcher d = TOP.matcher(text);
        while (d.find()) ns.add(d.group(1));
        List<String> fq = new ArrayList<>();
        for (String n : ns) fq.add(pkg.isEmpty() ? n : pkg + "." + n);
        names.put(rel, fq);
        String dir = rel.contains("/") ? rel.substring(0, rel.lastIndexOf('/')) : "";
        String pp = pkg.replace('.', '/');
        if (pp.isEmpty()) unitOf.put(rel, dir);
        else if (dir.equals(pp)) unitOf.put(rel, "");
        else if (dir.endsWith("/" + pp)) unitOf.put(rel, dir.substring(0, dir.length() - pp.length() - 1));
        else unitOf.put(rel, "dir:" + dir);
    }

    static String read(String rel) throws IOException {
        return new String(Files.readAllBytes(root.resolve(rel)), StandardCharsets.UTF_8);
    }

    static void rebuild() {
        Map<String, List<String>> m = new HashMap<>();
        for (String f : files) for (String q : names.get(f)) m.computeIfAbsent(q, k -> new ArrayList<>()).add(f);
        fqnToFile = m;
    }

    static String sourcepath() {
        TreeSet<String> roots = new TreeSet<>();
        for (String f : files) { String u = unitOf.get(f); if (!u.startsWith("dir:")) roots.add(root.resolve(u).toString()); }
        return String.join(File.pathSeparator, roots);
    }

    // 정의 파일 고르기 — 같은 FQN 이 여러 파일(모듈 사본)에 있으면 부르는 파일과 경로가 가장 많이 겹치는 것, 같으면 목록 앞의 것.
    static String pick(List<String> c, String from) {
        if (c == null) return null;
        String best = c.get(0);
        int bl = -1;
        for (String x : c) {
            int k = 0;
            while (k < x.length() && k < from.length() && x.charAt(k) == from.charAt(k)) k++;
            if (k > bl) { bl = k; best = x; }
        }
        return best;
    }

    // 분석 묶음: 소스 뿌리마다 CHUNK 개씩. 패키지와 경로가 안 맞는 파일은 폴더째 한 묶음(-sourcepath 로 서로를 못 찾으므로 늘 같이).
    static List<List<String>> units(Collection<String> want) {
        Map<String, List<String>> by = new TreeMap<>();
        Set<String> dirs = new TreeSet<>();
        for (String f : want) { String u = unitOf.get(f); if (u.startsWith("dir:")) dirs.add(u); else by.computeIfAbsent(u, k -> new ArrayList<>()).add(f); }
        List<List<String>> out = new ArrayList<>();
        for (List<String> g : by.values()) {
            Collections.sort(g);
            for (int i = 0; i < g.size(); i += CHUNK) out.add(new ArrayList<>(g.subList(i, Math.min(g.size(), i + CHUNK))));
        }
        for (String d : dirs) {
            List<String> g = new ArrayList<>();
            for (String f : files) if (unitOf.get(f).equals(d)) g.add(f);
            if (!g.isEmpty()) out.add(g);
        }
        out.sort((x, y) -> y.size() - x.size()); // 큰 것부터(실에 고르게)
        return out;
    }

    static void runAll(List<List<String>> batches) throws Exception {
        List<Future<?>> fs = new ArrayList<>();
        for (List<String> b : batches) fs.add(pool.submit(() -> { run(b); return null; }));
        for (Future<?> f : fs) {
            try { f.get(); } catch (ExecutionException e) { throw new RuntimeException(e.getCause()); }
        }
    }

    // 묶음 하나를 javac 로 분석해 파일마다 줄 · 만난 타입 · 바깥 모양을 남긴다. 다른 파일은 class(또는 더 새 소스)로 본다.
    static void run(List<String> rels) throws IOException {
        StandardJavaFileManager fm = FM.get();
        if (fm == null) { fm = JC.getStandardFileManager(null, null, StandardCharsets.UTF_8); FM.set(fm); }
        List<File> fs = new ArrayList<>();
        for (String r : rels) fs.add(root.resolve(r).toFile());
        Set<URI> errs = new HashSet<>();
        DiagnosticListener<JavaFileObject> dl = d -> { if (d.getKind() == Diagnostic.Kind.ERROR && d.getSource() != null) errs.add(d.getSource().toUri()); };
        JavacTask task = (JavacTask) JC.getTask(Writer.nullWriter(), fm, dl, options, null, fm.getJavaFileObjectsFromFiles(fs));
        Iterable<? extends CompilationUnitTree> units = task.parse();
        JavacTaskImpl ti = (JavacTaskImpl) task;
        ti.analyze(ti.enter()); // 이 묶음의 타입만 몸통까지 분석(-sourcepath 로 읽힌 소스는 선언만)
        Trees trees = Trees.instance(task);
        Map<Element, Set<String>> hier = new HashMap<>();
        for (CompilationUnitTree cu : units) {
            String from = root.relativize(Paths.get(cu.getSourceFile().toUri())).toString();
            List<Row> rows = new ArrayList<>();
            Set<String> deps = new HashSet<>();
            new Scan(trees, cu, rows, deps, hier).scan(cu, null);
            StringBuilder sb = new StringBuilder();
            for (Tree t : cu.getTypeDecls()) {
                Element e = trees.getElement(TreePath.getPath(cu, t));
                if (e != null) shape(sb, e);
            }
            infos.put(from, new Info(rows, intern(deps), hash(sb), errs.contains(cu.getSourceFile().toUri())));
        }
    }

    static final Map<String, String> POOL = new ConcurrentHashMap<>();
    static Set<String> intern(Set<String> s) {
        Set<String> o = new HashSet<>(s.size() * 2);
        for (String x : s) o.add(POOL.computeIfAbsent(x, k -> k));
        return o;
    }

    // 맨 위 타입이 프로젝트 것이면 그 FQN — 이 저장소 소스에 있는 타입(형제 모듈이 ~/.m2 의 jar 로 읽혀도)이거나 폴더의 class · 소스(jar · JDK 가 아님).
    static String project(Element e) {
        Element top = e;
        while (top != null && top.getEnclosingElement() != null && top.getEnclosingElement().getKind() != ElementKind.PACKAGE && top.getEnclosingElement().getKind() != ElementKind.MODULE) top = top.getEnclosingElement();
        if (!(top instanceof Symbol.ClassSymbol cs)) return null;
        String q = ((TypeElement) cs).getQualifiedName().toString();
        if (fqnToFile.containsKey(q)) return q;
        JavaFileObject src = cs.classfile != null ? cs.classfile : cs.sourcefile;
        if (src == null || !"file".equals(src.toUri().getScheme())) return null;
        return q;
    }

    static final class Scan extends TreePathScanner<Void, Void> {
        final Trees trees; final CompilationUnitTree cu; final List<Row> rows; final Set<String> deps; final Map<Element, Set<String>> hier;
        final String src, from;
        Scan(Trees trees, CompilationUnitTree cu, List<Row> rows, Set<String> deps, Map<Element, Set<String>> hier) throws IOException {
            this.trees = trees; this.cu = cu; this.rows = rows; this.deps = deps; this.hier = hier;
            this.src = cu.getSourceFile().getCharContent(true).toString();
            this.from = root.relativize(Paths.get(cu.getSourceFile().toUri())).toString();
        }

        // 이 이름 · 식이 닿는 타입과 그 상위 타입들(모양이 바뀌면 이 파일의 답이 바뀔 수 있는 곳)
        void noteType(TypeMirror t, int depth) {
            if (t == null || depth > 3) return;
            switch (t.getKind()) {
                case DECLARED -> {
                    noteClass(((DeclaredType) t).asElement());
                    for (TypeMirror x : ((DeclaredType) t).getTypeArguments()) noteType(x, depth + 1);
                }
                case ARRAY -> noteType(((ArrayType) t).getComponentType(), depth + 1);
                case TYPEVAR -> noteType(((TypeVariable) t).getUpperBound(), depth + 1);
                case WILDCARD -> { noteType(((WildcardType) t).getExtendsBound(), depth + 1); noteType(((WildcardType) t).getSuperBound(), depth + 1); }
                case INTERSECTION -> { for (TypeMirror x : ((IntersectionType) t).getBounds()) noteType(x, depth + 1); }
                case UNION -> { for (TypeMirror x : ((UnionType) t).getAlternatives()) noteType(x, depth + 1); }
                case EXECUTABLE -> {
                    ExecutableType x = (ExecutableType) t;
                    noteType(x.getReturnType(), depth + 1);
                    for (TypeMirror p : x.getParameterTypes()) noteType(p, depth + 1);
                }
                default -> {}
            }
        }

        void noteClass(Element c) {
            if (!(c instanceof TypeElement)) return;
            deps.addAll(hier.computeIfAbsent(c, k -> {
                Set<String> s = new HashSet<>();
                Deque<TypeElement> todo = new ArrayDeque<>(List.of((TypeElement) k));
                Set<TypeElement> seen = new HashSet<>();
                while (!todo.isEmpty()) {
                    TypeElement te = todo.pop();
                    if (!seen.add(te)) continue;
                    String q = project(te);
                    if (q != null) s.add(q);
                    List<TypeMirror> sup = new ArrayList<>(te.getInterfaces());
                    sup.add(te.getSuperclass());
                    for (TypeMirror m : sup) if (m.getKind() == TypeKind.DECLARED) todo.push((TypeElement) ((DeclaredType) m).asElement());
                }
                return s;
            }));
        }

        void noteSym(Element e) {
            if (e == null) return;
            String q = project(e);
            if (q != null) deps.add(q);
            noteClass(e instanceof TypeElement ? e : e.getEnclosingElement());
        }

        @Override public Void scan(Tree t, Void v) {
            if (t instanceof JCTree.JCExpression x) noteType(x.type, 0);
            return super.scan(t, v);
        }

        void hit(Tree node, Element e, boolean recv) {
            if (e == null) return;
            String q = project(e);
            if (q == null || !fqnToFile.containsKey(q)) return;
            int pos = ((JCTree) node).pos;
            if (node instanceof IdentifierTree id) { // 컴파일러가 넣은 super() · this() 는 소스에 없다
                String n = id.getName().toString();
                if ((n.equals("super") || n.equals("this")) && !src.startsWith(n, pos)) return;
            }
            rows.add(new Row((int) cu.getLineMap().getLineNumber(pos), POOL.computeIfAbsent(q, k -> k), POOL.computeIfAbsent(e.getSimpleName().toString(), k -> k), recv));
        }

        boolean field(Element e) { return e != null && (e.getKind() == ElementKind.FIELD || e.getKind() == ElementKind.ENUM_CONSTANT); }

        boolean recv() { // 이 필드가 x.m( 의 x 인가 — 지도의 '받는 쪽 부름' 규칙(맨 이름일 때만)
            TreePath up = getCurrentPath().getParentPath();
            if (up == null || !(up.getLeaf() instanceof MemberSelectTree ms) || ms.getExpression() != getCurrentPath().getLeaf()) return false;
            TreePath up2 = up.getParentPath();
            return up2 != null && up2.getLeaf() instanceof MethodInvocationTree mi && mi.getMethodSelect() == up.getLeaf();
        }

        @Override public Void visitMethodInvocation(MethodInvocationTree t, Void v) { scan(t.getMethodSelect(), v); scan(t.getArguments(), v); scan(t.getTypeArguments(), v); return null; }
        @Override public Void visitMemberSelect(MemberSelectTree t, Void v) {
            Element e = trees.getElement(getCurrentPath());
            noteSym(e);
            if (e instanceof ExecutableElement) hit(t, e, false);
            return super.visitMemberSelect(t, v);
        }
        @Override public Void visitIdentifier(IdentifierTree t, Void v) {
            Element e = trees.getElement(getCurrentPath());
            noteSym(e);
            if (e instanceof ExecutableElement) hit(t, e, false);
            else if (field(e) && recv()) hit(t, e, true);
            return null;
        }
        @Override public Void visitNewClass(NewClassTree t, Void v) { Element e = trees.getElement(getCurrentPath()); noteSym(e); hit(t, e, false); return super.visitNewClass(t, v); }
        @Override public Void visitMemberReference(MemberReferenceTree t, Void v) { Element e = trees.getElement(getCurrentPath()); noteSym(e); hit(t, e, false); return super.visitMemberReference(t, v); }
    }

    // 바깥 모양: 다른 파일의 이름 풀이에 닿는 선언(비공개 멤버는 뺌) — 종류 · 꾸밈 · 이름 · 타입 매개 · 상위 타입 · 멤버 타입 · throws.
    static void shape(StringBuilder sb, Element e) {
        if (e.getModifiers().contains(Modifier.PRIVATE)) return;
        sb.append(e.getKind()).append(' ').append(e.getModifiers()).append(' ').append(e.getSimpleName());
        if (e instanceof TypeElement t) {
            for (TypeParameterElement p : t.getTypeParameters()) sb.append(" <").append(p).append(p.getBounds()).append('>');
            sb.append(" : ").append(t.getSuperclass()).append(t.getInterfaces()).append(" {");
            for (Element m : t.getEnclosedElements()) shape(sb, m);
            sb.append('}');
        } else if (e instanceof ExecutableElement x) {
            for (TypeParameterElement p : x.getTypeParameters()) sb.append(" <").append(p).append(p.getBounds()).append('>');
            sb.append(' ').append(x.getReturnType()).append(" (");
            for (VariableElement p : x.getParameters()) sb.append(p.asType()).append(',');
            sb.append(')').append(x.isVarArgs() ? "..." : "").append(x.getThrownTypes()).append(x.isDefault() ? " default" : "");
        } else {
            sb.append(' ').append(e.asType());
        }
        sb.append(";\n");
    }

    static long hash(StringBuilder sb) {
        try {
            byte[] d = MessageDigest.getInstance("SHA-256").digest(sb.toString().getBytes(StandardCharsets.UTF_8));
            long h = 0;
            for (int i = 0; i < 8; i++) h = (h << 8) | (d[i] & 0xff);
            return h;
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    // 바뀐 파일들을 받아 다시 분석한다. 돌려주는 것 = 다시 분석한 파일 수.
    static int update(List<String[]> ch) throws Exception {
        Set<String> changed = new TreeSet<>(), wide = new HashSet<>(), added = new HashSet<>();
        boolean listChanged = false;
        for (String[] c : ch) {
            String f = c[1];
            if (!f.endsWith(".java")) continue;
            boolean exists = Files.isRegularFile(root.resolve(f));
            boolean had = names.containsKey(f) && files.contains(f);
            List<String> old = had ? names.get(f) : List.of();
            if (exists) {
                index(f);
                if (!had) { files.add(f); listChanged = true; }
                changed.add(f);
                List<String> now = names.get(f);
                if (!had || !now.equals(old)) { wide.addAll(old); wide.addAll(now); for (String q : now) if (!old.contains(q)) added.add(q); }
            } else if (had) { // 지운 파일
                files.remove(f);
                names.remove(f);
                unitOf.remove(f);
                infos.remove(f);
                listChanged = true;
                wide.addAll(old);
            }
        }
        if (listChanged) {
            Collections.sort(files);
            String sp = sourcepath();
            int i = options.indexOf("-sourcepath");
            options.set(i + 1, sp);
        }
        rebuild();
        // 처음 물결: 바뀐 파일 + (새로 생기거나 지운 · 이름이 바뀐 맨 위 타입을 만났던 파일) + (새 맨 위 타입 이름을 글자로 쓰는 파일 — 전에는 못 풀던 곳)
        Set<String> todo = new TreeSet<>(changed);
        todo.addAll(meeting(wide, todo));
        long t0 = System.nanoTime();
        if (!added.isEmpty()) {
            Set<String> simple = new TreeSet<>();
            for (String q : added) simple.add(q.substring(q.lastIndexOf('.') + 1));
            Pattern p = Pattern.compile("\\b(?:" + String.join("|", simple.stream().map(Pattern::quote).toList()) + ")\\b");
            Set<String> skip = new HashSet<>(todo);
            List<String> hits = files.parallelStream().filter(f -> !skip.contains(f) && mentions(f, simple, p)).toList();
            todo.addAll(hits);
        }
        double scan = (System.nanoTime() - t0) / 1e9;
        Set<String> done = new HashSet<>();
        int n = 0;
        while (!todo.isEmpty()) {
            Set<String> wave = expand(todo);
            wave.removeAll(done);
            Map<String, Long> was = new HashMap<>();
            for (String f : wave) { Info i = infos.get(f); if (i != null) was.put(f, i.shape); }
            runAll(units(wave));
            done.addAll(wave);
            n += wave.size();
            // 바깥 모양이 바뀐(또는 새) 파일의 타입을 만났던 파일로 넓힌다
            Set<String> grew = new HashSet<>();
            for (String f : wave) {
                Info i = infos.get(f);
                if (i != null && (!was.containsKey(f) || was.get(f) != i.shape)) grew.addAll(names.get(f));
            }
            todo = meeting(grew, done);
        }
        System.err.printf("Java: 바뀐 파일 %d · 다시 분석 %d · 이름 찾기 %.2f초 · 분석 %.2f초%n", ch.size(), n, scan, (System.nanoTime() - t0) / 1e9 - scan);
        return n;
    }

    // 이 파일 글에 이름들 가운데 하나가 낱말로 있나(글자 찾기를 먼저 해서 대부분은 정규식까지 가지 않는다)
    static boolean mentions(String f, Set<String> simple, Pattern p) {
        try {
            String text = read(f);
            for (String s : simple) if (text.contains(s)) return p.matcher(text).find();
            return false;
        } catch (IOException e) {
            return true; // 못 읽으면 다시 분석해 본다
        }
    }

    // 분석 때 이 FQN 들을 만난 파일(skip 에 든 것은 뺀다)
    static Set<String> meeting(Set<String> fqns, Set<String> skip) {
        Set<String> out = new TreeSet<>();
        if (fqns.isEmpty()) return out;
        for (String f : files) {
            if (skip.contains(f)) continue;
            Info i = infos.get(f);
            if (i == null || !Collections.disjoint(i.deps, fqns)) out.add(f);
        }
        return out;
    }

    // 폴더째 묶는 파일(패키지와 경로가 안 맞음)은 그 폴더의 파일을 모두 함께.
    static Set<String> expand(Set<String> want) {
        Set<String> out = new TreeSet<>(want);
        Set<String> dirs = new HashSet<>();
        for (String f : want) if (unitOf.get(f).startsWith("dir:")) dirs.add(unitOf.get(f));
        if (!dirs.isEmpty()) for (String f : files) if (dirs.contains(unitOf.get(f))) out.add(f);
        return out;
    }

    static void write(String out, String notesPath) throws IOException {
        StringBuilder sb = new StringBuilder();
        int bad = 0;
        for (String f : files) {
            Info i = infos.get(f);
            if (i == null) continue;
            if (i.err) bad++;
            for (Row r : i.rows) {
                String to = pick(fqnToFile.get(r.fqn), f);
                if (to == null || to.equals(f)) continue;
                sb.append(f).append('\t').append(r.line).append('\t').append(to).append('\t').append(r.name).append('\t').append(r.recv ? "recv" : "call").append('\n');
            }
        }
        List<String> notes = new ArrayList<>();
        if (bad > 0) notes.add(String.format("Java: javac 가 다 풀지 못한 파일 %d개(전체 %d) — classpath 에 없는 의존이 있으면 그 부름은 빠진다", bad, files.size()));
        if (!cpMissing.isEmpty()) notes.add(String.format("Java: classpath 에 없는 경로 %d개(예: %s)", cpMissing.size(), cpMissing.get(0)));
        put(out, sb.toString());
        put(notesPath, notes.isEmpty() ? "" : String.join("\n", notes) + "\n");
    }

    static void put(String path, String text) throws IOException {
        Path tmp = Paths.get(path + ".tmp");
        Files.writeString(tmp, text, StandardCharsets.UTF_8);
        Files.move(tmp, Paths.get(path), StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
    }
}
