mod ast_id_map;
pub mod diagnostics;
pub mod line_index;
mod lint_attrs;
pub mod lints;

use std::fs;
use std::mem::transmute;
use std::sync::Arc;

pub use ast_id_map::{AstId, AstIdMap, ErasedAstId};
use line_index::{Line, LineIndex};
pub use lint_attrs::{AttrDiagnostic, LintAttrTree, LintAttrs};
use lints::{Lint, LintData, LintLevel, LintRegistry};
use parking_lot::RwLock;
use salsa::Setter;
use syntax::sourcemap::SourceMap;
use syntax::{Parse, Preprocess, SourceFile, SourceProvider, TextRange, TextSize};
use typed_index_collections::{TiSlice, TiVec};
pub use vfs::{AbsPathBuf, FileId, FileReadError, Vfs, VfsEntry, VfsPath};

/// VFS ids are local to a compilation. Share their input handles with all
/// worker databases, including files discovered lazily during preprocessing.
#[derive(Default)]
pub struct FileInputs(RwLock<std::collections::HashMap<FileId, FileInput>>);

#[salsa::input]
struct FileInput {
    #[returns(copy)]
    file: FileId,
    // The VFS owns the bytes. A new revision invalidates only readers of this file.
    #[returns(copy)]
    revision: u64,
    #[returns(clone)]
    include_dirs: Arc<[VfsPath]>,
    #[returns(clone)]
    macro_flags: Arc<[Arc<str>]>,
    #[returns(clone)]
    overrides: Option<Arc<TiSlice<Lint, Option<LintLevel>>>>,
}

impl FileInputs {
    fn get(&self, db: &dyn BaseDB, file: FileId) -> FileInput {
        if let Some(input) = self.0.read().get(&file) {
            return *input;
        }
        *self
            .0
            .write()
            .entry(file)
            .or_insert_with(|| FileInput::new(db, file, 0, Arc::from([]), Arc::from([]), None))
    }
}

#[salsa::input(singleton)]
struct PluginLints {
    #[returns(copy)]
    data: &'static [LintData],
}

pub trait VfsStorage {
    fn vfs(&self) -> &RwLock<Vfs>;
    fn file_inputs(&self) -> &FileInputs;
}

#[salsa::db]
impl<T: VfsStorage + salsa::Database> BaseDB for T {
    fn as_base_db(&self) -> &dyn BaseDB {
        self
    }
    fn as_base_db_mut(&mut self) -> &mut dyn BaseDB {
        self
    }
}

#[salsa::db]
pub trait BaseDB: VfsStorage + salsa::Database {
    fn as_base_db(&self) -> &dyn BaseDB;
    fn as_base_db_mut(&mut self) -> &mut dyn BaseDB;

    fn plugin_lints(&self) -> &'static [LintData] {
        PluginLints::get(self.as_base_db()).data(self.as_base_db())
    }

    fn set_plugin_lints(&mut self, data: &'static [LintData]) {
        let db = self.as_base_db_mut();
        if let Some(input) = PluginLints::try_get(db) {
            input.set_data(db).to(data);
        } else {
            PluginLints::new(db, data);
        }
    }

    fn global_lint_overwrites(&self, file: FileId) -> Arc<TiSlice<Lint, Option<LintLevel>>> {
        let db = self.as_base_db();
        self.file_inputs().get(db, file).overrides(db).expect("missing root lint settings")
    }

    fn set_global_lint_overwrites(
        &mut self,
        file: FileId,
        value: Arc<TiSlice<Lint, Option<LintLevel>>>,
    ) {
        let db = self.as_base_db_mut();
        db.file_inputs().get(db, file).set_overrides(db).to(Some(value));
    }

    fn include_dirs(&self, file: FileId) -> Arc<[VfsPath]> {
        let db = self.as_base_db();
        self.file_inputs().get(db, file).include_dirs(db)
    }
    fn set_include_dirs(&mut self, file: FileId, value: Arc<[VfsPath]>) {
        let db = self.as_base_db_mut();
        db.file_inputs().get(db, file).set_include_dirs(db).to(value);
    }

    fn macro_flags(&self, file: FileId) -> Arc<[Arc<str>]> {
        let db = self.as_base_db();
        self.file_inputs().get(db, file).macro_flags(db)
    }
    fn set_macro_flags(&mut self, file: FileId, value: Arc<[Arc<str>]>) {
        let db = self.as_base_db_mut();
        db.file_inputs().get(db, file).set_macro_flags(db).to(value);
    }
    fn parse(&self, root_file: FileId) -> Parse<SourceFile> {
        let db = self.as_base_db();
        parse(db, db.file_inputs().get(db, root_file))
    }
    fn preprocess(&self, root_file: FileId) -> Preprocess {
        let db = self.as_base_db();
        preprocess(db, db.file_inputs().get(db, root_file))
    }
    fn sourcemap(&self, root_file: FileId) -> Arc<SourceMap> {
        sourcemap(self.as_base_db(), root_file)
    }

    /// Returns the line index of a file
    fn line_index(&self, file_id: FileId) -> Arc<LineIndex> {
        let db = self.as_base_db();
        line_index_query(db, db.file_inputs().get(db, file_id))
    }

    fn line(&self, pos: TextSize, file: FileId) -> Line {
        line(self.as_base_db(), pos, file)
    }

    fn line_range(&self, line: Line, file: FileId) -> TextRange {
        line_range(self.as_base_db(), line, file)
    }

    fn file_text(&self, file: FileId) -> Result<Arc<str>, FileReadError> {
        let db = self.as_base_db();
        file_text(db, db.file_inputs().get(db, file))
    }

    fn file_path(&self, file: FileId) -> VfsPath {
        file_path(self.as_base_db(), file)
    }

    fn file_id(&self, path: VfsPath) -> FileId {
        file_id(self.as_base_db(), path)
    }

    fn lint_registry(&self) -> Arc<LintRegistry> {
        lint_registry(self.as_base_db())
    }

    fn lint(&self, name: &str) -> Option<Lint> {
        lint(self.as_base_db(), name)
    }

    fn lint_data(&self, lint: Lint) -> LintData {
        lint_data(self.as_base_db(), lint)
    }

    fn lint_lvl(
        &self,
        lint: Lint,
        root_file: FileId,
        sctx: Option<ErasedAstId>,
    ) -> (LintLevel, bool) {
        lint_lvl(self.as_base_db(), lint, root_file, sctx)
    }

    fn empty_global_lint_overwrites(&self) -> TiVec<Lint, Option<LintLevel>> {
        empty_global_lint_overwrites(self.as_base_db())
    }

    fn ast_id_map(&self, root_file: FileId) -> Arc<AstIdMap> {
        let db = self.as_base_db();
        ast_id_map_query(db, db.file_inputs().get(db, root_file))
    }

    fn lint_attr_tree(&self, root_file: FileId) -> Arc<LintAttrTree> {
        let db = self.as_base_db();
        lint_attr_tree(db, db.file_inputs().get(db, root_file))
    }
}

fn lint(db: &dyn BaseDB, name: &str) -> Option<Lint> {
    db.lint_registry().lint_from_name(name)
}

fn lint_data(db: &dyn BaseDB, lint: Lint) -> LintData {
    db.lint_registry().lint_data(lint)
}

fn lint_lvl(
    db: &dyn BaseDB,
    lint: Lint,
    root_file: FileId,
    ast: Option<ErasedAstId>,
) -> (LintLevel, bool) {
    if let Some(ast) = ast {
        if let Some(lvl) =
            db.lint_attr_tree(root_file).lint_lvl(&db.ast_id_map(root_file), ast, lint)
        {
            return (lvl, false);
        }
    }

    if let Some(lvl) = db.global_lint_overwrites(root_file)[lint] {
        return (lvl, false);
    }

    (db.lint_data(lint).default_lvl, true)
}

#[salsa::tracked(returns(clone))]
fn line_index_query(db: &dyn BaseDB, input: FileInput) -> Arc<LineIndex> {
    let file_id = input.file(db);
    input.revision(db);
    let vfs = db.vfs().read();
    let text = vfs.file_contents_unchecked(file_id);
    Arc::new(LineIndex::new(text))
}

#[inline]
fn line(db: &dyn BaseDB, pos: TextSize, file: FileId) -> Line {
    db.line_index(file).line(pos)
}

#[inline]
fn line_range(db: &dyn BaseDB, line: Line, file: FileId) -> TextRange {
    db.line_index(file).line_range(line)
}

fn empty_global_lint_overwrites(db: &dyn BaseDB) -> TiVec<Lint, Option<LintLevel>> {
    vec![None; db.plugin_lints().len() + lints::builtin::ALL.len()].into()
}
// #[inline]
// fn line_col(db: &dyn BaseDB, span: FileSpan) -> LineCol {
//     db.line_index(span.file).line_col(span.range.start())
// }

#[salsa::tracked(returns(clone))]
fn parse(db: &dyn BaseDB, input: FileInput) -> Parse<SourceFile> {
    let root_file = input.file(db);
    SourceFile::parse(&db.as_src_provider(), root_file, &db.preprocess(root_file))
}

#[salsa::tracked(returns(clone))]
fn preprocess(db: &dyn BaseDB, input: FileInput) -> Preprocess {
    let root_file = input.file(db);
    syntax::preprocess(&db.as_src_provider(), root_file)
}

#[salsa::tracked(returns(clone))]
fn file_text(db: &dyn BaseDB, input: FileInput) -> Result<Arc<str>, FileReadError> {
    let file = input.file(db);
    input.revision(db);

    let vfs = db.vfs().read();

    match vfs.file_contents(file) {
        Ok(res) => Ok(res.into()),
        Err(err) => {
            if let Some(path) = vfs.file_path(file).as_path() {
                drop(vfs);
                let mut vfs = db.vfs().write();
                vfs.set_file_contents(file, fs::read(path).into());
                let contents = vfs.file_contents(file);
                contents.map(Arc::from)
            } else {
                Err(err)
            }
        }
    }
}

fn file_path(db: &dyn BaseDB, file: FileId) -> VfsPath {
    db.vfs().read().file_path(file)
}

fn file_id(db: &dyn BaseDB, path: VfsPath) -> FileId {
    db.vfs().write().ensure_file_id(path)
}

#[inline]
fn sourcemap(db: &dyn BaseDB, root_file: FileId) -> Arc<SourceMap> {
    db.preprocess(root_file).sm
}

pub const STANDARD_FLAGS: [&str; 3] = ["__OPENVAF__", "__VAMS__", "__VAMS_COMPACT_MODELING__"];

impl<'a> dyn BaseDB + 'a {
    pub fn as_src_provider(&self) -> impl SourceProvider + '_ {
        SourceProviderDelegate(self)
    }
}

struct SourceProviderDelegate<'a>(&'a dyn BaseDB);

impl SourceProvider for SourceProviderDelegate<'_> {
    #[inline(always)]
    fn include_dirs(&self, root_file: FileId) -> Arc<[VfsPath]> {
        self.0.include_dirs(root_file)
    }

    #[inline(always)]
    fn macro_flags(&self, root_file: FileId) -> Arc<[Arc<str>]> {
        self.0.macro_flags(root_file)
    }

    #[inline(always)]
    fn file_text(&self, file: FileId) -> Result<Arc<str>, FileReadError> {
        self.0.file_text(file)
    }

    #[inline(always)]
    fn file_path(&self, file: FileId) -> VfsPath {
        self.0.file_path(file)
    }

    #[inline(always)]
    fn file_id(&self, path: VfsPath) -> FileId {
        self.0.file_id(path)
    }

    fn allocate_virtual_file(&self, path: &str, contents: Arc<str>) -> FileId {
        // A later edit can give the same expansion site a different value
        // (e.g. `__LINE__). Keep the text behind each memoized FileId immutable.
        let path = format!("{path}/{contents}");
        self.0.vfs().write().add_virt_file(&path, contents.to_string().into())
    }
}

impl dyn BaseDB {
    pub fn setup_test_db(
        &mut self,
        root_file_path: VfsPath,
        root_file_contents: VfsEntry,
        vfs: &mut Vfs,
    ) -> FileId {
        let root_file = vfs.ensure_file_id(root_file_path);
        vfs.set_file_contents(root_file, root_file_contents);
        vfs.insert_std_lib();

        let include_dirs = Arc::from(vec![VfsPath::new_virtual_path("/std".to_owned())]);
        self.set_include_dirs(root_file, include_dirs);

        let macro_flags: Vec<_> = STANDARD_FLAGS.iter().map(|x| Arc::from(*x)).collect();
        self.set_macro_flags(root_file, Arc::from(macro_flags));

        self.set_plugin_lints(&[]);
        let overwrites: Arc<[_]> = Arc::from(self.empty_global_lint_overwrites().as_ref());
        let overwrites = unsafe {
            transmute::<Arc<[Option<LintLevel>]>, Arc<TiSlice<Lint, Option<LintLevel>>>>(overwrites)
        };

        self.set_global_lint_overwrites(root_file, overwrites);

        root_file
    }

    pub fn apply_vfs_changes(&mut self) {
        let changes = self.vfs().write().take_changes();
        for change in changes {
            self.invalidate_file(change.file_id);
        }
    }

    pub fn invalidate_file(&mut self, file: FileId) {
        let input = self.file_inputs().get(self, file);
        let revision = input.revision(self);
        input.set_revision(self).to(revision + 1);
    }
}

#[salsa::tracked(returns(clone))]
fn ast_id_map_query(db: &dyn BaseDB, input: FileInput) -> Arc<AstIdMap> {
    let root_file = input.file(db);
    let cst = db.parse(root_file).syntax_node();
    let ast_id_map = AstIdMap::from_source(&cst);
    Arc::new(ast_id_map)
}

#[salsa::tracked(returns(clone))]
fn lint_registry(db: &dyn BaseDB) -> Arc<LintRegistry> {
    LintRegistry::new(db)
}

#[salsa::tracked(returns(clone))]
fn lint_attr_tree(db: &dyn BaseDB, input: FileInput) -> Arc<LintAttrTree> {
    LintAttrTree::lint_attr_tree_query(db, input.file(db))
}
