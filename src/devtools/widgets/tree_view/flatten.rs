use super::{TreeNode, TreeRowMeta};

#[derive(Clone)]
pub(crate) struct FlatRow {
    pub(crate) node_id: String,
    pub(crate) path: Vec<usize>,
    pub(crate) meta: TreeRowMeta,
}

pub(crate) fn node_by_path<'a, T>(
    nodes: &'a [TreeNode<T>],
    path: &[usize],
) -> Option<&'a TreeNode<T>> {
    let (first, rest) = path.split_first()?;
    let node = nodes.get(*first)?;
    if rest.is_empty() {
        Some(node)
    } else {
        node_by_path(&node.children, rest)
    }
}

pub(crate) fn rebuild_flat_rows<T>(nodes: &[TreeNode<T>], row_height: f32, out: &mut Vec<FlatRow>) {
    out.clear();
    collect_flat_rows(
        nodes,
        &mut Vec::new(),
        &mut Vec::new(),
        row_height,
        &mut 0.0,
        out,
    );
}

/// Append one expanded subtree while preserving the caller's ancestor path and guide columns.
pub(crate) fn append_flat_rows<T>(
    nodes: &[TreeNode<T>],
    path: &mut Vec<usize>,
    ancestor_guides: &mut Vec<bool>,
    row_height: f32,
    start_y: f32,
    out: &mut Vec<FlatRow>,
) {
    collect_flat_rows(
        nodes,
        path,
        ancestor_guides,
        row_height,
        &mut { start_y },
        out,
    );
}

fn collect_flat_rows<T>(
    nodes: &[TreeNode<T>],
    path: &mut Vec<usize>,
    ancestor_guides: &mut Vec<bool>,
    row_height: f32,
    cursor_y: &mut f32,
    out: &mut Vec<FlatRow>,
) {
    for (index, node) in nodes.iter().enumerate() {
        path.push(index);
        out.push(FlatRow {
            node_id: node.id.clone(),
            path: path.clone(),
            meta: TreeRowMeta {
                depth: path.len() - 1,
                top: *cursor_y,
                row_height,
                has_children: node.is_branch(),
                expanded: node.expanded.get_val(),
                guide_columns: ancestor_guides.clone(),
            },
        });
        *cursor_y += row_height;

        if node.is_expanded() {
            ancestor_guides.push(node.show_guide.get_val() && node.is_branch());
            collect_flat_rows(
                &node.children,
                path,
                ancestor_guides,
                row_height,
                cursor_y,
                out,
            );
            ancestor_guides.pop();
        }
        path.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::widgets::tree_view::TreeNode;

    #[test]
    fn rebuilding_projection_removes_collapsed_descendants_without_losing_nested_state() {
        let nodes = [TreeNode::branch(
            "root",
            (),
            true,
            vec![TreeNode::branch(
                "child",
                (),
                true,
                vec![TreeNode::leaf("grandchild", ())],
            )],
        )];
        let mut rows = Vec::new();
        rebuild_flat_rows(&nodes, 30.0, &mut rows);
        assert_eq!(rows.len(), 3);

        nodes[0].set_expanded(false);
        rebuild_flat_rows(&nodes, 30.0, &mut rows);
        assert_eq!(rows.len(), 1);

        nodes[0].set_expanded(true);
        rebuild_flat_rows(&nodes, 30.0, &mut rows);
        assert_eq!(rows.len(), 3);
    }
}
