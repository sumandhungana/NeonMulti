//! Tests of the generated text. Whether it does the right thing when executed is
//! tested in `neon-cli`.

use neon_codegen_llvm::{CodegenError, generate};
use neon_nir::parse_module;

fn generate_text(source: &str) -> Result<String, CodegenError> {
    let module = parse_module(source).unwrap_or_else(|error| panic!("{error}"));
    generate(&module)
}

/// The generated definitions, without the declarations in front of them.
fn definitions(source: &str) -> String {
    let text = generate_text(source).unwrap_or_else(|error| panic!("{error}"));
    let start = text.find("\ndefine ").expect("a function is defined");
    text[start + 1..].to_owned()
}

#[test]
fn guards_signed_division() {
    let source = "module m\nfunction @f(%a: i32, %b: i32) -> i32 {\nentry:\n\
                  %c = sdiv %a, %b\nreturn %c\n}\n";
    assert_eq!(
        definitions(source),
        r#"define internal i32 @"neon.f"(i32 %v0, i32 %v1) {
entry:
  br label %bb0
bb0:
  %t1 = icmp eq i32 %v1, 0
  br i1 %t1, label %trap, label %ok2
ok2:
  %t3 = icmp eq i32 %v1, -1
  %t4 = select i1 %t3, i32 1, i32 %v1
  %t5 = sdiv i32 %v0, %t4
  %t6 = sub i32 0, %v0
  %v2 = select i1 %t3, i32 %t6, i32 %t5
  ret i32 %v2
trap:
  call void @llvm.trap()
  unreachable
}
"#
    );
}

#[test]
fn turns_block_parameters_into_phis() {
    let source = "module m\nfunction @f(%c: bool) -> i8 {\nentry:\n%x = const.i8 1\n\
                  %y = const.i8 2\nbranch %c, end(%x), end(%y)\nend(%z: i8):\nreturn %z\n}\n";
    assert_eq!(
        definitions(source),
        r#"define internal i8 @"neon.f"(i1 %v0) {
entry:
  br label %bb0
bb0:
  br i1 %v0, label %bb1, label %bb0.else
bb0.else:
  br label %bb1
bb1:
  %v3 = phi i8 [ 1, %bb0 ], [ 2, %bb0.else ]
  ret i8 %v3
}
"#
    );
}

#[test]
fn escapes_names_and_data() {
    let source = "module m\ndata &\"a \\\"b\" = \"x\\u{a}\\\\\"\nfunction @\"f\\u{e9}\"() -> ptr {\n\
                  entry:\n%p = data_address &\"a \\\"b\"\nreturn %p\n}\n";
    let text = generate_text(source).unwrap();
    let data = r#"@"data.a \22b" = private unnamed_addr constant [3 x i8] c"x\0A\5C""#;
    assert!(text.contains(data), "{text}");
    assert!(
        text.contains(r#"define internal ptr @"neon.f\C3\A9"()"#),
        "{text}"
    );
    assert!(text.contains(r#"ret ptr @"data.a \22b""#), "{text}");
}

#[test]
fn rejects_what_it_cannot_compile() {
    let unsupported = |source: &str| {
        let result = generate_text(source);
        assert!(
            matches!(result, Err(CodegenError::Unsupported { .. })),
            "{result:?}"
        );
    };
    unsupported("module m\nexternal function @f(i8) -> void\n");
    unsupported("module m\nexternal function @llvm.trap() -> void\n");

    let main = "module m\nfunction @main() -> void {\nentry:\nreturn\n}\n";
    assert_eq!(generate_text(main), Err(CodegenError::InvalidMain));
    for function in [
        "neon_unknown() -> void",
        "neon_flush(i32) -> void",
        "neon_flush() -> i32",
    ] {
        let source = format!("module m\nruntime function @{function}\n");
        let result = generate_text(&source);
        assert!(
            matches!(result, Err(CodegenError::InvalidRuntimeFunction(_))),
            "{result:?}"
        );
    }
    let invalid = "module m\nfunction @f() -> i32 {\nentry:\nreturn\n}\n";
    assert!(matches!(
        generate_text(invalid),
        Err(CodegenError::Invalid(_))
    ));
}

#[test]
fn checks_array_accesses() {
    let source = "module m\ntype $A = array i16\nfunction @f(%a: ref $A, %i: i64) -> i16 {\n\
                  entry:\n%x = array_get %a, %i\nreturn %x\n}\n";
    assert_eq!(
        definitions(source),
        r#"define internal i16 @"neon.f"(ptr addrspace(1) %v0, i64 %v1) {
entry:
  br label %bb0
bb0:
  %t1 = icmp eq ptr addrspace(1) %v0, null
  br i1 %t1, label %trap, label %ok2
ok2:
  %t3 = getelementptr inbounds i8, ptr addrspace(1) %v0, i64 8
  %t4 = load i64, ptr addrspace(1) %t3
  %t5 = icmp uge i64 %v1, %t4
  br i1 %t5, label %trap, label %ok6
ok6:
  %t7 = getelementptr inbounds i8, ptr addrspace(1) %v0, i64 16
  %t8 = getelementptr inbounds i16, ptr addrspace(1) %t7, i64 %v1
  %v2 = load i16, ptr addrspace(1) %t8
  ret i16 %v2
trap:
  call void @llvm.trap()
  unreachable
}
"#
    );
}

#[test]
fn lays_out_constant_arrays_like_others() {
    let source = "module m\ntype $A = array i16\ndata &d = hex \"0100ff7f\"\n\
                  function @f() -> ref $A {\nentry:\n%x = data_array $A, &d\nreturn %x\n}\n";
    let text = generate_text(source).unwrap();
    let array = r#"@"array.1.A.d" = private constant { i64, i64, [2 x i16] } { i64 4294967296, i64 2, [2 x i16] [i16 1, i16 32767] }, align 8"#;
    assert!(text.contains(array), "{text}");
    let result = r#"ret ptr addrspace(1) addrspacecast (ptr @"array.1.A.d" to ptr addrspace(1))"#;
    assert!(text.contains(result), "{text}");
}

#[test]
fn accesses_fields_after_the_header() {
    let source = "module m\ntype $T = object { a: bool, b: f64, c: ref $T }\n\
                  function @f(%t: ref $T, %d: f64) -> ref $T {\nentry:\n%n = new_object $T\n\
                  set_field %n, b, %d\n%c = get_field %t, c\nreturn %c\n}\n";
    let text = definitions(source);
    let structure = "{ i64, i1, double, ptr addrspace(1) }";
    for expected in [
        // The size of the structure, including what aligns `b`.
        "call ptr addrspace(1) @neon_allocate_object(i64 32, i64 0)".to_owned(),
        format!("getelementptr inbounds {structure}, ptr addrspace(1) %v2, i32 0, i32 2"),
        format!("getelementptr inbounds {structure}, ptr addrspace(1) %v0, i32 0, i32 3"),
        "icmp eq ptr addrspace(1) %v0, null".to_owned(),
    ] {
        assert!(text.contains(&expected), "{expected}\n{text}");
    }
}

#[test]
fn tests_types_by_listing_the_subtypes() {
    let source = "module m\ntype $A = object {}\ntype $B = object {} extends $A\n\
                  type $C = object {} extends $B\ntype $D = object {}\n\
                  function @f(%a: ref $A, %b: ref $B) -> bool {\nentry:\n\
                  %x = cast $A, %b\n%y = instance_of $B, %a\nreturn %y\n}\n";
    let text = definitions(source);
    // `$B` and `$C` follow each other.
    let range = "%t4 = sub i32 %t3, 1\n  %t5 = icmp ult i32 %t4, 2\n";
    assert!(text.contains(range), "{text}");
    // The cast to a supertype needs no check.
    assert!(!text.contains("trap"), "{text}");
}

#[test]
fn lists_subtypes_that_do_not_follow_each_other() {
    let source = "module m\ntype $A = object {}\ntype $B = object {} extends $A\n\
                  type $C = object {}\ntype $D = object {} extends $B\n\
                  function @f(%c: ref $C) -> bool {\nentry:\n\
                  %y = instance_of $A, %c\nreturn %y\n}\n";
    let text = definitions(source);
    assert!(text.contains("icmp ult i32 %t4, 2\n"), "{text}");
    assert!(text.contains("icmp eq i32 %t3, 3\n"), "{text}");
}

/// How often the generated code of a function compares its first parameter with null.
fn null_checks(blocks: &str) -> usize {
    let source = format!("{NODE}function @f(%a: ref $N, %c: bool) -> void {{\n{blocks}}}\n");
    let text = definitions(&source);
    text.matches("icmp eq ptr addrspace(1) %v0, null").count()
}

#[test]
fn checks_references_only_once_on_the_way() {
    let get = "get_field %a, next\n";
    let once = format!("entry:\n%x = {get}%y = {get}jump b\nb:\n%z = {get}return\n");
    assert_eq!(null_checks(&once), 1);
    // A comparison with null counts as well, where it says that there is an object.
    let compared = |predicate: &str| {
        null_checks(&format!(
            "entry:\n%n = const.ref $N null\n%t = icmp.{predicate} %a, %n\n\
             branch %t, b, c\nb:\n%x = {get}return\nc:\nreturn\n"
        ))
    };
    assert_eq!(compared("ne"), 0);
    // The comparison itself and the check.
    assert_eq!(compared("eq"), 2);
}

#[test]
fn checks_references_again_where_paths_meet() {
    let get = "get_field %a, next\n";
    // Only one of the ways to `d` has a check, and `c` is not on the way of `b`.
    let blocks = format!(
        "entry:\nbranch %c, b, c\nb:\n%x = {get}jump d\nc:\njump d\nd:\n%y = {get}return\n"
    );
    assert_eq!(null_checks(&blocks), 2);
    let blocks = format!("entry:\nbranch %c, b, c\nb:\n%x = {get}return\nc:\n%y = {get}return\n");
    assert_eq!(null_checks(&blocks), 2);
    // Both targets of the comparison are the same block.
    let blocks = format!(
        "entry:\n%n = const.ref $N null\n%t = icmp.ne %a, %n\nbranch %t, b, b\nb:\n\
         %x = {get}return\n"
    );
    assert_eq!(null_checks(&blocks), 1);
    // Blocks that are never reached lead to each other.
    let blocks = format!("entry:\nreturn\nb:\n%x = {get}jump c\nc:\n%y = {get}jump b\n");
    assert!(null_checks(&blocks) >= 1);
}

/// What the generated code writes to the stack of references, and to the address of its end.
fn root_lines(source: &str) -> Vec<String> {
    let text = definitions(source);
    let lines = text.lines().map(str::trim);
    let is_root = |line: &&str| line.starts_with("store") && line.contains("%root");
    lines.filter(is_root).map(str::to_owned).collect()
}

const NODE: &str = "module m\ntype $N = object { next: ref $N }\n";

#[test]
fn keeps_references_that_are_needed_after_a_call_that_can_collect() {
    let source = format!(
        "{NODE}function @f(%a: ref $N, %b: ref $N) -> ref $N {{\nentry:\n\
         %c = new_object $N\nset_field %c, next, %a\nreturn %c\n}}\n"
    );
    // `b` is not needed, and `c` is not needed after another call.
    assert_eq!(
        definitions(&source),
        r#"define internal ptr addrspace(1) @"neon.f"(ptr addrspace(1) %v0, ptr addrspace(1) %v1) {
entry:
  %roots = load ptr, ptr @neon_root_top
  %roots.end = getelementptr inbounds i8, ptr %roots, i64 8
  %roots.full = icmp ugt ptr %roots.end, getelementptr inbounds (i8, ptr @neon_roots, i64 16777088)
  br i1 %roots.full, label %overflow, label %enter, !prof !0
overflow:
  call void @neon_overflow()
  unreachable
enter:
  %root0 = getelementptr inbounds i8, ptr %roots, i64 0
  store ptr addrspace(1) %v0, ptr %root0
  store ptr %roots.end, ptr @neon_root_top
  br label %bb0
bb0:
  %t1 = load ptr addrspace(1), ptr getelementptr inbounds (i8, ptr @neon_unused, i64 16)
  %t2 = load ptr addrspace(1), ptr getelementptr inbounds (i8, ptr @neon_unused, i64 24)
  %t3 = icmp eq ptr addrspace(1) %t1, %t2
  br i1 %t3, label %call4, label %place4, !prof !0
place4:
  %t5 = getelementptr inbounds i8, ptr addrspace(1) %t1, i64 16
  store ptr addrspace(1) %t5, ptr getelementptr inbounds (i8, ptr @neon_unused, i64 16)
  store i64 0, ptr addrspace(1) %t1
  br label %new4
call4:
  %t6 = call ptr addrspace(1) @neon_allocate_object(i64 16, i64 0)
  br label %new4
new4:
  %v2 = phi ptr addrspace(1) [ %t1, %place4 ], [ %t6, %call4 ]
  %t7 = getelementptr inbounds { i64, ptr addrspace(1) }, ptr addrspace(1) %v2, i32 0, i32 1
  store ptr addrspace(1) %v0, ptr addrspace(1) %t7
  store ptr %roots, ptr @neon_root_top
  ret ptr addrspace(1) %v2
}
"#
    );
}

#[test]
fn functions_that_cannot_collect_keep_nothing() {
    let source = format!(
        "{NODE}function @leaf(%a: ref $N) -> ref $N {{\nentry:\n\
         %b = get_field %a, next\nreturn %b\n}}\n\
         function @f(%a: ref $N) -> ref $N {{\nentry:\n\
         %b = call @leaf(%a)\nreturn %a\n}}\n"
    );
    assert_eq!(root_lines(&source), [""; 0]);
}

#[test]
fn references_share_slots_unless_they_are_needed_at_the_same_time() {
    let source = format!(
        "{NODE}function @make() -> void {{\nentry:\n%n = new_object $N\nreturn\n}}\n\
         function @f() -> ref $N {{\nentry:\n\
         %a = new_object $N\ncall @make()\n%x = get_field %a, next\n\
         %b = new_object $N\ncall @make()\n\
         %c = new_object $N\nset_field %c, next, %b\nreturn %c\n}}\n"
    );
    assert_eq!(
        root_lines(&source),
        [
            "store ptr addrspace(1) null, ptr %root0",
            "store ptr %roots.end, ptr @neon_root_top",
            "store ptr addrspace(1) %v0, ptr %root0",
            // `a` is not needed any more, so the next call must be able to free it.
            "store ptr addrspace(1) null, ptr %root0",
            "store ptr addrspace(1) %v2, ptr %root0",
            "store ptr %roots, ptr @neon_root_top",
        ]
    );
}

#[test]
fn keeps_references_that_change_in_a_loop() {
    let source = format!(
        "{NODE}function @f(%go: bool) -> ref $N {{\nentry:\n%z = const.ref $N null\n\
         jump loop(%z)\nloop(%p: ref $N):\n%c = new_object $N\nset_field %c, next, %p\n\
         branch %go, loop(%c), end\nend:\nreturn %c\n}}\n"
    );
    // The parameter of the block is needed after the call, the new object is not.
    assert_eq!(
        root_lines(&source),
        [
            "store ptr addrspace(1) null, ptr %root0",
            "store ptr %roots.end, ptr @neon_root_top",
            "store ptr addrspace(1) %v2, ptr %root0",
            "store ptr %roots, ptr @neon_root_top",
        ]
    );
}

#[test]
fn keeps_arguments_of_the_runtime_during_calls() {
    let source = "module m\ntype $S = array i16\n\
                  runtime function @neon_java_join(ref $S, ref $S) -> ref $S\n\
                  runtime function @neon_java_is_number(ref $S) -> i32\n\
                  function @f(%a: ref $S, %b: ref $S) -> i32 {\nentry:\n\
                  %c = runtime_call @neon_java_join(%a, %b)\n\
                  %d = runtime_call @neon_java_is_number(%c)\nreturn %d\n}\n";
    // They are not used afterwards, but the runtime reads them after it creates the result.
    assert_eq!(
        root_lines(source),
        [
            "store ptr addrspace(1) %v0, ptr %root0",
            "store ptr addrspace(1) %v1, ptr %root1",
            "store ptr %roots.end, ptr @neon_root_top",
            "store ptr %roots, ptr @neon_root_top",
        ]
    );
}

#[test]
fn tells_the_collector_where_references_are() {
    let source = "module m\ntype $N = object { value: i32, next: ref $N, other: ref $A }\n\
                  type $A = array ref $N\ntype $B = array i8\n\
                  global !first = const.ref $N null\nglobal !count = const.i32 0\n\
                  function @main() -> i32 {\nentry:\n%z = const.i32 0\nreturn %z\n}\n";
    let text = generate_text(source).unwrap();
    let line = |start: &str| text.lines().find(|line| line.trim().starts_with(start));
    let structure = "{ i64, i32, ptr addrspace(1), ptr addrspace(1) }";
    let offset = |i: u8| {
        format!("i64 ptrtoint (ptr getelementptr ({structure}, ptr null, i32 0, i32 {i}) to i64)")
    };
    assert_eq!(
        line("@\"references.0\"").unwrap(),
        format!(
            "@\"references.0\" = private constant [2 x i64] [{}, {}]",
            offset(2),
            offset(3)
        )
    );
    assert_eq!(
        line("@heap.types").unwrap(),
        "@heap.types = private constant [3 x { i64, i64, ptr }] [\
         { i64, i64, ptr } { i64 0, i64 2, ptr @\"references.0\" }, \
         { i64, i64, ptr } { i64 2, i64 0, ptr null }, \
         { i64, i64, ptr } { i64 1, i64 0, ptr null }]"
    );
    assert_eq!(
        line("@heap.globals").unwrap(),
        "@heap.globals = private constant [1 x ptr] [ptr @\"global.first\"]"
    );
    assert_eq!(
        line("call void @neon_start").unwrap().trim(),
        "call void @neon_start(ptr @heap.types, i64 3, ptr @heap.globals, i64 1, ptr null)"
    );
}

/// A function that only creates an object when it ends with an exception, and one that calls it.
const FAILS: &str = "module m\ntype $N = object { next: ref $N }\n\
    global !failure = const.ref $N null\n\
    function @fail(%no: bool) -> void {\nentry:\nbranch %no, end, throw\nthrow:\n\
    %e = new_object $N\nset_global !failure, %e\njump end\nend:\nreturn\n}\n";

#[test]
fn functions_that_collect_with_an_exception_need_less() {
    // `a` is only needed if there is no exception, `b` only if there is one.
    let source = format!(
        "{FAILS}function @f(%no: bool, %a: ref $N, %b: ref $N) -> ref $N {{\nentry:\n\
         call @fail(%no)\n%e = get_global !failure\n%z = const.ref $N null\n\
         %is = icmp.ne %e, %z\nbranch %is, caught, next\n\
         caught:\nreturn %b\nnext:\nreturn %a\n}}\n"
    );
    let expected = [
        "store ptr addrspace(1) %v2, ptr %root0",
        "store ptr %roots.end, ptr @neon_root_top",
        "store ptr %roots, ptr @neon_root_top",
        "store ptr %roots, ptr @neon_root_top",
    ];
    assert_eq!(root_lines(&source), expected);
    // The same is true for functions that pass on the exception.
    let source = source.replace("@f(", "@g(").replace(
        "function @g(",
        "function @pass(%no: bool) -> void {\nentry:\ncall @fail(%no)\nreturn\n}\nfunction @g(",
    );
    let source = source.replace(
        "%b: ref $N) -> ref $N {\nentry:\ncall @fail",
        "%b: ref $N) -> ref $N {\nentry:\ncall @pass",
    );
    assert_eq!(root_lines(&source), expected);
}

#[test]
fn functions_that_collect_without_an_exception_need_all() {
    let caller = "function @f(%no: bool, %a: ref $N) -> ref $N {\nentry:\n\
                  call @callee(%no)\n%e = get_global !failure\n%z = const.ref $N null\n\
                  %is = icmp.ne %e, %z\nbranch %is, caught, next\n\
                  caught:\nreturn %z\nnext:\nreturn %a\n}\n";
    let is_kept = |callee: &str| {
        let source = format!("{FAILS}{callee}{caller}");
        root_lines(&source).contains(&"store ptr addrspace(1) %v1, ptr %root0".to_owned())
    };
    let callee = "function @callee(%no: bool) -> void {\nentry:\n";
    assert!(!is_kept(&format!("{callee}call @fail(%no)\nreturn\n}}\n")));
    // It handles the exception.
    assert!(is_kept(&format!(
        "{callee}call @fail(%no)\n%z = const.ref $N null\nset_global !failure, %z\nreturn\n}}\n"
    )));
    // Another function could do that.
    assert!(is_kept(&format!(
        "function @other() -> void {{\nentry:\n%z = const.ref $N null\nset_global !failure, %z\n\
         return\n}}\n{callee}call @fail(%no)\ncall @other()\nreturn\n}}\n"
    )));
    // It creates an object in any case.
    assert!(is_kept(&format!(
        "{callee}%n = new_object $N\ncall @fail(%no)\nreturn\n}}\n"
    )));
    // The exception may be null.
    assert!(is_kept(&format!(
        "{callee}%n = new_object $N\n%x = get_field %n, next\nset_global !failure, %x\nreturn\n}}\n"
    )));
}

#[test]
fn passes_on_what_threads_run_and_checks_whose_turn_it_is() {
    let source = "module m\ntype $N = object {}\n\
                  runtime function @neon_pause_requested() -> i32\n\
                  function @\"<thread>\"() -> void {\nentry:\nreturn\n}\n\
                  function @main() -> i32 {\nentry:\n\
                  %p = runtime_call @neon_pause_requested()\nreturn %p\n}\n";
    let text = definitions(source);
    let entry = "i64 0, ptr @\"neon.<thread>\")";
    assert!(text.contains(entry), "{text}");
    let check = "%v0 = load atomic i32, ptr @neon_pause_flag monotonic, align 4";
    assert!(text.contains(check), "{text}");
}
