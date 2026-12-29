//! p28 — Java 멤버 찾기 시험: 상위 클래스 사슬을 끝까지 먼저, 그다음 인터페이스. 같은 파일 정의가 더 가까우면 선을 긋지 않는다.
//! 기대 줄은 javac 가 고르는 정의를 원문의 뜻으로 적었다. 확정(EXTRACTED) 줄만 본다 — 지도에 그리는 것이 그것뿐이다.

use code_lanes_tsread::spec;

/// 확정 부름 줄을 "쓴 파일:줄 > 정의 파일:정의 줄 이름" 으로(차례대로)
fn drawn(text: &str) -> Vec<String> {
    let specs = spec::load(None).unwrap();
    let (rows, notes) = code_lanes_tsread::fixture::rows_of(&specs, text);
    assert!(notes.is_empty(), "{notes:?}");
    let mut v: Vec<String> = rows.iter().filter(|r| r.kind == "call" && r.grade == "EXTRACTED").map(|r| format!("{}:{} > {}:{} {}", r.from, r.line, r.to, r.defline.unwrap_or(0), r.name)).collect();
    v.sort();
    v
}

fn check(text: &str, want: &[&str]) {
    let got = drawn(text);
    let mut want: Vec<String> = want.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(got, want);
}

// 상위 클래스 4 대 위의 구현이 가까이 적은 인터페이스 선언보다 먼저다(Java 는 클래스 쪽이 먼저) — 받는 쪽 없는 부름 · 변수 타입 · super 모두.
#[test]
fn java_superclass_chain_wins_over_interface() {
    check(
        r####"=== w/HasTitle.java
package w;

public interface HasTitle {
    String title();
}
=== w/Root.java
package w;

public class Root {
    public String title() { return ""; }
}
=== w/L1.java
package w;

public class L1 extends Root {}
=== w/L2.java
package w;

public class L2 extends L1 {}
=== w/L3.java
package w;

public class L3 extends L2 {}
=== w/Leaf.java
package w;

public class Leaf extends L3 implements HasTitle {
    void show() { title(); }
}
=== w/Use.java
package w;

public class Use {
    void one(Leaf leaf) { leaf.title(); }
}
=== w/Deep.java
package w;

public class Deep extends L3 {
    void show() { title(); }
}
"####,
        &["w/Leaf.java:4 > w/Root.java:4 title", "w/Use.java:4 > w/Root.java:4 title", "w/Deep.java:4 > w/Root.java:4 title"],
    );
}

// 사슬에 없으면 인터페이스에서 — 사슬 위 클래스의 인터페이스도 본다. 같은 이름의 다른 꾸러미 클래스는 섞지 않는다(가져온 것 · 같은 꾸러미 것).
#[test]
fn java_interface_after_chain_and_no_same_name_mixup() {
    check(
        r####"=== i/Named.java
package i;

public interface Named {
    String label();
}
=== i/Base.java
package i;

public class Base implements Named {
    public String kind() { return ""; }
}
=== i/Sub.java
package i;

public abstract class Sub extends Base {
    void f() { label(); }
}
=== other/Base.java
package other;

public class Base {
    public String kind() { return ""; }
    public String only() { return ""; }
}
=== i/Use.java
package i;

public class Use {
    void one(Sub s) { s.kind(); s.only(); }
}
"####,
        &["i/Sub.java:4 > i/Named.java:4 label", "i/Use.java:4 > i/Base.java:4 kind"],
    );
}

// Object 의 메서드 이름은 클래스에서 부르면 인터페이스로 가지 않는다(Object 의 구현이 인터페이스 선언보다 먼저다).
#[test]
fn java_object_methods_do_not_fall_to_interfaces() {
    check(
        r####"=== o/Shape.java
package o;

public interface Shape {
    boolean equals(Object other);
}
=== o/Square.java
package o;

public class Square implements Shape {
    boolean same(Object x) { return equals(x); }
}
=== o/Use.java
package o;

public class Use {
    boolean one(Shape s) { return s.equals(this); }
}
"####,
        &["o/Use.java:4 > o/Shape.java:4 equals"],
    );
}

// super.x() 는 상위 클래스 사슬에서 — 같은 파일에 덮어쓴 것이 있어도. 인터페이스 선언으로는 가지 않는다.
#[test]
fn java_super_calls_go_up_the_class_chain() {
    check(
        r####"=== s/Hook.java
package s;

public interface Hook {
    void init();
}
=== s/Grand.java
package s;

public class Grand {
    public void init() {}
    public void close() {}
}
=== s/Parent.java
package s;

public class Parent extends Grand {}
=== s/Child.java
package s;

public class Child extends Parent implements Hook {
    @Override
    public void init() { super.init(); }
    public void close() {
        super.close();
    }
    static class Other extends java.util.ArrayList<String> {
        void f() { super.clear(); }
    }
}
"####,
        &["s/Child.java:5 > s/Grand.java:4 init", "s/Child.java:7 > s/Grand.java:5 close"],
    );
}

// 받는 타입의 정의가 이 파일(덮어쓴 것)에 있으면 부모 · 인터페이스로 올라가 긋지 않는다. 안쪽 클래스에 같은 이름이 있어도 바깥 클래스의 부름은 부모 것.
#[test]
fn java_same_file_definition_stops_the_walk() {
    check(
        r####"=== f/Base.java
package f;

public class Base {
    public void init() {}
    public void reset() {}
}
=== f/Own.java
package f;

public class Own extends Base {
    public void init() {}
    void f() {
        Own o = new Own();
        o.init();
        init();
    }
}
=== f/Outer.java
package f;

public class Outer extends Base {
    void f() { reset(); }
    static class Inner {
        void reset() {}
    }
}
"####,
        &["f/Outer.java:4 > f/Base.java:5 reset"],
    );
}

// 돌려준 타입의 부모에 있는 메서드도 잇는다. 덮어쓴 것이 있으면 가까운 것.
#[test]
fn java_return_type_parent_methods() {
    check(
        r####"=== r/Factory.java
package r;

public class Factory {
    public static Widget make() { return new Widget(); }
}
=== r/Component.java
package r;

public class Component {
    public void show() {}
    public void hide() {}
}
=== r/Widget.java
package r;

public class Widget extends Component {
    public void hide() {}
}
=== r/Use.java
package r;

public class Use {
    void f() {
        Factory.make().show();
        Factory.make().hide();
    }
}
"####,
        &["r/Factory.java:4 > r/Widget.java:3 Widget", "r/Use.java:5 > r/Factory.java:4 make", "r/Use.java:5 > r/Component.java:4 show","r/Use.java:6 > r/Factory.java:4 make", "r/Use.java:6 > r/Widget.java:4 hide"],
    );
}

// 부름 결과 길의 첫 부름이 같은 파일 메서드여도 그 반환형으로 이어 간다(같은 파일 부름 자체는 지도에 선이 아니다).
// 인자 수가 같고 반환형이 다른 겹이름은 어느 것인지 몰라 잇지 않는다.
#[test]
fn java_same_file_first_call_starts_the_chain() {
    check(
        r####"=== m/Store.java
package m;

public class Store {
    public void flush() {}
}
=== m/Cache.java
package m;

public class Cache {
    public void flush() {}
}
=== m/Model.java
package m;

public class Model {
    public Store store() { return null; }
    Store pick(String s) { return null; }
    Cache pick(int n) { return null; }
    void run() {
        store().flush();
        this.store().flush();
        pick(1).flush();
    }
}
"####,
        &["m/Model.java:8 > m/Store.java:4 flush", "m/Model.java:9 > m/Store.java:4 flush"],
    );
}

// 물려받은 안쪽 타입은 가져온 이름 · 같은 꾸러미의 같은 이름 타입을 가린다.
#[test]
fn java_inherited_member_type_for_new() {
    check(
        r####"=== n/Base.java
package n;

public class Base {
    public static class Task {}
    public static class Only {}
}
=== x/Task.java
package x;

public class Task {}
=== n/Model.java
package n;

import x.Task;

public class Model extends Base {
    void go() {
        new Task();
        new Only();
    }
}
=== n/Plain.java
package n;

import x.Task;

public class Plain {
    void go() {
        new Task();
    }
}
"####,
        &["n/Model.java:7 > n/Base.java:4 Task", "n/Model.java:8 > n/Base.java:5 Only", "n/Plain.java:7 > x/Task.java:3 Task"],
    );
}

// 받는 쪽 변수의 타입은 그 자리에서 보이는 선언의 것이다(매개변수 · 지역 변수 · 필드 · catch). 배열이면 다른 곳의 같은 이름 타입을 빌리지 않는다.
// 타입을 적지 않은 람다 매개변수는 예전처럼 파일의 같은 이름 타입을 빌린다(맞을 때가 훨씬 많다).
#[test]
fn java_variable_type_is_the_visible_declaration() {
    check(
        r####"=== v/Disk.java
package v;

public class Disk {
    public void ping() {}
}
=== v/Net.java
package v;

public class Net {
    public void ping() {}
}
=== v/Use.java
package v;

import java.util.List;

public class Use {
    private Disk item;

    void one(Net item) {
        item.ping();
        this.item.ping();
    }

    void two() {
        item.ping();
    }

    void three(List<Disk> all) {
        all.forEach(other -> other.ping());
    }

    void four() {
        Disk other = new Disk();
        other.ping();
        var made = find();
        made.ping();
    }

    void five(Net made) {
        made.ping();
    }

    void six() {
        for (Net each : list()) {
            each.ping();
        }
        each.ping();
    }

    void seven(String[] item) {
        item.ping();
    }

    void eight() {
        try {
        } catch (Net item) {
            item.ping();
        }
    }

    private Disk each;
}
"####,
        &[
            "v/Use.java:9 > v/Net.java:4 ping",
            "v/Use.java:10 > v/Disk.java:4 ping",
            "v/Use.java:14 > v/Disk.java:4 ping",
            "v/Use.java:18 > v/Disk.java:4 ping",
            "v/Use.java:22 > v/Disk.java:3 Disk",
            "v/Use.java:23 > v/Disk.java:4 ping",
            "v/Use.java:29 > v/Net.java:4 ping",
            "v/Use.java:34 > v/Net.java:4 ping",
            "v/Use.java:36 > v/Disk.java:4 ping",
            "v/Use.java:46 > v/Net.java:4 ping",
        ],
    );
}

// 위 클래스에 인자 수가 같고 타입만 다른 겹이름이 있으면 어느 것인지 모른다(컴파일러는 인자 타입으로 고른다). 타입까지 같으면 덮어쓴 것이라 가까운 것이다.
#[test]
fn java_overload_higher_up_is_not_guessed() {
    check(
        r####"=== h/Base.java
package h;

public class Base {
    Object handle(Exception e, boolean quiet) { return null; }
    void same(java.util.List<String> all) {}
}
=== h/Mid.java
package h;

public class Mid extends Base {
    Object handle(Exception e, String action) { return null; }
    void same(List<String> all) {}
}
=== h/Top.java
package h;

public class Top extends Mid {
    void f(Exception e) {
        handle(e, false);
        same(null);
    }
}
"####,
        &["h/Top.java:6 > h/Mid.java:5 same"],
    );
}

// 부모의 private 안쪽 타입은 물려받지 않는다 — 그 타입으로 잇지 않는다(같은 꾸러미의 같은 이름은 안쪽 타입이 저장소에 있어 짐작에 남는다).
#[test]
fn java_private_member_type_is_not_inherited() {
    check(
        r####"=== p/Base.java
package p;

public class Base {
    private static class Hidden {}
    static class Shown {}
}
=== p/Hidden.java
package p;

public class Hidden {}
=== p/Child.java
package p;

public class Child extends Base {
    void f() { new Hidden(); new Shown(); }
}
"####,
        &["p/Child.java:4 > p/Base.java:5 Shown"],
    );
}

// 익명 클래스 몸 안의 받는 쪽 없는 부름 · super. 는 만든 타입과 그 부모부터 — 거기 없을 때만 바깥 클래스로.
#[test]
fn java_anonymous_class_body_starts_at_the_created_type() {
    check(
        r####"=== a/Cell.java
package a;

public class Cell {
    public void paint() {}
}
=== a/Base.java
package a;

public class Base {
    public void paint() {}
    public void refresh() {}
}
=== a/View.java
package a;

public class View extends Base {
    Object make() {
        return new Cell() {
            void go() {
                paint();
                super.paint();
                refresh();
            }
        };
    }
}
"####,
        &["a/View.java:5 > a/Cell.java:3 Cell", "a/View.java:7 > a/Cell.java:4 paint", "a/View.java:8 > a/Cell.java:4 paint", "a/View.java:9 > a/Base.java:5 refresh"],
    );
}

// super.x() 를 같은 이름 메서드 안에서 부를 때 찾은 것이 모두 타입이 다른 겹이름이면 더 위(저장소 밖)의 것일 수 있어 잇지 않는다.
// 타입으로 겹쳐 둔 이름이고 그 위에 저장소 밖 클래스가 있으면, 다른 이름의 메서드에서 부른 것도 모른다. 제 서명(의 앞 칸들)을 넘겨 부르는 super.x() 는 그 서명의 정의에 잇는다.
#[test]
fn java_super_call_to_an_unseen_overload() {
    check(
        r####"=== o/Table.java
package o;

public class Table extends java.util.AbstractList<Object> {
    public void add(Column c, Header h) {}
    public void add(Column c, String s) {}
}
=== o/Mine.java
package o;

public class Mine extends Table {
    public void add(Column c, Html h) {
        super.add(c, h);
    }

    public void add(Column c, String s) {
        super.add(c, s);
    }
}
=== o/Other.java
package o;

public class Other extends Table {
    void fill(Column c, Html h) {
        add(c, h);
        super.add(c, h);
    }

    public void add(Column c, String s, int width) {
        super.add(c, s);
    }
}
"####,
        &["o/Mine.java:9 > o/Table.java:5 add", "o/Other.java:10 > o/Table.java:5 add"],
    );
}

// 부모 클래스에게 물려받은 안쪽 타입 이름으로 적은 부모(`interface Style extends BaseStyle`)도 따라간다.
#[test]
fn java_inherited_nested_type_name_in_a_header() {
    check(
        r####"=== s/Base.java
package s;

public class Base {
    interface BaseStyle {
        String wrap();
    }
}
=== s/Widget.java
package s;

public class Widget extends Base {
    interface Style extends BaseStyle {}
    Style style;
    void f() {
        style.wrap();
    }
}
"####,
        &["s/Widget.java:7 > s/Base.java:5 wrap"],
    );
}

// 반환형이 인터페이스 메서드를 직접 적은 열거여도 부름 결과 길은 그대로 확정이다(자기 선언이 인터페이스 선언을 덮는다).
#[test]
fn java_chain_into_an_enum_that_implements_an_interface() {
    check(
        r####"=== c/Identifiable.java
package c;

public interface Identifiable {
    int getValue();
}
=== c/Status.java
package c;

public enum Status implements Identifiable {
    UP;

    public int getValue() { return 1; }
}
=== c/Door.java
package c;

public class Door {
    public Status getStatus() { return null; }
}
=== c/Use.java
package c;

public class Use {
    void f(Door door) {
        door.getStatus().getValue();
    }
}
"####,
        &["c/Use.java:5 > c/Door.java:4 getStatus", "c/Use.java:5 > c/Status.java:6 getValue"],
    );
}

// 부름 결과 길 — 위 클래스 · 위 인터페이스에 타입만 다른 겹이름이 있으면 가까운 것을 고르지 않는다(인자 타입을 모른다).
#[test]
fn java_overloaded_chain_is_not_guessed() {
    check(
        r####"=== c/Reader.java
package c;

public class Reader {
    public void load(String location, int n) {}
}
=== c/XmlReader.java
package c;

public class XmlReader extends Reader {
    public void load(Source s, int n) {}
}
=== c/Doc.java
package c;

public class Doc {
    XmlReader reader() { return null; }
    void run(String where) {
        reader().load(where, 1);
    }
}
=== i/Source.java
package i;

public interface Source {
    void set(byte[] raw);
}
=== i/Target.java
package i;

public interface Target extends Source {
    void set(String text);
}
=== i/Use.java
package i;

public class Use {
    Target make() { return null; }
    void run(byte[] raw) {
        make().set(raw);
    }
}
"####,
        &[],
    );
}

// 밖 타입을 좁힌 인터페이스를 받는 인터페이스 메서드(직렬화되는 람다 꼴) — 밖 부모의 넓은 것을 부른 것일 수 있다.
#[test]
fn java_narrowed_copy_of_an_outside_method_is_not_chained() {
    check(
        r####"=== s/Pred.java
package s;

public interface Pred<T> extends java.io.Serializable, java.util.function.Predicate<T> {}
=== s/Flow.java
package s;

public interface Flow<R> extends java.util.stream.Stream<R> {
    default boolean none(Pred<? super R> p) { return false; }
}
=== s/Use.java
package s;

public class Use {
    Flow<String> flow() { return null; }
    void run() {
        flow().none(x -> true);
    }
}
"####,
        &[],
    );
}

// 타입 몸에 만든 익명 클래스의 메서드는 그 타입의 멤버가 아니다.
#[test]
fn java_anonymous_class_method_is_not_a_member_of_the_outer_type() {
    check(
        r####"=== p/Promise.java
package p;

public interface Promise {
    Object stage();
}
=== p/KeyPromise.java
package p;

public interface KeyPromise extends Promise {
    KeyPromise DONE = new KeyPromise() {
        public Object stage() { return null; }
    };
}
=== p/Use.java
package p;

public class Use {
    void run(KeyPromise p) {
        p.stage();
    }
    KeyPromise make() { return null; }
    void chain() {
        make().stage();
    }
}
"####,
        &["p/Use.java:5 > p/Promise.java:4 stage", "p/Use.java:9 > p/Promise.java:4 stage"],
    );
}

// 위의 제네릭 선언(`void setStatus(Status s)` — Status 는 타입 매개변수)은 겹이름이 아니라 덮어쓴 것이다. 긴 타입 매개변수 이름도.
#[test]
fn java_generic_declaration_above_is_not_an_overload() {
    check(
        r####"=== g/HasStatus.java
package g;

public interface HasStatus<Status> {
    void setStatus(Status s);
}
=== g/Door.java
package g;

public class Door implements HasStatus<DoorStatus> {
    public void setStatus(DoorStatus s) {}
}
=== g/Use.java
package g;

public class Use {
    Door make() { return null; }
    void run(DoorStatus s) {
        make().setStatus(s);
    }
}
"####,
        &["g/Use.java:6 > g/Door.java:4 setStatus"],
    );
}

// `a.b.*` 로 연 꾸러미는 맨 위 타입만 가져온다 — 거기 안쪽 클래스와 이름이 같은 밖 타입(java.io.OutputStream)을 잇지 않는다. 저장소에 없는 `Map.Entry` 도 밖 타입.
#[test]
fn java_nested_type_is_not_seen_through_a_package_wildcard() {
    check(
        r####"=== u/Codec.java
package u;

public class Codec {
    public static class OutputStream {
        public void write(int b) {}
    }
    public static class Entry {
        public Object getKey() { return null; }
    }
}
=== v/Use.java
package v;

import u.*;
import java.io.*;
import java.util.*;

public class Use {
    void run(OutputStream out, Map.Entry<String, String> e) {
        out.write(1);
        e.getKey();
    }
}
"####,
        &[],
    );
}

// `Outer.Inner` 로 적은 타입은 그 바깥 안의 것 — 같은 파일의 같은 끝 이름(제 클래스)이 아니다.
#[test]
fn java_qualified_nested_type_picks_the_named_outer() {
    check(
        r####"=== q/Type.java
package q;

public interface Type {
    Type prepare(Type t);
}
=== q/Impl.java
package q;

public interface Impl {
    interface Composable extends Impl, Prep {}
}
=== q/Prep.java
package q;

public interface Prep {
    Type prepare(Type t);
}
=== q/Compound.java
package q;

public class Compound {
    static class Composable implements Impl.Composable {
        private final Impl.Composable composable;

        public Type prepare(Type t) {
            return composable.prepare(t);
        }
    }
}
"####,
        &["q/Compound.java:8 > q/Prep.java:4 prepare"],
    );
}

// 아래 클래스가 직접 적은 인터페이스에 타입만 다른 겹이름이 있으면, 상위 클래스에서 찾은 것을 고르지 않는다.
#[test]
fn java_overload_between_superclass_and_interface_is_not_guessed() {
    check(
        r####"=== r/Base.java
package r;

public class Base {
    public void apply(Visitor v, Factory f) {}
}
=== r/Appender.java
package r;

public interface Appender {
    void apply(Method m, Factory f);
}
=== r/Record.java
package r;

public class Record extends Base implements Appender {
    void run(Method m, Factory f) {
        apply(m, f);
    }
}
"####,
        &[],
    );
}

// 인터페이스에서 찾은 것도 — 그 위 인터페이스에 타입만 다른 겹이름이 있으면 고르지 않는다.
#[test]
fn java_overload_between_interfaces_is_not_guessed() {
    check(
        r####"=== i/Source.java
package i;

public interface Source {
    void set(byte[] raw);
}
=== i/Target.java
package i;

public interface Target extends Source {
    void set(String text);
}
=== i/Base.java
package i;

public abstract class Base implements Target {}
=== i/Use.java
package i;

public class Use {
    Base make() { return null; }
    void run(byte[] raw) {
        make().set(raw);
    }
}
"####,
        &[],
    );
}

// 같은 꾸러미의 남의 안쪽 타입은 끝 이름만으로 안 보인다(java.io.InputStream 이다). 그 클래스를 이은 쪽에서는 보인다(네 대 아래에서도).
#[test]
fn java_nested_type_of_the_same_package_is_seen_only_when_inherited() {
    check(
        r####"=== w/Codec.java
package w;

public class Codec {
    public static class InputStream {
        public int read() { return 0; }
    }
}
=== w/Use.java
package w;

import java.io.*;

public class Use {
    void run(InputStream in) {
        in.read();
    }
}
=== w/Sub.java
package w;

public class Sub extends Codec {
    void run(InputStream in) {
        in.read();
    }
}
=== w/Deep.java
package w;

public class Deep extends D3 {
    void run(InputStream in) {
        in.read();
    }
}
=== w/D3.java
package w;

public class D3 extends D2 {}
=== w/D2.java
package w;

public class D2 extends D1 {}
=== w/D1.java
package w;

public class D1 extends Sub {}
"####,
        &["w/Deep.java:5 > w/Codec.java:5 read", "w/Sub.java:5 > w/Codec.java:5 read"],
    );
}

// Object 메서드의 이름이어도 인자 수가 다르면 인터페이스의 것이다(`boolean equals(T a, T b)` · `int hashCode(T o)`).
#[test]
fn java_interface_method_named_like_an_object_method() {
    check(
        r####"=== e/Eq.java
package e;

public interface Eq<T> {
    int hashCode(T obj);
    boolean equals(T a, T b);
}
=== e/AbstractEq.java
package e;

public abstract class AbstractEq<T> implements Eq<T> {}
=== e/Use.java
package e;

public class Use {
    AbstractEq<String> comparator;
    void f() {
        comparator.equals("a", "b");
        comparator.hashCode("a");
        comparator.hashCode();
    }
}
"####,
        &["e/Use.java:6 > e/Eq.java:5 equals", "e/Use.java:7 > e/Eq.java:4 hashCode"],
    );
}

// 이 파일에 선언이 안 보이는 이름(물려받은 필드)에 빌려 온 타입이 이 파일 자신을 가리키면 그 답을 믿지 않고 부모 쪽 길로 간다.
#[test]
fn java_inherited_field_does_not_borrow_the_own_class() {
    check(
        r####"=== f/Base.java
package f;

public class Base {
    public Base prototype;
    public String key() { return null; }
}
=== f/Local.java
package f;

public class Local extends Base {
    Local(Local prototype) {
        super();
    }
    public String key() {
        return this.prototype.key();
    }
}
"####,
        &["f/Local.java:8 > f/Base.java:5 key"],
    );
}
// 타입의 멤버는 그 타입과 저장소 안 조상이 선언한 것뿐이다 — 같은 파일 익명 클래스 몸의 것 · 이름만 같은 다른 타입의 것은 아니다.
// 조상이 저장소 밖이라 알 수 없으면 긋지 않는다(파일에 같은 이름 변수의 타입이 둘이라 예전에는 긋지 않던 자리).
#[test]
fn java_member_of_a_type_is_not_borrowed_from_its_anonymous_body_or_a_namesake() {
    check(
        r####"=== g/Listy.java
package g;

import java.util.List;

public abstract class Listy<E> extends Base implements List<E> {
    java.util.Iterator<E> walk() {
        return new Walker<E>() {
            protected E get(int index) { return null; }
        };
    }
    public E first() { return null; }
}
=== g/Base.java
package g;

public class Base {
    public void tail() { }
}
=== g/Walker.java
package g;

public abstract class Walker<E> implements java.util.Iterator<E> {
    protected abstract E get(int index);
}
=== h/List.java
package h;

public class List {
    public int size() { return 0; }
}
=== g/Use.java
package g;

public class Use {
    private Listy<String> ranges;
    static void other(Iterable<String> ranges) { }
    void f() {
        ranges.get(0);
        ranges.size();
        ranges.first();
        ranges.tail();
    }
}
"####,
        &["g/Listy.java:7 > g/Walker.java:3 Walker", "g/Use.java:9 > g/Listy.java:11 first", "g/Use.java:10 > g/Base.java:4 tail"],
    );
}
