use std::sync::Arc;

use hir_def::db::{
    AliasParamInput, BodyInput, BranchInput, DisciplineInput, HirDefDB, NatureAttrInput,
};
use hir_def::nameres::{ResolvedPath, ScopeDefItem};
use hir_def::{
    AliasParamId, BranchId, DefWithBodyId, DisciplineId, Lookup, NatureAttrId, NodeId, ParamId,
    ParamSysFun, Type,
};
use stdx::Upcast;

use crate::inference::InferenceResult;
use crate::lower::{BranchTy, DisciplineTy, NatureKey, NatureTy};

#[derive(Debug, PartialEq, Eq, Clone, Hash)]
pub struct LimitSignature {
    pub name: String,
    pub num_args: u32,
}

#[salsa::db]
impl<T: HirDefDB + Upcast<dyn HirDefDB>> HirTyDB for T {
    fn as_hir_ty_db(&self) -> &dyn HirTyDB {
        self
    }
}

#[salsa::db]
pub trait HirTyDB: HirDefDB + Upcast<dyn HirDefDB> {
    fn as_hir_ty_db(&self) -> &dyn HirTyDB;

    fn nature_info(&self, nature: NatureKey) -> Arc<NatureTy> {
        let db = self.as_hir_ty_db();
        nature_info_query(db, NatureInput::new(db, nature))
    }

    fn discipline_info(&self, nature: DisciplineId) -> Arc<DisciplineTy> {
        let db = self.as_hir_ty_db();
        discipline_info_query(db, DisciplineInput::new(db, nature))
    }

    fn branch_info(&self, branch: BranchId) -> Option<Arc<BranchTy>> {
        let db = self.as_hir_ty_db();
        branch_info_query(db, BranchInput::new(db, branch))
    }

    fn inference_result(&self, id: DefWithBodyId) -> Arc<InferenceResult> {
        let db = self.as_hir_ty_db();
        inference_result_query(db, BodyInput::new(db, id))
    }

    fn nature_attr_ty(&self, id: NatureAttrId) -> Option<Type> {
        let db = self.as_hir_ty_db();
        nature_attr_ty_query(db, NatureAttrInput::new(db, id))
    }

    fn resolve_alias(&self, id: AliasParamId) -> Option<Alias> {
        let db = self.as_hir_ty_db();
        resolve_alias_query(db, AliasParamInput::new(db, id))
    }

    fn node_discipline(&self, node: NodeId) -> Option<DisciplineId> {
        let db = self.as_hir_ty_db();
        node_discipline(db, node)
    }

    fn param_ty(&self, param: ParamId) -> Type {
        let db = self.as_hir_ty_db();
        param_ty(db, param)
    }

    fn known_limit_functions(&self) -> Option<Arc<[LimitSignature]>> {
        let db = self.as_hir_ty_db();
        SemanticOptions::get(db).known_limit_functions(db)
    }

    fn full_semantics(&self) -> bool {
        let db = self.as_hir_ty_db();
        SemanticOptions::get(db).full_semantics(db)
    }

    fn ieee1364(&self) -> bool {
        let db = self.as_hir_ty_db();
        SemanticOptions::get(db).ieee1364(db)
    }
}

#[salsa::interned]
struct NatureInput<'db> {
    #[returns(copy)]
    key: NatureKey,
}

#[salsa::tracked(returns(clone), cycle_result = |db, _, input: NatureInput<'_>| NatureTy::obtain(db, input.key(db), false))]
fn nature_info_query(db: &dyn HirTyDB, nature: NatureInput<'_>) -> Arc<NatureTy> {
    NatureTy::nature_info_query(db, nature.key(db))
}

#[salsa::tracked(returns(clone))]
fn discipline_info_query(db: &dyn HirTyDB, nature: DisciplineInput<'_>) -> Arc<DisciplineTy> {
    DisciplineTy::discipline_info_query(db, nature.key(db))
}

#[salsa::tracked(returns(clone))]
fn branch_info_query(db: &dyn HirTyDB, branch: BranchInput<'_>) -> Option<Arc<BranchTy>> {
    BranchTy::branch_info_query(db, branch.key(db))
}

#[salsa::tracked(returns(clone))]
fn inference_result_query(db: &dyn HirTyDB, id: BodyInput<'_>) -> Arc<InferenceResult> {
    InferenceResult::infere_body_query(db, id.key(db))
}

#[salsa::tracked(returns(clone), cycle_result = |_, _, _| None)]
fn nature_attr_ty_query(db: &dyn HirTyDB, id: NatureAttrInput<'_>) -> Option<Type> {
    nature_attr_ty(db, id.key(db))
}

#[salsa::tracked(returns(clone), cycle_result = |_, _, _| Some(Alias::Cycel))]
fn resolve_alias_query(db: &dyn HirTyDB, id: AliasParamInput<'_>) -> Option<Alias> {
    resolve_alias(db, id.key(db))
}

fn nature_attr_ty(db: &dyn HirTyDB, id: NatureAttrId) -> Option<Type> {
    let body = db.body(id.into());
    let expr = body.stmts[body.entry_stmts[0]].unwrap_expr();
    db.inference_result(id.into()).expr_types.get(expr).and_then(|ty| ty.to_value())
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub enum Alias {
    Cycel,
    Param(ParamId),
    ParamSysFun(ParamSysFun),
}

// TODO validate
// TODO allow $mfactor etc
fn resolve_alias(db: &dyn HirTyDB, id: AliasParamId) -> Option<Alias> {
    let loc = id.lookup(db.upcast());
    let data = db.alias_data(id);
    match loc.scope.resolve_path(db.upcast(), data.src.as_ref()?).ok()? {
        ResolvedPath::ScopeDefItem(ScopeDefItem::ParamId(param)) => Some(Alias::Param(param)),
        ResolvedPath::ScopeDefItem(ScopeDefItem::ParamSysFun(param)) => {
            Some(Alias::ParamSysFun(param))
        }
        ResolvedPath::ScopeDefItem(ScopeDefItem::AliasParamId(alias)) => db.resolve_alias(alias),
        _ => None,
    }
}

fn node_discipline(db: &dyn HirTyDB, node: NodeId) -> Option<DisciplineId> {
    let def_map = node.lookup(db.upcast()).module.lookup(db.upcast()).scope.def_map(db.upcast());
    let node = db.node_data(node);
    let discipline = node.discipline.as_ref()?;
    def_map.resolve_local_item_in_scope(def_map.root(), discipline).ok()
}

fn param_ty(db: &dyn HirTyDB, param: ParamId) -> Type {
    match db.param_data(param).ty.clone() {
        Some(ty) => ty,
        None => {
            let default_expr = db.param_exprs(param).default;
            db.inference_result(param.into()).expr_types[default_expr]
                .to_value()
                .unwrap_or(Type::Err)
        }
    }
}

#[salsa::input(singleton)]
pub struct SemanticOptions {
    #[returns(clone)]
    pub known_limit_functions: Option<Arc<[LimitSignature]>>,
    #[returns(copy)]
    pub full_semantics: bool,
    #[returns(copy)]
    pub ieee1364: bool,
}
