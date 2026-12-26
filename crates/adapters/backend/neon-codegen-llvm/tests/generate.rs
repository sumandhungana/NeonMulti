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
    let array = r#"@"array.1.A.d" = private constant { i64, i64, [2 x i16] } { i64 0, i64 2, [2 x i16] [i16 1, i16 32767] }, align 8"#;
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
        format!(
            "%v2 = call ptr addrspace(1) @neon_allocate_object(i64 ptrtoint \
             (ptr getelementptr ({structure}, ptr null, i64 1) to i64), i64 0)"
        ),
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
    assert!(
        text.contains("icmp eq i32 %t3, 1\n") && text.contains("icmp eq i32 %t3, 2\n"),
        "{text}"
    );
    assert_eq!(text.matches("icmp eq i32").count(), 2, "{text}");
    // The cast to a supertype needs no check.
    assert!(!text.contains("trap"), "{text}");
}
