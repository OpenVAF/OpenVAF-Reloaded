use std::sync::Arc;

use basedb::{BaseDB, FileId};
use stdx::Upcast;

use crate::body::{Body, BodySourceMap, ParamExprs};
use crate::data::{
    AliasParamData, BranchData, DisciplineData, FunctionData, ModuleData, NatureData, NodeData,
    ParamData, VarData,
};
use crate::item_tree::ndatable::NDATable;
use crate::item_tree::ItemTree;
use crate::nameres::{DefMap, ScopeOrigin};
use crate::{
    AliasParamId, BlockId, BranchId, DefWithBodyId, DisciplineId, FunctionId, ModuleId, NatureId,
    NodeId, ParamId, VarId,
};

#[salsa::db]
pub trait HirDefDB: BaseDB + Upcast<dyn BaseDB> {
    fn as_hir_def_db(&self) -> &dyn HirDefDB;
    fn interners(&self) -> &crate::Interners;

    fn nda_table(&self, root_file: FileId) -> Arc<NDATable> {
        let db = self.as_hir_def_db();
        nda_table_query(db, RootInput::new(db, root_file))
    }

    fn item_tree(&self, root_file: FileId) -> Arc<ItemTree> {
        let db = self.as_hir_def_db();
        item_tree_query(db, RootInput::new(db, root_file))
    }

    fn def_map(&self, root_file: FileId) -> Arc<DefMap> {
        let db = self.as_hir_def_db();
        def_map_query(db, RootInput::new(db, root_file))
    }

    fn block_def_map(&self, block: BlockId) -> Option<Arc<DefMap>> {
        let db = self.as_hir_def_db();
        block_def_map_query(db, BlockInput::new(db, block))
    }

    fn function_def_map(&self, fun: FunctionId) -> Arc<DefMap> {
        let db = self.as_hir_def_db();
        function_def_map_query(db, FunctionInput::new(db, fun))
    }

    fn body_with_sourcemap(&self, id: DefWithBodyId) -> (Arc<Body>, Arc<BodySourceMap>) {
        let db = self.as_hir_def_db();
        body_with_sourcemap_query(db, BodyInput::new(db, id))
    }

    fn param_body_with_sourcemap(
        &self,
        id: ParamId,
    ) -> (Arc<Body>, Arc<BodySourceMap>, ParamExprs) {
        let db = self.as_hir_def_db();
        param_body_with_sourcemap_query(db, ParamInput::new(db, id))
    }

    fn param_exprs(&self, id: ParamId) -> ParamExprs {
        let db = self.as_hir_def_db();
        param_exprs_query(db, ParamInput::new(db, id))
    }

    fn body(&self, id: DefWithBodyId) -> Arc<Body> {
        let db = self.as_hir_def_db();
        body_query(db, BodyInput::new(db, id))
    }

    fn body_source_map(&self, def: DefWithBodyId) -> Arc<BodySourceMap> {
        let db = self.as_hir_def_db();
        body_source_map(db, def)
    }

    fn discipline_data(&self, discipline: DisciplineId) -> Arc<DisciplineData> {
        let db = self.as_hir_def_db();
        discipline_data_query(db, DisciplineInput::new(db, discipline))
    }

    fn nature_data(&self, nature: NatureId) -> Arc<NatureData> {
        let db = self.as_hir_def_db();
        nature_data_query(db, NatureInput::new(db, nature))
    }

    fn var_data(&self, var: VarId) -> Arc<VarData> {
        let db = self.as_hir_def_db();
        var_data_query(db, VarInput::new(db, var))
    }

    fn param_data(&self, param: ParamId) -> Arc<ParamData> {
        let db = self.as_hir_def_db();
        param_data_query(db, ParamInput::new(db, param))
    }

    fn node_data(&self, node: NodeId) -> Arc<NodeData> {
        let db = self.as_hir_def_db();
        node_data_query(db, NodeInput::new(db, node))
    }

    fn branch_data(&self, node: BranchId) -> Arc<BranchData> {
        let db = self.as_hir_def_db();
        branch_data_query(db, BranchInput::new(db, node))
    }

    fn function_data(&self, node: FunctionId) -> Arc<FunctionData> {
        let db = self.as_hir_def_db();
        function_data_query(db, FunctionInput::new(db, node))
    }

    fn alias_data(&self, param: AliasParamId) -> Arc<AliasParamData> {
        let db = self.as_hir_def_db();
        alias_data_query(db, AliasParamInput::new(db, param))
    }

    fn module_data(&self, module: ModuleId) -> Arc<ModuleData> {
        let db = self.as_hir_def_db();
        module_data_query(db, ModuleInput::new(db, module))
    }

    fn find_module(&self, root_file: FileId) -> ModuleId {
        let db = self.as_hir_def_db();
        find_module(db, root_file)
    }
}

#[salsa::tracked(returns(clone))]
fn nda_table_query(db: &dyn HirDefDB, root_file: RootInput<'_>) -> Arc<NDATable> {
    NDATable::nda_table_query(db, root_file.key(db))
}

#[salsa::tracked(returns(clone))]
fn item_tree_query(db: &dyn HirDefDB, root_file: RootInput<'_>) -> Arc<ItemTree> {
    ItemTree::file_item_tree_query(db, root_file.key(db))
}

#[salsa::tracked(returns(clone))]
fn def_map_query(db: &dyn HirDefDB, root_file: RootInput<'_>) -> Arc<DefMap> {
    DefMap::def_map_query(db, root_file.key(db))
}

#[salsa::tracked(returns(clone))]
fn block_def_map_query(db: &dyn HirDefDB, block: BlockInput<'_>) -> Option<Arc<DefMap>> {
    DefMap::block_def_map_query(db, block.key(db))
}

#[salsa::tracked(returns(clone))]
fn function_def_map_query(db: &dyn HirDefDB, fun: FunctionInput<'_>) -> Arc<DefMap> {
    DefMap::function_def_map_query(db, fun.key(db))
}

#[salsa::tracked(returns(clone))]
fn body_with_sourcemap_query(
    db: &dyn HirDefDB,
    id: BodyInput<'_>,
) -> (Arc<Body>, Arc<BodySourceMap>) {
    Body::body_with_sourcemap_query(db, id.key(db))
}

#[salsa::tracked(returns(clone))]
fn param_body_with_sourcemap_query(
    db: &dyn HirDefDB,
    id: ParamInput<'_>,
) -> (Arc<Body>, Arc<BodySourceMap>, ParamExprs) {
    Body::param_body_with_sourcemap_query(db, id.key(db))
}

#[salsa::tracked(returns(clone))]
fn param_exprs_query(db: &dyn HirDefDB, id: ParamInput<'_>) -> ParamExprs {
    param_exprs(db, id.key(db))
}

#[salsa::tracked(returns(clone))]
fn body_query(db: &dyn HirDefDB, id: BodyInput<'_>) -> Arc<Body> {
    body(db, id.key(db))
}

#[salsa::tracked(returns(clone))]
fn discipline_data_query(
    db: &dyn HirDefDB,
    discipline: DisciplineInput<'_>,
) -> Arc<DisciplineData> {
    DisciplineData::discipline_data_query(db, discipline.key(db))
}

#[salsa::tracked(returns(clone))]
fn nature_data_query(db: &dyn HirDefDB, nature: NatureInput<'_>) -> Arc<NatureData> {
    NatureData::nature_data_query(db, nature.key(db))
}

#[salsa::tracked(returns(clone))]
fn var_data_query(db: &dyn HirDefDB, var: VarInput<'_>) -> Arc<VarData> {
    VarData::var_data_query(db, var.key(db))
}

#[salsa::tracked(returns(clone))]
fn param_data_query(db: &dyn HirDefDB, param: ParamInput<'_>) -> Arc<ParamData> {
    ParamData::param_data_query(db, param.key(db))
}

#[salsa::tracked(returns(clone))]
fn node_data_query(db: &dyn HirDefDB, node: NodeInput<'_>) -> Arc<NodeData> {
    NodeData::node_data_query(db, node.key(db))
}

#[salsa::tracked(returns(clone))]
fn branch_data_query(db: &dyn HirDefDB, node: BranchInput<'_>) -> Arc<BranchData> {
    BranchData::branch_data_query(db, node.key(db))
}

#[salsa::tracked(returns(clone))]
fn function_data_query(db: &dyn HirDefDB, node: FunctionInput<'_>) -> Arc<FunctionData> {
    FunctionData::function_data_query(db, node.key(db))
}

#[salsa::tracked(returns(clone))]
fn alias_data_query(db: &dyn HirDefDB, param: AliasParamInput<'_>) -> Arc<AliasParamData> {
    AliasParamData::alias_data_query(db, param.key(db))
}

#[salsa::tracked(returns(clone))]
fn module_data_query(db: &dyn HirDefDB, module: ModuleInput<'_>) -> Arc<ModuleData> {
    ModuleData::module_data_query(db, module.key(db))
}

fn body_source_map(db: &dyn HirDefDB, def: DefWithBodyId) -> Arc<BodySourceMap> {
    db.body_with_sourcemap(def).1
}

fn body(db: &dyn HirDefDB, def: DefWithBodyId) -> Arc<Body> {
    db.body_with_sourcemap(def).0
}

fn param_exprs(db: &dyn HirDefDB, param: ParamId) -> ParamExprs {
    db.param_body_with_sourcemap(param).2
}

pub fn find_module(db: &dyn HirDefDB, root_file: FileId) -> ModuleId {
    let def_map = db.def_map(root_file);
    let root = def_map.entry();
    def_map[root]
        .children
        .values()
        .find_map(|scope| {
            if let ScopeOrigin::Module(module) = def_map[*scope].origin {
                Some(module)
            } else {
                None
            }
        })
        .expect("No Module found")
}

// These handles borrow Salsa storage only while a query is active. The
// underlying HIR ids remain plain values in owned syntax and MIR structures.
macro_rules! query_key {
    ($vis:vis $name:ident, $ty:ty) => {
        #[salsa::interned]
        $vis struct $name<'db> {
            #[returns(copy)]
            $vis key: $ty,
        }
    };
}

query_key!(RootInput, FileId);
query_key!(pub BodyInput, DefWithBodyId);
query_key!(pub NatureAttrInput, crate::NatureAttrId);
query_key!(BlockInput, BlockId);
query_key!(FunctionInput, FunctionId);
query_key!(ParamInput, ParamId);
query_key!(pub DisciplineInput, DisciplineId);
query_key!(NatureInput, NatureId);
query_key!(VarInput, VarId);
query_key!(NodeInput, NodeId);
query_key!(pub BranchInput, BranchId);
query_key!(pub AliasParamInput, AliasParamId);
query_key!(ModuleInput, ModuleId);
