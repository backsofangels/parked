//! The stacks of one dump merged into a tree.

use crate::{Dump, LineKind, method};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::HashMap;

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

/// Nodes sent to the UI at most.
const MAX_NODES: usize = 20_000;

#[derive(Default)]
struct Branch<'a> {
    name: &'a str,
    depth: u32,
    count: u32,
    children: Vec<usize>,
    /// Threads whose stack ends here.
    ends: Vec<usize>,
}

/// `threads` limits the graph to these indexes; invalid and repeated ones are ignored.
/// Frames are merged by method. No recursion: stacks can be very deep.
pub fn flame(dump: &Dump, threads: Option<&[usize]>) -> Flame {
    let mut wanted = vec![threads.is_none(); dump.threads.len()];
    for &i in threads.unwrap_or_default() {
        if let Some(w) = wanted.get_mut(i) {
            *w = true;
        }
    }
    let mut result = Flame::default();
    // Node 0 is the root, which is not part of the result.
    let mut trie = vec![Branch::default()];
    let mut index: HashMap<(usize, &str), usize> = HashMap::new();
    for (i, t) in dump.threads.iter().enumerate().filter(|(i, _)| wanted[*i]) {
        let mut at = 0;
        for line in t.stack.iter().rev().filter(|l| l.kind == LineKind::Frame) {
            let name = method(&line.text);
            at = *index.entry((at, name)).or_insert_with(|| {
                let next = trie.len();
                let depth = if at == 0 { 0 } else { trie[at].depth + 1 };
                trie.push(Branch { name, depth, ..Branch::default() });
                trie[at].children.push(next);
                next
            });
            trie[at].count += 1;
        }
        if at == 0 {
            result.without_stack += 1;
        } else {
            trie[at].ends.push(i);
        }
    }

    // Preorder: a node's own threads come first, then those of each child.
    let mut preorder = Vec::with_capacity(trie.len());
    let mut stack = vec![0];
    while let Some(n) = stack.pop() {
        let mut children = std::mem::take(&mut trie[n].children);
        // Reversed, as the stack gives the last one first.
        children.sort_by_key(|&c| Reverse((Reverse(trie[c].count), trie[c].name)));
        stack.extend(children);
        if n != 0 {
            preorder.push((n, result.order.len() as u32));
            result.order.append(&mut trie[n].ends);
        }
    }

    // A parent counts at least as much as its child and is less deep, so it always stays.
    let mut kept = vec![true; trie.len()];
    if preorder.len() > MAX_NODES {
        let mut ranked: Vec<usize> = preorder.iter().map(|p| p.0).collect();
        ranked.sort_by_key(|&n| (Reverse(trie[n].count), trie[n].depth));
        for &n in &ranked[MAX_NODES..] {
            kept[n] = false;
        }
        result.hidden_nodes = ranked.len() - MAX_NODES;
    }
    result.nodes = preorder
        .into_iter()
        .filter(|(n, _)| kept[*n])
        .map(|(n, start)| Node { name: trie[n].name.to_string(), depth: trie[n].depth, start, count: trie[n].count })
        .collect();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Format, StackLine, Thread};

    /// One thread per stack, innermost frame first.
    fn dump(stacks: &[&[&str]]) -> Dump {
        let mut dump = Dump::new(Format::HotSpot, "x");
        for frames in stacks {
            let mut t = Thread::new(String::new(), 1);
            t.stack = frames.iter().map(|f| StackLine { kind: LineKind::Frame, text: f.to_string() }).collect();
            dump.threads.push(t);
        }
        dump
    }

    fn rows(f: &Flame) -> Vec<(&str, u32, u32, u32)> {
        f.nodes.iter().map(|n| (n.name.as_str(), n.depth, n.start, n.count)).collect()
    }

    #[test]
    fn merges_by_method_and_counts_add_up() {
        let d = dump(&[&["b(B.java:1)", "run(R.java:1)"], &["run(R.java:2)"], &["a(A.java:1)", "run(R.java:3)"], &["b(B.java:9)", "run(R.java:1)"], &[], &["main"]]);
        let f = flame(&d, None);
        assert_eq!(rows(&f), [("run", 0, 0, 4), ("b", 1, 1, 2), ("a", 1, 3, 1), ("main", 0, 4, 1)]);
        assert_eq!(f.order, [1, 0, 3, 2, 5]);
        assert_eq!((f.without_stack, f.hidden_nodes), (1, 0));
    }

    #[test]
    fn limits_to_the_given_threads() {
        let d = dump(&[&["a"], &["b"], &[]]);
        let f = flame(&d, Some(&[1, 1, 99, 2]));
        assert_eq!(rows(&f), [("b", 0, 0, 1)]);
        assert_eq!((f.order, f.without_stack), (vec![1], 1));
        assert!(flame(&d, Some(&[])).nodes.is_empty());
    }

    #[test]
    fn large_inputs_finish() {
        let same: &[&str] = &["c", "b", "a"];
        let f = flame(&dump(&vec![same; 100_000]), None);
        assert_eq!((f.nodes.len(), f.order.len(), f.nodes[2].count), (3, 100_000, 100_000));

        let names: Vec<String> = (0..100_000).map(|i| format!("m{i}")).collect();
        let deep: Vec<&str> = names.iter().map(String::as_str).collect();
        let f = flame(&dump(&[&deep]), None);
        assert_eq!((f.nodes.len(), f.hidden_nodes), (MAX_NODES, 80_000));
        assert!(f.nodes.iter().enumerate().all(|(i, n)| n.depth == i as u32));
        assert_eq!(f.order, [0]);
    }
}
