use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use proc_macro2::Span;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    AttrStyle, Attribute, BinOp, Expr, ExprBinary, ExprCast, ExprIndex, ExprMethodCall, ExprPath,
    ExprRange, File, ItemStatic, Lit, Local, Macro, Meta, StaticMutability, Type, TypePath,
    UseTree,
};

const FORBIDDEN_SYNC_INTERIOR_TYPES: &[&str] = &[
    "AtomicBool",
    "AtomicI8",
    "AtomicI16",
    "AtomicI32",
    "AtomicI64",
    "AtomicIsize",
    "AtomicU8",
    "AtomicU16",
    "AtomicU32",
    "AtomicU64",
    "AtomicUsize",
    "AtomicPtr",
    "Mutex",
    "RwLock",
    "Once",
    "OnceLock",
    "LazyLock",
    "UnsafeCell",
    "SyncUnsafeCell",
    "Cell",
    "RefCell",
];

const FORBIDDEN_NONDETERMINISTIC_COLLECTIONS: &[&str] =
    &["HashMap", "HashSet", "RandomState", "DefaultHasher"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeterminismViolationKind {
    MissingNoStdOnCrateRoot,
    MissingForbidUnsafeOnCrateRoot,
    ForbiddenAllowUnsafeAttr,
    ForbiddenFloatTypeOrPath,
    ForbiddenFloatLiteral,
    ForbiddenIsizeTypeOrLiteral,
    ForbiddenUsizeTypeOrCast,
    ForbiddenUsizeArithmetic,
    ForbiddenHashMapOrStdPath,
    ForbiddenInteriorMutableOrStaticMut,
    ForbiddenRawPointerComparisonOrCast,
}

#[derive(Clone, Debug)]
pub struct DeterminismViolation {
    pub file: String,
    pub line: usize,
    pub kind: DeterminismViolationKind,
    pub detail: String,
}

pub fn run(workspace_root: &Path, self_test: bool) -> Result<String, String> {
    if self_test {
        return run_self_tests();
    }

    let mut files_checked: u32 = 0;
    let mut violations: Vec<DeterminismViolation> = Vec::new();

    for (crate_rel, lib_rel) in [
        (
            "crates/wire_protocol/src",
            "crates/wire_protocol/src/lib.rs",
        ),
        ("crates/core_sim/src", "crates/core_sim/src/lib.rs"),
    ] {
        let src_dir = workspace_root.join(crate_rel);
        if !src_dir.is_dir() {
            return Err(format!("missing required crate directory: {crate_rel}"));
        }
        let mut rs_files = Vec::new();
        collect_rs_files(workspace_root, &src_dir, &mut rs_files)?;
        for (rel_path, full_path) in rs_files {
            let src = fs::read_to_string(&full_path)
                .map_err(|e| format!("failed to read {}: {e}", full_path.display()))?;
            let is_crate_root = rel_path == lib_rel;
            let file_violations = audit_rust_source(&rel_path, &src, is_crate_root)?;
            violations.extend(file_violations);
            files_checked += 1;
        }
    }

    if !violations.is_empty() {
        let mut out = String::new();
        for v in &violations {
            out.push_str(&format!(
                "  - {}:{} [{:?}] {}\n",
                v.file, v.line, v.kind, v.detail
            ));
        }
        return Err(out);
    }

    Ok(format!(
        "syn AST verified {files_checked} deterministic source files across wire_protocol & core_sim (0 FP, 0 HashMap, 0 global state)"
    ))
}

fn collect_rs_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, std::path::PathBuf)>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(root, &path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

pub fn audit_rust_source(
    file_label: &str,
    source: &str,
    is_crate_root: bool,
) -> Result<Vec<DeterminismViolation>, String> {
    let syntax: File =
        syn::parse_file(source).map_err(|e| format!("syn failed to parse '{file_label}': {e}"))?;

    let mut visitor = DeterminismAstVisitor {
        file_label: file_label.to_string(),
        permitted_usize_cast_spans: BTreeSet::new(),
        violations: Vec::new(),
    };

    if is_crate_root {
        let mut has_no_std = false;
        let mut has_forbid_unsafe = false;
        for attr in &syntax.attrs {
            if matches!(attr.style, AttrStyle::Inner(_)) {
                if attr_matches_ident(attr, "no_std") {
                    has_no_std = true;
                }
                if attr_matches_nested_ident(attr, "forbid", "unsafe_code") {
                    has_forbid_unsafe = true;
                }
            }
        }
        if !has_no_std {
            visitor.push_violation(
                Span::call_site(),
                DeterminismViolationKind::MissingNoStdOnCrateRoot,
                "crate root is missing mandatory `#![no_std]` attribute",
            );
        }
        if !has_forbid_unsafe {
            visitor.push_violation(
                Span::call_site(),
                DeterminismViolationKind::MissingForbidUnsafeOnCrateRoot,
                "crate root is missing mandatory `#![forbid(unsafe_code)]` attribute",
            );
        }
    }

    visitor.visit_file(&syntax);
    Ok(visitor.violations)
}

fn attr_matches_ident(attr: &Attribute, expected: &str) -> bool {
    matches!(&attr.meta, Meta::Path(p) if p.is_ident(expected))
}

fn attr_matches_nested_ident(attr: &Attribute, outer: &str, inner: &str) -> bool {
    if let Meta::List(list) = &attr.meta
        && list.path.is_ident(outer)
    {
        return list
            .tokens
            .to_string()
            .split(',')
            .any(|tok| tok.trim() == inner);
    }
    false
}

fn span_key(span: Span) -> (usize, usize, usize, usize) {
    let s = span.start();
    let e = span.end();
    (s.line, s.column, e.line, e.column)
}

fn is_usize_type(ty: &Type) -> bool {
    if let Type::Path(tp) = ty
        && tp.qself.is_none()
        && let Some(last) = tp.path.segments.last()
    {
        return last.ident == "usize";
    }
    false
}

fn unwrap_paren(mut expr: &Expr) -> &Expr {
    while let Expr::Paren(p) = expr {
        expr = &p.expr;
    }
    expr
}

fn is_un_narrowed_len_or_usize_cast(expr: &Expr) -> bool {
    let inner = unwrap_paren(expr);
    match inner {
        Expr::MethodCall(mc) => mc.method == "len" && mc.args.is_empty(),
        Expr::Cast(cast) => is_usize_type(&cast.ty),
        _ => false,
    }
}

struct DeterminismAstVisitor {
    file_label: String,
    permitted_usize_cast_spans: BTreeSet<(usize, usize, usize, usize)>,
    violations: Vec<DeterminismViolation>,
}

impl DeterminismAstVisitor {
    fn push_violation(
        &mut self,
        span: Span,
        kind: DeterminismViolationKind,
        detail: impl Into<String>,
    ) {
        self.violations.push(DeterminismViolation {
            file: self.file_label.clone(),
            line: span.start().line,
            kind,
            detail: detail.into(),
        });
    }

    fn allow_index_expr_usize_casts(&mut self, index_expr: &Expr) {
        let unwrapped = unwrap_paren(index_expr);
        match unwrapped {
            Expr::Cast(cast) if is_usize_type(&cast.ty) => {
                self.permitted_usize_cast_spans
                    .insert(span_key(cast.ty.span()));
            }
            Expr::Range(ExprRange { start, end, .. }) => {
                if let Some(s) = start
                    && let Expr::Cast(cast) = unwrap_paren(s)
                    && is_usize_type(&cast.ty)
                {
                    self.permitted_usize_cast_spans
                        .insert(span_key(cast.ty.span()));
                }
                if let Some(e) = end
                    && let Expr::Cast(cast) = unwrap_paren(e)
                    && is_usize_type(&cast.ty)
                {
                    self.permitted_usize_cast_spans
                        .insert(span_key(cast.ty.span()));
                }
            }
            _ => {}
        }
    }

    fn inspect_path_segments<'a>(
        &mut self,
        segments: impl Iterator<Item = (&'a syn::Ident, Span)>,
    ) {
        let collected: Vec<(&syn::Ident, Span)> = segments.collect();
        if let Some((first_id, first_span)) = collected.first()
            && *first_id == "std"
        {
            self.push_violation(
                *first_span,
                DeterminismViolationKind::ForbiddenHashMapOrStdPath,
                "forbidden `std::` path in #![no_std] deterministic crate",
            );
        }

        // Check `core::ptr::eq` / `ptr::addr_eq`
        for window in collected.windows(2) {
            if window[0].0 == "ptr" && (window[1].0 == "eq" || window[1].0 == "addr_eq") {
                self.push_violation(
                    window[1].1,
                    DeterminismViolationKind::ForbiddenRawPointerComparisonOrCast,
                    format!(
                        "forbidden pointer-address comparison `ptr::{}`",
                        window[1].0
                    ),
                );
            }
        }

        for (ident, sp) in collected {
            let s = ident.to_string();
            if s == "f32" || s == "f64" {
                self.push_violation(
                    sp,
                    DeterminismViolationKind::ForbiddenFloatTypeOrPath,
                    format!("forbidden floating-point identifier `{s}`"),
                );
            } else if s == "isize" {
                self.push_violation(
                    sp,
                    DeterminismViolationKind::ForbiddenIsizeTypeOrLiteral,
                    "forbidden pointer-sized `isize` (use explicit i32/i64)",
                );
            } else if s == "usize" && !self.permitted_usize_cast_spans.contains(&span_key(sp)) {
                self.push_violation(
                    sp,
                    DeterminismViolationKind::ForbiddenUsizeTypeOrCast,
                    "forbidden `usize` outside slice indexing/slicing/.get(...) (use explicit u32/u64)",
                );
            } else if FORBIDDEN_NONDETERMINISTIC_COLLECTIONS.contains(&s.as_str()) {
                self.push_violation(
                    sp,
                    DeterminismViolationKind::ForbiddenHashMapOrStdPath,
                    format!("forbidden non-deterministic collection/hasher `{s}` (use BTreeMap/BTreeSet)"),
                );
            } else if FORBIDDEN_SYNC_INTERIOR_TYPES.contains(&s.as_str()) {
                self.push_violation(
                    sp,
                    DeterminismViolationKind::ForbiddenInteriorMutableOrStaticMut,
                    format!("forbidden interior-mutable or concurrency primitive `{s}`"),
                );
            }
        }
    }
}

impl<'ast> Visit<'ast> for DeterminismAstVisitor {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if attr_matches_nested_ident(attr, "allow", "unsafe_code") {
            self.push_violation(
                attr.span(),
                DeterminismViolationKind::ForbiddenAllowUnsafeAttr,
                "forbidden `#[allow(unsafe_code)]` attribute",
            );
        }
        visit::visit_attribute(self, attr);
    }

    fn visit_item_static(&mut self, i: &'ast ItemStatic) {
        if matches!(i.mutability, StaticMutability::Mut(_)) {
            self.push_violation(
                i.span(),
                DeterminismViolationKind::ForbiddenInteriorMutableOrStaticMut,
                "forbidden `static mut` global state",
            );
        }
        visit::visit_item_static(self, i);
    }

    fn visit_local(&mut self, local: &'ast Local) {
        visit::visit_local(self, local);
    }

    fn visit_use_tree(&mut self, tree: &'ast UseTree) {
        match tree {
            UseTree::Path(p) => {
                self.inspect_path_segments(std::iter::once((&p.ident, p.ident.span())));
            }
            UseTree::Name(n) => {
                self.inspect_path_segments(std::iter::once((&n.ident, n.ident.span())));
            }
            UseTree::Rename(r) => {
                self.inspect_path_segments(std::iter::once((&r.ident, r.ident.span())));
            }
            _ => {}
        }
        visit::visit_use_tree(self, tree);
    }

    fn visit_type(&mut self, ty: &'ast Type) {
        if let Type::Ptr(ptr_ty) = ty {
            self.push_violation(
                ptr_ty.span(),
                DeterminismViolationKind::ForbiddenRawPointerComparisonOrCast,
                "forbidden raw pointer type `*const T` / `*mut T`",
            );
        }
        visit::visit_type(self, ty);
    }

    fn visit_type_path(&mut self, tp: &'ast TypePath) {
        self.inspect_path_segments(
            tp.path
                .segments
                .iter()
                .map(|seg| (&seg.ident, seg.ident.span())),
        );
        visit::visit_type_path(self, tp);
    }

    fn visit_expr_path(&mut self, ep: &'ast ExprPath) {
        self.inspect_path_segments(
            ep.path
                .segments
                .iter()
                .map(|seg| (&seg.ident, seg.ident.span())),
        );
        visit::visit_expr_path(self, ep);
    }

    fn visit_expr_index(&mut self, idx: &'ast ExprIndex) {
        self.allow_index_expr_usize_casts(&idx.index);
        visit::visit_expr_index(self, idx);
    }

    fn visit_expr_method_call(&mut self, mc: &'ast ExprMethodCall) {
        let m_name = mc.method.to_string();
        if (m_name == "get" || m_name == "get_mut") && mc.args.len() == 1 {
            self.allow_index_expr_usize_casts(&mc.args[0]);
        }
        if m_name == "as_ptr" || m_name == "as_mut_ptr" {
            self.push_violation(
                mc.method.span(),
                DeterminismViolationKind::ForbiddenRawPointerComparisonOrCast,
                format!("forbidden raw pointer address extraction `.{m_name}()`"),
            );
        }
        visit::visit_expr_method_call(self, mc);
    }

    fn visit_expr_cast(&mut self, cast: &'ast ExprCast) {
        if matches!(&*cast.ty, Type::Ptr(_)) {
            self.push_violation(
                cast.span(),
                DeterminismViolationKind::ForbiddenRawPointerComparisonOrCast,
                "forbidden cast to raw pointer",
            );
        }
        visit::visit_expr_cast(self, cast);
    }

    fn visit_expr_binary(&mut self, bin: &'ast ExprBinary) {
        let is_arith_or_bit_op = matches!(
            bin.op,
            BinOp::Add(_)
                | BinOp::Sub(_)
                | BinOp::Mul(_)
                | BinOp::Div(_)
                | BinOp::Rem(_)
                | BinOp::BitXor(_)
                | BinOp::BitAnd(_)
                | BinOp::BitOr(_)
                | BinOp::Shl(_)
                | BinOp::Shr(_)
                | BinOp::AddAssign(_)
                | BinOp::SubAssign(_)
                | BinOp::MulAssign(_)
                | BinOp::DivAssign(_)
                | BinOp::RemAssign(_)
                | BinOp::BitXorAssign(_)
                | BinOp::BitAndAssign(_)
                | BinOp::BitOrAssign(_)
                | BinOp::ShlAssign(_)
                | BinOp::ShrAssign(_)
        );
        if is_arith_or_bit_op
            && (is_un_narrowed_len_or_usize_cast(&bin.left)
                || is_un_narrowed_len_or_usize_cast(&bin.right))
        {
            self.push_violation(
                bin.span(),
                DeterminismViolationKind::ForbiddenUsizeArithmetic,
                "forbidden `usize` / un-narrowed `.len()` operand in arithmetic/bitwise/shift expression (narrow via `.len() as u32` first)",
            );
        }
        visit::visit_expr_binary(self, bin);
    }

    fn visit_lit(&mut self, lit: &'ast Lit) {
        match lit {
            Lit::Float(fl) => {
                self.push_violation(
                    fl.span(),
                    DeterminismViolationKind::ForbiddenFloatLiteral,
                    format!("forbidden floating-point literal `{fl}`"),
                );
            }
            Lit::Int(il) => {
                let suffix = il.suffix();
                if suffix == "f32" || suffix == "f64" {
                    self.push_violation(
                        il.span(),
                        DeterminismViolationKind::ForbiddenFloatLiteral,
                        format!("forbidden float-suffixed literal `{il}`"),
                    );
                } else if suffix == "isize" {
                    self.push_violation(
                        il.span(),
                        DeterminismViolationKind::ForbiddenIsizeTypeOrLiteral,
                        format!("forbidden `isize` literal `{il}`"),
                    );
                } else if suffix == "usize" {
                    self.push_violation(
                        il.span(),
                        DeterminismViolationKind::ForbiddenUsizeTypeOrCast,
                        format!(
                            "forbidden `usize` literal `{il}` (use explicit fixed-width u32/u64)"
                        ),
                    );
                }
            }
            _ => {}
        }
        visit::visit_lit(self, lit);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        if let Some(last) = mac.path.segments.last()
            && last.ident == "thread_local"
        {
            self.push_violation(
                last.ident.span(),
                DeterminismViolationKind::ForbiddenInteriorMutableOrStaticMut,
                "forbidden `thread_local!` macro in deterministic crate",
            );
        }
        visit::visit_macro(self, mac);
    }
}

fn assert_ast_probe(
    name: &str,
    code: &str,
    is_root: bool,
    expected: DeterminismViolationKind,
) -> Result<(), String> {
    let violations = audit_rust_source(name, code, is_root)?;
    if violations.iter().any(|v| v.kind == expected) {
        Ok(())
    } else {
        Err(format!(
            "AST self-test probe '{name}' FAILED to trigger {expected:?} (got {violations:?})"
        ))
    }
}

fn run_self_tests() -> Result<String, String> {
    // Verify clean canonical snippet passes with 0 violations
    let clean_code = r#"
        #![no_std]
        #![forbid(unsafe_code)]
        pub fn read_elem(slice: &[u32], idx: u32) -> u32 {
            let len: u32 = slice.len() as u32;
            if idx < len { slice[idx as usize] } else { 0 }
        }
    "#;
    let clean_res = audit_rust_source("clean_probe.rs", clean_code, true)?;
    if !clean_res.is_empty() {
        return Err(format!(
            "clean AST snippet unexpectedly failed: {clean_res:?}"
        ));
    }

    let probes: &[(&str, &str, bool, DeterminismViolationKind)] = &[
        (
            "f32_type",
            "#![no_std]\n#![forbid(unsafe_code)]\npub struct Bad { pub v: f32 }",
            true,
            DeterminismViolationKind::ForbiddenFloatTypeOrPath,
        ),
        (
            "float_literal_decimal",
            "#![no_std]\n#![forbid(unsafe_code)]\npub fn bad() { let _x = 1.5; }",
            true,
            DeterminismViolationKind::ForbiddenFloatLiteral,
        ),
        (
            "float_literal_scientific",
            "#![no_std]\n#![forbid(unsafe_code)]\npub fn bad() { let _x = 1e3; }",
            true,
            DeterminismViolationKind::ForbiddenFloatLiteral,
        ),
        (
            "cast_as_f64",
            "#![no_std]\n#![forbid(unsafe_code)]\npub fn bad(x: i32) { let _y = x as f64; }",
            true,
            DeterminismViolationKind::ForbiddenFloatTypeOrPath,
        ),
        (
            "core_f32_path",
            "#![no_std]\n#![forbid(unsafe_code)]\npub fn bad() { let _p = core::f32::consts::PI; }",
            true,
            DeterminismViolationKind::ForbiddenFloatTypeOrPath,
        ),
        (
            "usize_struct_field",
            "#![no_std]\n#![forbid(unsafe_code)]\npub struct Bad { pub count: usize }",
            true,
            DeterminismViolationKind::ForbiddenUsizeTypeOrCast,
        ),
        (
            "usize_cast_outside_index",
            "#![no_std]\n#![forbid(unsafe_code)]\npub fn bad(x: u32) { let _n = x as usize; }",
            true,
            DeterminismViolationKind::ForbiddenUsizeTypeOrCast,
        ),
        (
            "usize_len_arithmetic",
            "#![no_std]\n#![forbid(unsafe_code)]\npub fn bad(s: &[u8]) -> u32 { (s.len() + 1) as u32 }",
            true,
            DeterminismViolationKind::ForbiddenUsizeArithmetic,
        ),
        (
            "isize_anywhere",
            "#![no_std]\n#![forbid(unsafe_code)]\npub fn bad(x: isize) -> i32 { x as i32 }",
            true,
            DeterminismViolationKind::ForbiddenIsizeTypeOrLiteral,
        ),
        (
            "hashmap_import",
            "#![no_std]\n#![forbid(unsafe_code)]\nuse std::collections::HashMap;",
            true,
            DeterminismViolationKind::ForbiddenHashMapOrStdPath,
        ),
        (
            "atomic_u64_global",
            "#![no_std]\n#![forbid(unsafe_code)]\nuse core::sync::atomic::AtomicU64;\nstatic G: AtomicU64 = AtomicU64::new(0);",
            true,
            DeterminismViolationKind::ForbiddenInteriorMutableOrStaticMut,
        ),
        (
            "oncelock_lazylock",
            "#![no_std]\n#![forbid(unsafe_code)]\npub type Bad = OnceLock<u32>;",
            true,
            DeterminismViolationKind::ForbiddenInteriorMutableOrStaticMut,
        ),
        (
            "missing_no_std",
            "#![forbid(unsafe_code)]\npub fn x() -> u32 { 1 }",
            true,
            DeterminismViolationKind::MissingNoStdOnCrateRoot,
        ),
        (
            "missing_forbid_unsafe",
            "#![no_std]\npub fn x() -> u32 { 1 }",
            true,
            DeterminismViolationKind::MissingForbidUnsafeOnCrateRoot,
        ),
        (
            "pointer_addr_cmp",
            "#![no_std]\n#![forbid(unsafe_code)]\npub fn bad(a: &u32, b: &u32) -> bool { core::ptr::eq(a, b) }",
            true,
            DeterminismViolationKind::ForbiddenRawPointerComparisonOrCast,
        ),
    ];

    for (name, snippet, is_root, expected) in probes {
        assert_ast_probe(name, snippet, *is_root, expected.clone())?;
    }

    Ok(format!(
        "all {} syn AST synthetic determinism violation probes deterministically rejected",
        probes.len()
    ))
}
