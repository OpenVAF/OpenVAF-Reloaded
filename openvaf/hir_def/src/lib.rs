pub mod body;
mod builtin;
mod data;
pub mod db;
pub mod expr;
pub mod item_tree;
pub mod nameres;
mod path;
mod types;

pub use crate::item_tree::ndatable;

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use arena::Idx;

use basedb::{AstId, ErasedAstId, FileId};
use item_tree::Node;
use nameres::diagnostics::PathResolveError;
use nameres::{DefMap, DefMapSource, ResolvedPath, ScopeDefItemKind};
use stdx::impl_from;
use syntax::ast::{self, BlockStmt};
use syntax::name::Name;
use syntax::{AstNode, AstPtr};

pub use crate::builtin::{BuiltIn, ParamSysFun};
pub use crate::data::FunctionArg;
use crate::db::HirDefDB;
pub use crate::expr::{Case, Expr, ExprId, Literal, Stmt, StmtId};
pub use crate::item_tree::{
    AliasParam, Branch, BranchKind, BusDecl, Discipline, DisciplineAttr, DisciplineSlot, Domain,
    Event, Function, Instantiation, ItemTree, ItemTreeId, ItemTreeNode, Module, Nature, NatureAttr,
    NatureRef, NatureRefKind, NodeTypeDecl, Param, Var,
};
use crate::nameres::ScopeDefItem;
pub use crate::path::Path;
pub use crate::types::Type;

impl ParamSysFun {
    pub fn default_value(self) -> f64 {
        match self {
            ParamSysFun::vflip | ParamSysFun::hflip | ParamSysFun::mfactor => 1f64,
            ParamSysFun::xposition | ParamSysFun::yposition | ParamSysFun::angle => 0f64,
        }
    }
}

pub trait Intern {
    type ID;
    fn intern(self, db: &dyn db::HirDefDB) -> Self::ID;
}

pub trait Lookup {
    type Data;
    fn lookup(&self, db: &dyn db::HirDefDB) -> Self::Data;
}

pub enum DefMapKind {
    Block(BlockId),
    Function(FunctionId),
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub struct ScopeId {
    pub root_file: FileId,
    pub local_scope: nameres::LocalScopeId,
    pub src: DefMapSource,
}
impl ScopeId {
    pub fn def_map(&self, db: &dyn HirDefDB) -> Arc<DefMap> {
        match self.src {
            DefMapSource::Block(block) => db.block_def_map(block).unwrap(),
            DefMapSource::Function(fun) => db.function_def_map(fun),
            DefMapSource::Root => db.def_map(self.root_file),
        }
    }

    pub fn resolve_path(
        &self,
        db: &dyn HirDefDB,
        path: &Path,
    ) -> Result<ResolvedPath, PathResolveError> {
        match self.src {
            DefMapSource::Block(_) if path.is_root_path => {
                db.def_map(self.root_file).resolve_root_path(&path.segments, db)
            }
            DefMapSource::Function(_) | DefMapSource::Root if path.is_root_path => {
                self.def_map(db).resolve_root_path(&path.segments, db)
            }

            _ => {
                self.def_map(db).resolve_normal_path_in_scope(self.local_scope, &path.segments, db)
            }
        }
    }

    pub fn resolve_item_path<T: ScopeDefItemKind>(
        &self,
        db: &dyn HirDefDB,
        path: &Path,
    ) -> Result<T, PathResolveError> {
        match self.src {
            DefMapSource::Block(_) if path.is_root_path => {
                db.def_map(self.root_file).resolve_root_item_path(&path.segments, db)
            }
            DefMapSource::Function(_) | DefMapSource::Root if path.is_root_path => {
                self.def_map(db).resolve_root_item_path(&path.segments, db)
            }

            _ => self.def_map(db).resolve_normal_item_path_in_scope(
                self.local_scope,
                &path.segments,
                db,
            ),
        }
    }

    pub fn root(root_file: FileId) -> ScopeId {
        ScopeId { root_file, local_scope: 0usize.into(), src: DefMapSource::Root }
    }
}

#[derive(Debug)]
pub struct ItemLoc<N: ItemTreeNode> {
    pub scope: ScopeId,
    pub id: ItemTreeId<N>,
}

impl<N: ItemTreeNode> ItemLoc<N> {
    pub fn item_tree(&self, db: &dyn HirDefDB) -> Arc<ItemTree> {
        db.item_tree(self.scope.root_file)
    }
    pub fn ast_id(&self, db: &dyn HirDefDB) -> AstId<N::Source> {
        N::lookup(&self.item_tree(db), self.id).ast_id()
    }

    pub fn ast_ptr(&self, db: &dyn HirDefDB) -> AstPtr<N::Source> {
        let ast_id = self.ast_id(db);
        db.ast_id_map(self.scope.root_file).get(ast_id)
    }

    pub fn name(&self, db: &dyn HirDefDB) -> Name {
        N::lookup(&self.item_tree(db), self.id).name().clone()
    }

    pub fn def_map(&self, db: &dyn HirDefDB) -> Arc<DefMap> {
        self.scope.def_map(db)
    }

    pub fn source(&self, db: &dyn HirDefDB) -> N::Source {
        self.ast_ptr(db).to_node(db.parse(self.scope.root_file).tree().syntax())
    }
}

#[allow(unknown_lints)]
#[allow(clippy::incorrect_clone_impl_on_copy_type)]
impl<N: ItemTreeNode> Clone for ItemLoc<N> {
    fn clone(&self) -> Self {
        Self { scope: self.scope, id: self.id }
    }
}

impl<N: ItemTreeNode> Copy for ItemLoc<N> {}

impl<N: ItemTreeNode> PartialEq for ItemLoc<N> {
    fn eq(&self, other: &Self) -> bool {
        self.scope == other.scope && self.id == other.id
    }
}

impl<N: ItemTreeNode> Eq for ItemLoc<N> {}

impl<N: ItemTreeNode> Hash for ItemLoc<N> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.scope.hash(state);
        self.id.hash(state);
    }
}

// HIR ids are also used as 32-bit MIR tags and in generated symbol names.
// Keep their numbering dense per kind and independent of Salsa's allocation
// order. Locations are immutable and append-only across revisions.
macro_rules! define_interners {
    ($($(#[$attr:meta])* $field:ident: $id:ident => $loc:ident),* $(,)?) => {
        #[derive(Default)]
        pub struct Interners {
            $($field: parking_lot::RwLock<indexmap::IndexSet<$loc>>,)*
        }

        $(
            $(#[$attr])*
            #[derive(Clone, Copy, PartialEq, Eq, Hash)]
            pub struct $id(u32);

            impl Intern for $loc {
                type ID = $id;
                fn intern(self, db: &dyn HirDefDB) -> $id {
                    let (index, _) = db.interners().$field.write().insert_full(self);
                    $id(index.try_into().expect("too many HIR items"))
                }
            }

            impl Lookup for $id {
                type Data = $loc;
                fn lookup(&self, db: &dyn HirDefDB) -> $loc {
                    db.interners().$field.read()[self.0 as usize]
                }
            }
        )*
    };
}

define_interners! {
    #[derive(Debug)] blocks: BlockId => BlockLoc,
    #[derive(Debug)] modules: ModuleId => ModuleLoc,
    #[derive(Debug)] disciplines: DisciplineId => DisciplineLoc,
    #[derive(Debug)] natures: NatureId => NatureLoc,
    #[derive(Debug)] branches: BranchId => BranchLoc,
    #[derive(Debug)] instantiations: InstantiationId => InstantiationLoc,
    #[derive(Debug)] events: EventId => EventLoc,
    #[derive(Debug)] vars: VarId => VarLoc,
    #[derive(Debug)] params: ParamId => ParamLoc,
    #[derive(Debug)] alias_params: AliasParamId => AliasParamLoc,
    #[derive(Debug)] functions: FunctionId => FunctionLoc,
    #[derive(PartialOrd)] nodes: NodeId => NodeLoc,
    #[derive(Debug)] function_args: FunctionArgId => FunctionArgLoc,
    #[derive(Debug)] discipline_attrs: DisciplineAttrId => DisciplineAttrLoc,
    #[derive(Debug)] nature_attrs: NatureAttrId => NatureAttrLoc,

}

impl ModuleId {
    pub fn index(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockLoc {
    ast: AstId<BlockStmt>,
    parent: ScopeId,
}

impl BlockLoc {
    pub fn name(self, db: &dyn HirDefDB) -> Name {
        let tree = db.item_tree(self.parent.root_file);
        tree.block_scope(self.ast)
            .name
            .clone()
            .expect("BlockLocs are only created for named Blocks")
    }
}

pub type ModuleLoc = ItemLoc<Module>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DisciplineLoc {
    pub root_file: FileId,
    pub id: ItemTreeId<Discipline>,
}

impl DisciplineLoc {
    pub fn item_tree(self, db: &dyn HirDefDB) -> Arc<ItemTree> {
        db.item_tree(self.root_file)
    }

    pub fn ast_id(self, db: &dyn HirDefDB) -> AstId<ast::DisciplineDecl> {
        self.item_tree(db)[self.id].ast_id
    }

    pub fn source(self, db: &dyn HirDefDB) -> ast::DisciplineDecl {
        let ast_id = self.ast_id(db);
        db.ast_id_map(self.root_file).get(ast_id).to_node(db.parse(self.root_file).tree().syntax())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NatureLoc {
    pub root_file: FileId,
    pub id: ItemTreeId<Nature>,
}

impl NatureLoc {
    pub fn item_tree(self, db: &dyn HirDefDB) -> Arc<ItemTree> {
        db.item_tree(self.root_file)
    }

    pub fn ast_id(self, db: &dyn HirDefDB) -> AstId<ast::NatureDecl> {
        db.item_tree(self.root_file)[self.id].ast_id
    }

    pub fn source(self, db: &dyn HirDefDB) -> ast::NatureDecl {
        let ast_id = self.ast_id(db);
        db.ast_id_map(self.root_file).get(ast_id).to_node(db.parse(self.root_file).tree().syntax())
    }
}

pub type BranchLoc = ItemLoc<Branch>;

pub type InstantiationLoc = ItemLoc<Instantiation>;
pub type EventLoc = ItemLoc<Event>;

pub type VarLoc = ItemLoc<Var>;

impl From<u32> for VarId {
    fn from(val: u32) -> Self {
        VarId(val)
    }
}

impl From<VarId> for u32 {
    fn from(var: VarId) -> Self {
        var.0
    }
}

pub type ParamLoc = ItemLoc<Param>;

pub type AliasParamLoc = ItemLoc<AliasParam>;

pub type FunctionLoc = ItemLoc<Function>;

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct NodeLoc {
    pub module: ModuleId,
    pub id: LocalNodeId,
}

pub type LocalNodeId = Idx<Node>;

stdx::impl_debug_display!(match NodeId{ NodeId(id) => "node{}", id;});

impl NodeLoc {
    pub fn ast_id(self, db: &dyn HirDefDB) -> ErasedAstId {
        let loc = self.module.lookup(db);
        loc.item_tree(db)[loc.id].nodes[self.id].ast_id
    }

    pub fn discipline_ast_id(self, db: &dyn HirDefDB) -> Option<ErasedAstId> {
        let loc = self.module.lookup(db);
        let tree = loc.item_tree(db);
        let decls = &tree[loc.id].nodes[self.id].decls;
        decls.iter().find(|decl| decl.discipline(&tree).is_some()).map(|it| it.ast_id(&tree))
    }
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct FunctionArgLoc {
    pub fun: FunctionId,
    pub id: LocalFunctionArgId,
}

impl FunctionArgLoc {
    pub fn ast_id(self, db: &dyn HirDefDB) -> AstId<ast::FunctionArg> {
        let fun = self.fun.lookup(db);
        fun.item_tree(db)[fun.id].args[self.id].ast_ids[0]
    }

    pub fn syntax(self, db: &dyn HirDefDB) -> ast::FunctionArg {
        let file = self.fun.lookup(db).scope.root_file;
        let ptr = db.ast_id_map(file).get(self.ast_id(db));
        ptr.to_node(db.parse(file).tree().syntax())
    }

    pub fn ast_ptr(self, db: &dyn HirDefDB) -> AstPtr<ast::FunctionArg> {
        db.ast_id_map(self.fun.lookup(db).scope.root_file).get(self.ast_id(db))
    }

    pub fn name(self, db: &dyn HirDefDB) -> Name {
        let fun = self.fun.lookup(db);
        fun.item_tree(db)[fun.id].args[self.id].name.clone()
    }
}

pub type LocalFunctionArgId = Idx<item_tree::FunctionArg>;

pub type LocalDisciplineAttrId = Idx<data::DisciplineAttrData>;

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct DisciplineAttrLoc {
    pub discipline: DisciplineId,
    pub id: LocalDisciplineAttrId,
}

pub type LocalNatureAttrId = Idx<data::NatureAttrData>;

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub struct NatureAttrLoc {
    pub nature: NatureId,
    pub id: LocalNatureAttrId,
}

impl NatureAttrLoc {
    pub fn ast_id(self, db: &dyn HirDefDB) -> AstId<ast::NatureAttr> {
        let nature = self.nature.lookup(db);
        let item_tree = &nature.item_tree(db);
        let nature = &item_tree[nature.id];
        let id = u32::from(nature.attrs.start()) + u32::from(self.id);
        let id: ItemTreeId<item_tree::NatureAttr> = ItemTreeId::from(id);
        item_tree[id].ast_id()
    }
}

/// Which behavioural body of a module is being lowered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModuleBodyKind {
    /// `analog` block (the DAE device behaviour).
    Analog,
    /// `analog initial` block.
    AnalogInitial,
    /// Standalone `initial`/`final` procedural blocks (imperative runner lane).
    Procedural,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DefWithBodyId {
    ParamId(ParamId),
    ModuleId { kind: ModuleBodyKind, module: ModuleId },
    FunctionId(FunctionId),
    VarId(VarId),
    NatureAttrId(NatureAttrId),
    DisciplineAttrId(DisciplineAttrId),
}

impl DefWithBodyId {
    pub fn file(self, db: &dyn HirDefDB) -> FileId {
        match self {
            DefWithBodyId::ParamId(id) => id.lookup(db).scope.root_file,
            DefWithBodyId::ModuleId { module, .. } => module.lookup(db).scope.root_file,
            DefWithBodyId::FunctionId(id) => id.lookup(db).scope.root_file,
            DefWithBodyId::VarId(id) => id.lookup(db).scope.root_file,
            DefWithBodyId::NatureAttrId(id) => id.lookup(db).nature.lookup(db).root_file,
            DefWithBodyId::DisciplineAttrId(id) => id.lookup(db).discipline.lookup(db).root_file,
        }
    }
}

impl_from!(ParamId, FunctionId,VarId,NatureAttrId,DisciplineAttrId for DefWithBodyId);
impl TryFrom<ScopeDefItem> for DefWithBodyId {
    type Error = ();
    fn try_from(src: ScopeDefItem) -> Result<DefWithBodyId, ()> {
        let res = match src {
            ScopeDefItem::VarId(var) => var.into(),
            ScopeDefItem::ParamId(param) => param.into(),
            ScopeDefItem::FunctionId(fun) => fun.into(),
            ScopeDefItem::NatureAttrId(attr) => attr.into(),
            _ => return Err(()),
        };
        Ok(res)
    }
}
