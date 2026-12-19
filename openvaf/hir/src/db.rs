use std::iter::{self, once};
use std::mem::transmute;
use std::ops::Deref;
use std::sync::Arc;
use std::{fs, io};

use anyhow::{bail, Result};
use basedb::lints::{Lint, LintLevel};
use basedb::{AbsPathBuf, BaseDB, FileId, FileInputs, Vfs, VfsPath, VfsStorage, STANDARD_FLAGS};
use hir_def::db::HirDefDB;
use hir_ty::db::{HirTyDB, SemanticOptions};
use parking_lot::RwLock;
use salsa::Setter;
use stdx::Upcast;
use typed_index_collections::TiSlice;

use crate::CompilationUnit;

/// Clones share query storage, VFS inputs and HIR ids with codegen workers.
/// Drop every worker clone before changing inputs through the owning database.
#[salsa::db]
#[derive(Clone)]
pub struct CompilationDB {
    interners: Arc<hir_def::Interners>,
    inputs: Arc<FileInputs>,
    storage: salsa::Storage<CompilationDB>,
    vfs: Arc<RwLock<Vfs>>,
    root_file: FileId,
}

impl Upcast<dyn HirDefDB> for CompilationDB {
    fn upcast(&self) -> &(dyn HirDefDB + 'static) {
        self
    }
}

impl Upcast<dyn BaseDB> for CompilationDB {
    fn upcast(&self) -> &(dyn BaseDB + 'static) {
        self
    }
}

impl CompilationDB {
    pub fn new_fs(
        root_file: AbsPathBuf,
        include_dirs: &[AbsPathBuf],
        macro_flags: &[String],
        lints: &[(String, LintLevel)],
    ) -> Result<Self> {
        let contents = fs::read(&root_file);
        CompilationDB::new(
            root_file.into(),
            contents,
            include_dirs.iter().map(|path| Ok(VfsPath::from(path.clone()))),
            macro_flags.iter().map(String::deref),
            lints.iter().map(|(name, lvl)| (&**name, *lvl)),
        )
    }

    /// Utility function to create a database with default settings
    /// and a single virtual root file
    pub fn new_virtual(contents: &str) -> Result<Self> {
        CompilationDB::new(
            VfsPath::new_virtual_path("/root.va".to_owned()),
            Ok(contents.as_bytes().to_owned()),
            iter::empty(),
            iter::empty(),
            iter::empty(),
        )
    }

    /// Selects full Verilog-A semantics (`-s`, hidden state allowed) or a compact
    /// model (default). Validation depends on it.
    pub fn set_full_semantics_flag(&mut self, full: bool) {
        SemanticOptions::get(self).set_full_semantics(self).to(full);
    }

    /// Selects the IEEE 1364-2005 generator for `$random`/`$arandom` (`--ieee1364`).
    pub fn set_ieee1364_flag(&mut self, ieee1364: bool) {
        SemanticOptions::get(self).set_ieee1364(self).to(ieee1364);
    }

    /// `$random`/`$arandom` use the IEEE 1364-2005 generator
    pub fn ieee1364_flag(&self) -> bool {
        self.ieee1364()
    }

    pub fn compilation_unit(&self) -> CompilationUnit {
        CompilationUnit { root_file: self.root_file }
    }

    /// Redirects this database's root file, used by the module-instantiation
    /// elaboration pass (`crate::elaborate`) to point everything downstream
    /// at a synthesized, already-flattened file instead of the file the
    /// user actually wrote.
    pub(crate) fn set_root_file(&mut self, root_file: FileId) {
        self.root_file = root_file;
    }

    /// Filesystem directory containing the compilation root file, if the root
    /// lives on disk (as opposed to a virtual/in-memory file). Used to resolve
    /// relative paths referenced from source, e.g. a `noise_table` data file.
    pub fn root_file_dir(&self) -> Option<VfsPath> {
        self.file_path(self.root_file).parent()
    }

    pub fn new<'a>(
        root_file: VfsPath,
        contents: Result<Vec<u8>, io::Error>,
        include_dirs: impl Iterator<Item = Result<VfsPath>>,
        macro_flags: impl Iterator<Item = &'a str>,
        lints: impl Iterator<Item = (&'a str, LintLevel)>,
    ) -> Result<Self> {
        let macro_flags: Vec<&str> = macro_flags.collect();
        let mut vfs = Vfs::default();
        vfs.insert_std_lib();
        // -D NAME=VALUE
        vfs.insert_command_line_macros(macro_flags.iter().copied());

        let root_file = vfs.ensure_file_id(root_file);
        vfs.set_file_contents(root_file, contents.into());

        let mut res = Self {
            interners: Default::default(),
            inputs: Default::default(),
            storage: salsa::Storage::default(),
            vfs: Arc::new(RwLock::new(vfs)),
            root_file,
        };

        let include_dirs: Result<Arc<[_]>> =
            once(Ok(VfsPath::new_virtual_path("/std".to_owned()))).chain(include_dirs).collect();
        res.set_include_dirs(root_file, include_dirs?);

        let macro_flags: Arc<[_]> =
            STANDARD_FLAGS.into_iter().chain(macro_flags).map(Arc::from).collect();
        res.set_macro_flags(root_file, macro_flags);

        res.set_plugin_lints(&[]);
        SemanticOptions::new(&res, None, false, false);
        let mut overwrites = res.empty_global_lint_overwrites();
        let registry = res.lint_registry();

        fn replace_lvl(
            overwrites: &mut TiSlice<Lint, Option<LintLevel>>,
            registry: &basedb::lints::LintRegistry,
            replaced_lvl: LintLevel,
            new_lvl: LintLevel,
        ) {
            for (lint, dst) in overwrites.iter_mut_enumerated() {
                let old_lvl = dst.unwrap_or_else(|| registry.lint_data(lint).default_lvl);
                if old_lvl == replaced_lvl {
                    *dst = Some(new_lvl)
                }
            }
        }

        for (lint, lvl) in lints {
            match lint {
                "all" => overwrites.raw.fill(Some(lvl)),
                "warnings" => replace_lvl(&mut overwrites, &registry, LintLevel::Warn, lvl),
                "errors" => replace_lvl(&mut overwrites, &registry, LintLevel::Deny, lvl),
                lint => {
                    if let Some(lint) = registry.lint_from_name(lint) {
                        overwrites[lint] = Some(lvl)
                    } else {
                        bail!("unknown lint {lint}")
                    }
                }
            }
        }

        let overwrites: Arc<[_]> = Arc::from(overwrites.as_ref());
        let overwrites = unsafe {
            transmute::<Arc<[Option<LintLevel>]>, Arc<TiSlice<Lint, Option<LintLevel>>>>(overwrites)
        };

        res.set_global_lint_overwrites(root_file, overwrites);

        crate::elaborate::elaborate_instantiations(&mut res)?;

        Ok(res)
    }
}

/// This impl tells salsa where to find the salsa runtime.
#[salsa::db]
impl salsa::Database for CompilationDB {}
impl VfsStorage for CompilationDB {
    fn file_inputs(&self) -> &FileInputs {
        &self.inputs
    }
    fn vfs(&self) -> &RwLock<Vfs> {
        &self.vfs
    }
}

#[salsa::db]
impl HirDefDB for CompilationDB {
    fn as_hir_def_db(&self) -> &dyn HirDefDB {
        self
    }
    fn interners(&self) -> &hir_def::Interners {
        &self.interners
    }
}
