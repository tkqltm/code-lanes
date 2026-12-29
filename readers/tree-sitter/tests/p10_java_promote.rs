//! p10 java-promote — Java 변수 타입 길의 좁힌 방식(return-type-var · typed-var-multi · typed-var-multi-loose) 시험.
//! 기대 줄은 원문의 뜻으로 적었다: 좁은 조건을 지킨 줄만 새 방식이고, 못 지킨 줄은 예전 이름(짐작) 그대로다.

use code_lanes_tsread::spec;

/// 고른 방식의 줄만 "쓴 파일:줄 > 정의 파일:정의 줄 방식 등급" 으로 적는다(차례대로)
fn rows_of(text: &str, strategies: &[&str]) -> Vec<String> {
    let specs = spec::load(None).unwrap();
    let (rows, notes) = code_lanes_tsread::fixture::rows_of(&specs, text);
    assert!(notes.is_empty(), "{notes:?}");
    let mut v: Vec<String> = rows.iter().filter(|r| strategies.contains(&r.strategy)).map(|r| format!("{}:{} > {}:{} {} {}", r.from, r.line, r.to, r.defline.unwrap_or(0), r.strategy, r.grade)).collect();
    v.sort();
    v
}

// 부름 결과 길 `b.item().touch()` — 뿌리 변수 b 의 이름을 정한 자리가 모두 타입을 적은 선언이고(typed-var-strict), 길의 부름 이름이 이 파일에 정의가 없고,
// 끝 정의를 담은 타입의 위 부모에 같은 이름이 없을 때만 return-type-var. 람다 매개변수가 같은 이름이면 · 안쪽 클래스가 같은 이름 메서드를 두었으면 ·
// 자식이 덮어쓴 이름이면 예전 이름(return-type, 짐작) 그대로.
const RT: &str = r####"=== rt/a/Box.java
package rt.a;

public class Box {
    public Item item() { return new Item(); }
    public Leaf leaf() { return new Leaf(); }
}
=== rt/a/Item.java
package rt.a;

public class Item {
    public void touch() {}
    public void pulse() {}
}
=== rt/a/Leaf.java
package rt.a;

public class Leaf extends Item {
    public void pulse() {}
}
=== rt/a/Clean.java
package rt.a;

public class Clean {
    Box b = new Box();
    void run() {
        b.item().touch();
    }
}
=== rt/a/Shadow.java
package rt.a;

import java.util.List;

public class Shadow {
    Box b = new Box();
    void run(List<Box> all) {
        b.item().touch();
        all.forEach(b -> b.item().touch());
    }
}
=== rt/a/Own.java
package rt.a;

public class Own {
    Box b = new Box();
    void run() {
        b.item().touch();
    }
    static class Inner {
        void touch() {}
    }
}
=== rt/a/Over.java
package rt.a;

public class Over {
    Box b = new Box();
    void run() {
        b.leaf().pulse();
    }
}
"####;

#[test]
fn java_return_type_var_needs_strict_root_and_clean_chain() {
    let got = rows_of(RT, &["return-type", "return-type-var"]);
    assert_eq!(got, RT_EXPECT);
}

// 깨끗한 길(Clean · Shadow 의 8 줄 — 거기서 보이는 b 는 타입을 적은 필드)만 return-type-var · 람다 매개변수가 가린 자리(Shadow 9 줄) · 안쪽 클래스에 같은 이름(Own) · 자식이 덮어쓴 이름(Over)은 return-type(짐작)
const RT_EXPECT: [&str; 5] = [
    "rt/a/Clean.java:6 > rt/a/Item.java:4 return-type-var EXTRACTED",
    "rt/a/Over.java:6 > rt/a/Leaf.java:4 return-type INFERRED",
    "rt/a/Own.java:6 > rt/a/Item.java:4 return-type INFERRED",
    "rt/a/Shadow.java:8 > rt/a/Item.java:4 return-type-var EXTRACTED",
    "rt/a/Shadow.java:9 > rt/a/Item.java:4 return-type INFERRED",
];

// 한 파일에서 같은 변수 이름에 다른 타입을 적었을 때: 부른 자리에서 선언이 보이면 그 타입으로 잇는다(typed-var-strict).
// 선언에 타입이 없는 자리(타입 없는 람다 매개변수)는 파일의 같은 이름 타입들을 빌린다(typed-var-multi) — 모두 저장소 클래스이고 각 타입의 가까운 대에서 같은 정의 하나로 모이면 잇는다.
// 타입 하나가 저장소 밖(List)이면 그 변수의 부름은 밖 것일 수 있어 잇지 않는다. 이 파일 안에 같은 이름 메서드가 있으면 typed-var-multi-loose(짐작).
const MULTI: &str = r####"=== mv/Alpha.java
package mv;

public class Alpha {
    public void go() {}
    public void stop() {}
}
=== mv/Beta.java
package mv;

public class Beta extends Alpha {}
=== mv/Use.java
package mv;

public class Use {
    void one() { Alpha x = new Alpha(); x.go(); }
    void two() { Beta x = new Beta(); x.go(); }
    void three() { run(x -> x.go()); }
}
=== mv/Ext.java
package mv;

import java.util.List;

public class Ext {
    void one(Alpha y) { y.stop(); }
    void two(List y) { y.stop(); }
    void three() { run(y -> y.stop()); }
}
=== mv/Own.java
package mv;

public class Own {
    void one() { Alpha z = new Alpha(); z.go(); }
    void two() { Beta z = new Beta(); z.go(); }
    static class In { void go() {} }
    void three() { run(z -> z.go()); }
}
"####;

#[test]
fn java_typed_var_multi_stops_at_outside_types_and_same_file_names() {
    let got = rows_of(MULTI, &["typed-var-strict", "typed-var-multi", "typed-var-multi-loose", "unique-method"]);
    assert_eq!(got, MULTI_EXPECT);
}

// Use: 4 · 5 줄은 적은 타입, 6 줄은 빌린 두 타입이 모두 Alpha.go 로 모인다 · Ext: 6 줄의 y 는 적은 타입 Alpha, 7 줄의 y 는 List, 8 줄은 빌린 타입 하나가 List(밖)라 줄이 없다
// (예전엔 stop 이 하나뿐이라는 짐작이 샜다) · Own: 4 · 5 줄은 적은 타입, 7 줄은 이 파일 안 In.go 가 있어 loose
const MULTI_EXPECT: [&str; 7] = [
    "mv/Ext.java:6 > mv/Alpha.java:5 typed-var-strict EXTRACTED",
    "mv/Own.java:4 > mv/Alpha.java:4 typed-var-strict EXTRACTED",
    "mv/Own.java:5 > mv/Alpha.java:4 typed-var-strict EXTRACTED",
    "mv/Own.java:7 > mv/Alpha.java:4 typed-var-multi-loose INFERRED",
    "mv/Use.java:4 > mv/Alpha.java:4 typed-var-strict EXTRACTED",
    "mv/Use.java:5 > mv/Alpha.java:4 typed-var-strict EXTRACTED",
    "mv/Use.java:6 > mv/Alpha.java:4 typed-var-multi EXTRACTED",
];

// `자기파일의클래스.안쪽타입` 꼴로 적은 타입은 이 파일의 그 안쪽 타입이다 — 다른 파일에 같은 이름(Setter)이 있어도 거기로 잇지 않는다.
// 안쪽 타입의 부모에게 물려받은 메서드는 그 부모 파일로 잇고(Own.Kid.w — Kid 라는 이름이 둘이라 strict 는 아니다), 남의 클래스.안쪽타입(Use)과 부모에게 물려받은 안쪽 타입(Sub.Cfg)은 예전대로 다른 파일로 잇는다.
const OWN_NESTED: &str = r####"=== q/Other.java
package q;

public class Other {
    public static class Setter { public void v() {} }
    public static class Kid { public void w() {} }
    public static class Only { public void o() {} }
}
=== q/Base.java
package q;

public class Base {
    public void w() {}
    public static class Cfg { public void c() {} }
}
=== q/Own.java
package q;

public class Own {
    public static class Setter { public void v() {} }
    public static class Kid extends Base {}
    static class Mid {
        static class Setter { public void v() {} }
    }
    void one(Own.Setter s) { s.v(); }
    void two(Own.Mid.Setter m) { m.v(); }
    void three(Own.Kid k) { k.w(); }
}
=== q/Sub.java
package q;

public class Sub extends Base {
    void f(Sub.Cfg g) { g.c(); }
}
=== q/Use.java
package q;

public class Use {
    void f(Other.Only s) { s.o(); }
}
"####;

#[test]
fn java_own_class_qualified_nested_type_stays_in_its_file() {
    let got = rows_of(OWN_NESTED, &["typed-var", "typed-var-strict", "typed-var-multi", "typed-var-multi-loose", "unique-method"]);
    assert_eq!(got, OWN_NESTED_EXPECT);
}

const OWN_NESTED_EXPECT: [&str; 3] = [
    "q/Own.java:11 > q/Base.java:4 typed-var EXTRACTED",
    "q/Sub.java:4 > q/Base.java:5 typed-var-strict EXTRACTED",
    "q/Use.java:4 > q/Other.java:6 typed-var-strict EXTRACTED",
];

// @interface 의 원소(`String key() default "";`)는 인자 없는 메서드다 — 그 타입의 변수로 부르면 원소 선언으로 잇는다.
const ANNOTATION: &str = r####"=== an/Mark.java
package an;

public @interface Mark {
    String key() default "";
    int[] sizes();
}
=== an/Plain.java
package an;

public interface Plain {
    String key();
}
=== an/Use.java
package an;

public class Use {
    private Mark mark;
    private Plain plain;
    void f() {
        mark.key();
        mark.sizes();
        plain.key();
    }
}
=== an/Tag.java
package an;

public @interface Tag {
    int pulse();
}
=== an/Real.java
package an;

public class Real {
    public int pulse() { return 0; }
}
=== an/Holder.java
package an;

public class Holder {
    public @interface In {
        int beat();
    }
    public int beat() { return 0; }
}
=== an/Loose.java
package an;

public class Loose {
    void f(java.util.List<Object> items) {
        items.forEach(x -> x.sizes());
        items.forEach(x -> x.pulse());
        items.forEach(x -> x.beat());
    }
}
"####;

// 받는 쪽 타입을 모르는 부름(Loose.java)은 원소를 후보로 치지 않는다 — 원소는 그 애너테이션 타입의 값으로만 부른다.
// 같은 이름의 진짜 메서드가 있으면 원소가 없던 때처럼 그 메서드를 짐작한다.
#[test]
fn java_annotation_elements_are_methods() {
    let got = rows_of(ANNOTATION, &["typed-var", "typed-var-strict", "unique-method", "imported-method", "ambiguous"]);
    assert_eq!(got, ANNOTATION_EXPECT);
}

const ANNOTATION_EXPECT: [&str; 5] = [
    "an/Loose.java:6 > an/Real.java:4 unique-method INFERRED",
    "an/Loose.java:7 > an/Holder.java:7 unique-method INFERRED",
    "an/Use.java:7 > an/Mark.java:4 typed-var-strict EXTRACTED",
    "an/Use.java:8 > an/Mark.java:5 typed-var-strict EXTRACTED",
    "an/Use.java:9 > an/Plain.java:4 typed-var-strict EXTRACTED",
];
