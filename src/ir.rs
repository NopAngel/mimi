use std::collections::{HashMap, HashSet};
use crate::vars::Vars;

#[derive(Debug, Clone, PartialEq)]
pub enum TargetVarOp {
    Set(String),
    Append(String),
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub targets: Vec<String>,
    pub prereqs: Vec<String>,
    pub order_only: Vec<String>,
    pub recipes: Vec<String>,
    pub is_pattern: bool,
    pub line: usize,
}

#[derive(Debug, Default, Clone)]
pub struct Parsed {
    pub rules: Vec<Rule>,
    pub vars: Vars,
    pub phony: HashSet<String>,
    pub first_target: Option<String>,
    pub target_vars: HashMap<String, Vec<(String, TargetVarOp)>>,
    pub vpath_rules: Vec<(String, Vec<String>)>,
    /// Optional cost metadata: target -> (time_secs, money)
    pub costs: HashMap<String, (f32, f32)>,
}
