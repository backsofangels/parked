//! The stacks of one dump merged into a tree.

use crate::Dump;
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct Flame {
    /// Thread indexes: the threads of a node are `order[start..start + count]`.
    pub order: Vec<usize>,
    /// Preorder, outermost frame first; siblings by count descending, then name.
    pub nodes: Vec<Node>,
    pub without_stack: usize,
    pub hidden_nodes: usize,
}

#[derive(Debug, Serialize)]
pub struct Node {
    pub name: String,
    pub depth: u32,
    pub start: u32,
    pub count: u32,
}

/// `threads` limits the graph to these indexes. Stub: always empty.
pub fn flame(dump: &Dump, threads: Option<&[usize]>) -> Flame {
    let _ = (dump, threads);
    Flame::default()
}
