use std::sync::Arc;

use basedb::{BaseDB, VfsPath, VfsStorage};
use hir::CompilationDB;
use hir_def::db::HirDefDB;

#[test]
fn included_file_edits_invalidate_dependent_queries_only() {
    let mut db = CompilationDB::new_virtual("`include \"model.va\"\n").unwrap();
    let unit = db.compilation_unit();
    let root = unit.root_file();
    let model = db.file_id(VfsPath::new_virtual_path("/model.va".into()));
    db.vfs().write().set_file_contents(model, "module first; endmodule".to_owned().into());
    (&mut db as &mut dyn BaseDB).apply_vfs_changes();
    assert_eq!(unit.modules(&db)[0].name(&db), "first");
    let source = db.file_text(root).unwrap();
    let lines = db.line_index(model);
    let tree = db.item_tree(root);

    let worker = db.clone();
    std::thread::spawn(move || {
        assert!(Arc::ptr_eq(&tree, &worker.item_tree(root)));
    })
    .join()
    .unwrap();

    db.vfs().write().set_file_contents(model, "module second;\nendmodule".to_owned().into());
    (&mut db as &mut dyn BaseDB).apply_vfs_changes();
    assert_eq!(unit.modules(&db)[0].name(&db), "second");
    assert!(!Arc::ptr_eq(&lines, &db.line_index(model)));
    assert!(Arc::ptr_eq(&source, &db.file_text(root).unwrap()));
}

#[test]
fn option_changes_preserve_syntax_and_refresh_diagnostics() {
    let mut db = CompilationDB::new_virtual(
        "module m; integer seed; real r; analog r = $rdist_normal(seed, 0, 1); endmodule",
    )
    .unwrap();
    let unit = db.compilation_unit();
    let tree = db.item_tree(unit.root_file());
    let compact = unit.test_diagnostics(&db);
    assert!(compact.contains("requires full Verilog-A semantics"), "{compact}");
    db.set_full_semantics_flag(true);
    assert!(!unit.test_diagnostics(&db).contains("requires full Verilog-A semantics"));
    db.set_ieee1364_flag(true);
    assert!(db.ieee1364_flag());
    assert!(Arc::ptr_eq(&tree, &db.item_tree(unit.root_file())));
    db.set_full_semantics_flag(false);
    assert_eq!(unit.test_diagnostics(&db), compact);
}

#[test]
fn cyclic_natures_recover_after_an_edit() {
    let mut db = CompilationDB::new_virtual(
        "nature A : B endnature\nnature B : A endnature\nmodule m; endmodule",
    )
    .unwrap();
    let unit = db.compilation_unit();
    let diagnostics = unit.test_diagnostics(&db);
    assert!(diagnostics.contains("cyclic parent chain"), "{diagnostics}");
    db.vfs().write().set_file_contents(
        unit.root_file(),
        "nature A endnature\nnature B : A endnature\nmodule m; endmodule".to_owned().into(),
    );
    (&mut db as &mut dyn BaseDB).apply_vfs_changes();
    assert!(!unit.test_diagnostics(&db).contains("cyclic parent chain"));
}

#[test]
fn moving_a_line_directive_refreshes_its_expansion() {
    let source = "module m; parameter integer n = `__LINE__; endmodule";
    let mut db = CompilationDB::new_virtual(source).unwrap();
    let root = db.compilation_unit().root_file();
    (&mut db as &mut dyn BaseDB).apply_vfs_changes();
    for line in 1..=3 {
        let text = db.parse(root).syntax_node().to_string();
        assert!(text.contains(&format!("= {line};")), "{text}");
        db.vfs().write().set_file_contents(root, format!("{}{source}", "\n".repeat(line)).into());
        (&mut db as &mut dyn BaseDB).apply_vfs_changes();
    }
}

#[test]
fn changing_macro_flags_breaks_an_alias_cycle() {
    let mut db = CompilationDB::new_virtual(
        "module m;
           parameter real p = 1;
           aliasparam a = b;
           `ifdef RESOLVE
           aliasparam b = p;
           `else
           aliasparam b = a;
           `endif
         endmodule",
    )
    .unwrap();
    let unit = db.compilation_unit();
    let resolved = |db: &CompilationDB| {
        let scope = hir::Scope::Module(unit.modules(db)[0]);
        scope
            .declarations(db)
            .into_iter()
            .filter_map(|(_, item)| match item {
                hir::ScopeDef::AliasParameter(alias) => Some(alias.resolve(db).is_some()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(resolved(&db), [false, false]);
    db.set_macro_flags(unit.root_file(), Arc::from([Arc::from("RESOLVE")]));
    assert_eq!(resolved(&db), [true, true]);
}
