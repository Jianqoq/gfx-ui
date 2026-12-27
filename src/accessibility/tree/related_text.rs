//! Materialize platform text from declared relationships without reading painted glyphs.
use accesskit::{Node, NodeId, Role};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::semantics::{AutomationNodeId, SemanticNameSources};

pub(super) fn project(
    nodes: &mut FxHashMap<NodeId, Node>,
    order: &[NodeId],
    sources: &SemanticNameSources,
) {
    let mut wanted = FxHashSet::default();
    let mut captions = FxHashMap::default();
    let mut cell_contents = false;
    for (&id, node) in nodes.iter() {
        wanted.extend(
            node.labelled_by()
                .iter()
                .chain(node.described_by())
                .copied(),
        );
        cell_contents |= names_from_cell_contents(node);
        if node.role() == Role::Table
            && let Some(&caption) = node.children().iter().find(|id| {
                nodes
                    .get(id)
                    .is_some_and(|child| child.role() == Role::Caption && !child.is_hidden())
            })
        {
            wanted.insert(caption);
            captions.insert(id, caption);
        }
    }
    if wanted.is_empty() && sources.related_text.hidden.is_empty() && !cell_contents {
        return;
    }
    let mut reader = Text {
        nodes,
        sources,
        captions: &captions,
        wanted,
        memo: FxHashMap::default(),
    };
    let mut updates = Vec::new();
    for id in order {
        let node = &reader.nodes[id];
        let owner = AutomationNodeId(id.0);
        let labels = reader
            .sources
            .related_text
            .labels
            .get(&owner)
            .map_or(&[][..], Vec::as_slice);
        let descriptions = reader
            .sources
            .related_text
            .descriptions
            .get(&owner)
            .map_or(&[][..], Vec::as_slice);
        let has_label = !node.labelled_by().is_empty() || !labels.is_empty();
        let has_description = !node.described_by().is_empty() || !descriptions.is_empty();
        let caption = captions.get(id);
        let from_cell = names_from_cell_contents(node);
        if !has_label && !has_description && caption.is_none() && !from_cell {
            continue;
        }
        // Native label fallback omits the enclosed control's value and subtree.
        let excluded = sources
            .label_content_exclusions
            .contains(&owner)
            .then_some(*id);
        let mut label = has_label.then(|| reader.read(node.labelled_by(), labels, excluded));
        let mut description = has_description
            .then(|| reader.read(node.described_by(), descriptions, None))
            .filter(|s| !s.is_empty());
        if (caption.is_some() || from_cell)
            && label.as_deref().is_none_or(|text| text.trim().is_empty())
        {
            label = authored_label(node).map(str::to_owned);
        }
        if from_cell && label.is_none() {
            let contents = reader.read(node.children(), &[], Some(*id));
            if !contents.trim().is_empty() {
                label = Some(contents);
            }
        }
        if let Some(&caption) = caption {
            description = description.filter(|text| !text.trim().is_empty());
            // A native caption supplies the name unless an authored source already did.
            // In that case it supplies the description, behind authored descriptions.
            if label.is_none() || !has_description {
                let caption = reader.read(&[caption], &[], None);
                if !caption.trim().is_empty() {
                    if label.is_none() {
                        label = Some(caption);
                    } else {
                        description = Some(caption);
                    }
                }
            }
        }
        updates.push((*id, node.role() == Role::Label, label, description));
    }
    for (id, is_text, label, description) in updates {
        let node = nodes.get_mut(&id).unwrap();
        if let Some(label) = label {
            // AccessKit's direct label wins over labelled_by; publish the resolved related
            // text, not the author's weaker fallback. Label roles expose that text as value.
            if is_text {
                node.set_value(label);
            } else {
                node.set_label(label);
            }
        }
        if let Some(description) = description {
            // Native UIA reads description, not the described_by relation by itself.
            node.set_description(description);
        }
    }
}

fn names_from_cell_contents(node: &Node) -> bool {
    matches!(
        node.role(),
        Role::Cell | Role::RowHeader | Role::ColumnHeader
    ) && !node.children().is_empty()
        && !node.is_hidden()
}

fn authored_label(node: &Node) -> Option<&str> {
    node.label().filter(|text| !text.trim().is_empty())
}

struct Text<'a> {
    nodes: &'a FxHashMap<NodeId, Node>,
    sources: &'a SemanticNameSources,
    captions: &'a FxHashMap<NodeId, NodeId>,
    wanted: FxHashSet<NodeId>,
    memo: FxHashMap<NodeId, String>,
}
enum Step {
    Enter {
        id: NodeId,
        from_content: bool,
    },
    TableNameFallback {
        id: NodeId,
        start: usize,
    },
    Exit {
        id: NodeId,
        start: usize,
        cycles: usize,
        memoize: bool,
    },
}

fn visit<'a>(
    ids: &'a [NodeId],
    referenced: &'a [AutomationNodeId],
    from_content: bool,
) -> impl Iterator<Item = Step> + 'a {
    let ids = if referenced.is_empty() { ids } else { &[] };
    ids.iter()
        .copied()
        .chain(referenced.iter().map(|id| NodeId(id.0)))
        .rev()
        .map(move |id| Step::Enter { id, from_content })
}

impl Text<'_> {
    fn read_table_name(&self, id: NodeId, output: &mut String, work: &mut Vec<Step>) {
        if let Some(name) = authored_label(&self.nodes[&id]) {
            append(output, name);
        } else if let Some(&caption) = self.captions.get(&id) {
            work.push(Step::Enter {
                id: caption,
                from_content: false,
            });
        }
    }

    fn read(
        &mut self,
        ids: &[NodeId],
        referenced: &[AutomationNodeId],
        excluded: Option<NodeId>,
    ) -> String {
        let mut work: Vec<_> = visit(ids, referenced, false).collect();
        let mut active = FxHashSet::default();
        let mut cycles = 0;
        let mut output = String::new();
        while let Some(step) = work.pop() {
            match step {
                Step::TableNameFallback { id, start } => {
                    if output[start..].trim().is_empty() {
                        output.truncate(start);
                        self.read_table_name(id, &mut output, &mut work);
                    }
                }
                Step::Enter { id, from_content } => {
                    if excluded == Some(id) {
                        continue;
                    }
                    if let Some(text) = self
                        .sources
                        .related_text
                        .hidden
                        .get(&AutomationNodeId(id.0))
                    {
                        append(&mut output, text);
                        continue;
                    }
                    let memoize = excluded.is_none() && !from_content;
                    if memoize && let Some(text) = self.memo.get(&id) {
                        append(&mut output, text);
                        continue;
                    }
                    if !active.insert(id) {
                        cycles += 1;
                        continue;
                    }
                    let Some(node) = self.nodes.get(&id).filter(|n| !n.is_hidden()) else {
                        active.remove(&id);
                        continue;
                    };
                    work.push(Step::Exit {
                        id,
                        start: output.len(),
                        cycles,
                        memoize,
                    });
                    // A reference to a content-bearing label already started name traversal.
                    // Read the enclosed control's own name instead of following its backlink.
                    let labels = self
                        .sources
                        .related_text
                        .labels
                        .get(&AutomationNodeId(id.0))
                        .map_or(&[][..], Vec::as_slice);
                    if !from_content && (!node.labelled_by().is_empty() || !labels.is_empty()) {
                        if node.role() == Role::Table {
                            work.push(Step::TableNameFallback {
                                id,
                                start: output.len(),
                            });
                        }
                        work.extend(visit(node.labelled_by(), labels, false));
                    } else if self.sources.from_contents.contains(&AutomationNodeId(id.0)) {
                        append(
                            &mut output,
                            node.label().or_else(|| node.value()).unwrap_or_default(),
                        );
                        work.extend(visit(node.children(), &[], true));
                    } else if node.role() == Role::Table {
                        // A nested document table contributes its own accessible name.
                        // Traversing its rows here would expand an enclosing cell's name.
                        self.read_table_name(id, &mut output, &mut work);
                    } else if let Some(text) = node.label().or_else(|| node.value()) {
                        // Conversion has already masked protected input values.
                        append(&mut output, text);
                    } else {
                        work.extend(visit(node.children(), &[], from_content));
                    }
                }
                Step::Exit {
                    id,
                    start,
                    cycles: before,
                    memoize,
                } => {
                    active.remove(&id);
                    // Cyclic, owner-specific and content-scoped reads cannot supply ordinary
                    // references. Cache only declared targets, avoiding quadratic intermediate
                    // strings in deep, otherwise unnamed forms.
                    if memoize && before == cycles && self.wanted.contains(&id) {
                        let begin = if output.len() > start && start > 0 {
                            start + 1
                        } else {
                            start
                        };
                        self.memo.insert(id, output[begin..].to_owned());
                    }
                }
            }
        }
        output
    }
}
fn append(output: &mut String, text: &str) {
    if text.is_empty() {
        return;
    }
    if !output.is_empty() {
        output.push(' ');
    }
    output.push_str(text);
}
