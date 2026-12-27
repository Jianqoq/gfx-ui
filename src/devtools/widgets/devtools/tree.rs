use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

use crate::devtools::widgets::{
    scroll_area::ScrollAreaController,
    virtual_tree_view::{
        TreeNode, VirtualTreeRevealAlignment, VirtualTreeView, VirtualTreeViewController,
    },
};
use gfx_ui::{
    build::{BuildContext, ElementSetup, Widget},
    devtools::{
        DevtoolsSelection, DevtoolsSession, DevtoolsTraceKey, DevtoolsTreeElement,
        DevtoolsTreeSnapshot,
    },
    layout::StyleExt,
    macros::component,
    prelude::pct,
    var::{DerivedCell, State, WatchHandle},
};

use super::{theme::TREE_SURFACE, tree_row::DevtoolsTreeRow};

#[cfg(test)]
mod lifecycle_tests;

#[derive(Clone)]
pub(super) struct DevtoolsTreeItem {
    pub(super) label: String,
    pub(super) widget_type: String,
    pub(super) hidden: bool,
    selection: DevtoolsSelection,
}

#[derive(Default)]
struct TreeModelWatches {
    generation: Rc<()>,
    session: Option<DevtoolsSession>,
    handles: Vec<WatchHandle>,
}

#[component(initialize: initialize_model_owner, hierarchy: tree)]
pub(super) struct DevtoolsElementsContent {
    #[default(build_ctx.error_reporter())]
    reveal_errors: gfx_ui::errors::FrameErrorReporter,
    #[child]
    pub(super) tree: VirtualTreeView<DevtoolsTreeRow, DevtoolsTreeItem>,

    #[default(State::new(Vec::new()))]
    items: State<Vec<TreeNode<DevtoolsTreeItem>>>,
    #[default(DerivedCell::new(None))]
    selected_key: DerivedCell<Option<DevtoolsTraceKey>>,
    #[default(DerivedCell::new(None))]
    hovered_key: DerivedCell<Option<DevtoolsTraceKey>>,
    #[default(Rc::new(RefCell::new(Some(TreeModelWatches::default()))))]
    model_watches: Rc<RefCell<Option<TreeModelWatches>>>,
    #[default(Rc::new(Cell::new(false)))]
    suppress_selection_reveal: Rc<Cell<bool>>,
}

pub(super) struct DevtoolsElementsModel<'a> {
    pub(super) session: &'a DevtoolsSession,
    pub(super) scroll: ScrollAreaController,
}

impl DevtoolsElementsContent {
    fn initialize_model_owner(&mut self, ctx: &mut BuildContext) -> anyhow::Result<()> {
        self.tree.watch_invalidate(&self.selected_key)?;
        self.tree.watch_invalidate(&self.hovered_key)?;
        let watches = self.model_watches.clone();
        let selected = self.selected_key.clone();
        let hovered = self.hovered_key.clone();
        let errors = self.reveal_errors.clone();
        ctx.on_unmount(self.id(), move |_| {
            // The node owns the model observers, even if its widget box survives. Dropping the
            // generation first also cancels observers retained by the current source dispatch.
            drop(watches.take());
            selected.clear_bindings();
            hovered.clear_bindings();
            errors.clear();
            Ok(())
        })
    }
}

impl ElementSetup for DevtoolsElementsContent {
    type StyleArgs<'a> = ();
    type ThemeArgs<'a> = ();
    type ModelArgs<'a> = DevtoolsElementsModel<'a>;
    type EventArgs<'a> = ();

    fn setup_styles(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.tree.setup_styles(())?;
        self.tree
            .width(pct(100.0))
            .row_height(30.0)?
            .mount_row(|ctx, row| row.setup(ctx, (), (), (), ()));
        Ok(())
    }

    fn setup_model(
        self: &mut Box<Self>,
        model: DevtoolsElementsModel<'_>,
    ) -> gfx_ui::errors::Result<()> {
        let watches = TreeModelWatches {
            session: Some(model.session.clone()),
            ..TreeModelWatches::default()
        };
        let generation = Rc::downgrade(&watches.generation);
        let retired = {
            let mut owned = self.model_watches.borrow_mut();
            let current = owned
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("removed Devtools content cannot bind a model"))?;
            std::mem::replace(current, watches)
        };
        drop(retired);
        self.reveal_errors.clear();
        self.selected_key.clear_bindings();
        self.hovered_key.clear_bindings();
        self.tree.attach_scroll_area(model.scroll)?;
        self.tree
            .automation_id("devtools-element-tree")
            .accessible_name("Inspected element hierarchy");

        let selected = model.session.selection_state();
        let hovered = model.session.hovered_state();
        self.selected_key.bind_state(&selected, |selection| {
            selection.get_ref().as_ref().map(selection_key)
        });
        self.hovered_key.bind_state(&hovered, |selection| {
            selection.get_ref().as_ref().map(selection_key)
        });

        let selected_for_rows = selected.clone();
        let hovered_for_rows = hovered.clone();
        self.tree
            .items(&self.items)?
            .bind_row(move |_, _, node, meta, row| {
                let selected = selected_for_rows.get_ref();
                let hovered = hovered_for_rows.get_ref();
                row.bind(
                    &node.id,
                    &node.item,
                    meta,
                    selected
                        .as_ref()
                        .is_some_and(|current| same_element(current, &node.item.selection)),
                    hovered
                        .as_ref()
                        .is_some_and(|current| same_element(current, &node.item.selection)),
                );
                Ok(())
            });

        let tree = model.session.tree_state();
        refresh_items(&self.items, tree.get_ref().as_ref());
        let reveal = self.tree.controller();
        reveal_current_selection(&selected, &reveal)?;

        let reveal_selection = selected.clone();
        let reveal_controller = reveal.clone();
        let suppress_reveal = Rc::clone(&self.suppress_selection_reveal);
        let reveal_errors = self.reveal_errors.clone();
        let selection_generation = generation.clone();
        let selection_watch = model.session.selection_revision_state().watch(move |_| {
            if suppress_reveal.get() {
                return;
            }
            observe_reveal(
                &reveal_selection,
                &reveal_controller,
                &reveal_errors,
                &selection_generation,
            );
        });

        let items = self.items.clone();
        let watched_tree = tree.clone();
        let tree_selection = selected;
        let tree_reveal = reveal;
        let reveal_errors = self.reveal_errors.clone();
        let tree_watch = tree.watch(move || {
            if generation.upgrade().is_none() {
                return;
            }
            refresh_items(&items, watched_tree.get_ref().as_ref());
            observe_reveal(&tree_selection, &tree_reveal, &reveal_errors, &generation);
        });
        self.model_watches
            .borrow_mut()
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Devtools content was removed during model setup"))?
            .handles = vec![selection_watch, tree_watch];
        Ok(())
    }

    fn setup_theme(self: &mut Box<Self>, _: ()) -> gfx_ui::errors::Result<()> {
        self.tree.surface_color(TREE_SURFACE);
        Ok(())
    }

    fn setup_events(
        self: &mut Box<Self>,
        ctx: &mut BuildContext,
        _: (),
    ) -> gfx_ui::errors::Result<()> {
        let items = self.items.clone();
        let model = self.model_watches.clone();
        let suppress_reveal = Rc::clone(&self.suppress_selection_reveal);
        self.tree.on_row_activated(move |_, node_id, _| {
            activate_selection(&items, &model, &suppress_reveal, node_id);
            Ok(())
        });
        self.tree.setup_events(ctx, ())
    }
}

fn activate_selection(
    items: &State<Vec<TreeNode<DevtoolsTreeItem>>>,
    model: &RefCell<Option<TreeModelWatches>>,
    suppress_reveal: &Cell<bool>,
    node_id: &str,
) {
    let selection = find_selection(items.get_ref().as_slice(), node_id).cloned();
    let session = model
        .borrow()
        .as_ref()
        .and_then(|model| model.session.clone());
    if let (Some(selection), Some(session)) = (selection, session) {
        // Event setup follows the current model. Rebinding must never keep selecting the old
        // session, and the model borrow must end before selection publishes synchronously.
        let previous = suppress_reveal.replace(true);
        session.select_element(selection);
        suppress_reveal.set(previous);
    }
}

fn refresh_items(
    items: &State<Vec<TreeNode<DevtoolsTreeItem>>>,
    snapshot: Option<&DevtoolsTreeSnapshot>,
) {
    let mut expansion = HashMap::new();
    collect_expansion(items.get_ref().as_slice(), &mut expansion);
    items.set(snapshot.map_or_else(Vec::new, |snapshot| {
        tree_nodes(&snapshot.elements, &expansion)
    }));
}

fn collect_expansion(nodes: &[TreeNode<DevtoolsTreeItem>], expansion: &mut HashMap<String, bool>) {
    for node in nodes {
        expansion.insert(node.id.clone(), node.is_expanded());
        collect_expansion(&node.children, expansion);
    }
}

fn tree_nodes(
    elements: &[DevtoolsTreeElement],
    expansion: &HashMap<String, bool>,
) -> Vec<TreeNode<DevtoolsTreeItem>> {
    let mut index = 0;
    elements.first().map_or_else(Vec::new, |first| {
        build_level(elements, &mut index, first.depth, expansion)
    })
}

fn build_level(
    elements: &[DevtoolsTreeElement],
    index: &mut usize,
    depth: usize,
    expansion: &HashMap<String, bool>,
) -> Vec<TreeNode<DevtoolsTreeItem>> {
    let mut nodes = Vec::new();
    while let Some(element) = elements.get(*index) {
        if element.depth != depth {
            break;
        }

        let element = element.clone();
        *index += 1;
        let children = elements.get(*index).map_or_else(Vec::new, |next| {
            if next.depth > depth {
                build_level(elements, index, next.depth, expansion)
            } else {
                Vec::new()
            }
        });
        let node_id = element.selection.trace_key().to_string();
        let (label, widget_type) = element_label_parts(
            element.depth,
            &element.selection.component_path,
            &element.selection.widget,
        );
        let item = DevtoolsTreeItem {
            label,
            widget_type,
            hidden: element.hidden,
            selection: element.selection,
        };
        nodes.push(if children.is_empty() {
            TreeNode::leaf(node_id, item)
        } else {
            TreeNode::branch(
                node_id.clone(),
                item,
                expansion.get(&node_id).copied().unwrap_or(true),
                children,
            )
        });
    }
    nodes
}

fn element_label_parts(depth: usize, component_path: &str, widget: &str) -> (String, String) {
    if depth == 0 {
        return (String::new(), widget.to_owned());
    }
    let field = component_path
        .rsplit_once('.')
        .map_or(component_path, |(_, field)| field);
    (field.to_owned(), widget.to_owned())
}

fn find_selection<'a>(
    nodes: &'a [TreeNode<DevtoolsTreeItem>],
    node_id: &str,
) -> Option<&'a DevtoolsSelection> {
    for node in nodes {
        if node.id == node_id {
            return Some(&node.item.selection);
        }
        if let Some(selection) = find_selection(&node.children, node_id) {
            return Some(selection);
        }
    }
    None
}

fn same_element(left: &DevtoolsSelection, right: &DevtoolsSelection) -> bool {
    left.is_same_trace(right)
}

fn selection_key(selection: &DevtoolsSelection) -> DevtoolsTraceKey {
    selection.trace_key()
}

fn reveal_current_selection(
    selection: &State<Option<DevtoolsSelection>>,
    controller: &VirtualTreeViewController<DevtoolsTreeItem>,
) -> anyhow::Result<()> {
    let key = selection.get_ref().as_ref().map(selection_key);
    reveal_key(key, controller)
}

fn observe_reveal(
    selection: &State<Option<DevtoolsSelection>>,
    controller: &VirtualTreeViewController<DevtoolsTreeItem>,
    errors: &gfx_ui::errors::FrameErrorReporter,
    generation: &Weak<()>,
) {
    if generation.upgrade().is_none() {
        return;
    }
    let result = reveal_current_selection(selection, controller);
    // Expanding ancestors synchronously publishes state. The model can retire inside that
    // notification; neither a late success nor a late failure belongs to its replacement.
    if generation.upgrade().is_none() {
        return;
    }
    match result {
        Ok(()) => errors.clear(),
        Err(error) => errors.report(error),
    }
}

fn reveal_key(
    key: Option<DevtoolsTraceKey>,
    controller: &VirtualTreeViewController<DevtoolsTreeItem>,
) -> anyhow::Result<()> {
    if let Some(key) = key {
        controller.reveal_node(&key.to_string(), VirtualTreeRevealAlignment::End)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gfx_ui::testing::with_build_context;

    #[test]
    fn empty_trace_builds_an_empty_tree() {
        assert!(tree_nodes(&[], &HashMap::new()).is_empty());
    }

    #[test]
    fn tree_labels_distinguish_root_types_from_named_fields() {
        assert_eq!(
            element_label_parts(0, "app::Shell", "Shell"),
            (String::new(), "Shell".to_owned())
        );
        assert_eq!(
            element_label_parts(2, "app::Shell.root.title", "Text"),
            ("title".to_owned(), "Text".to_owned())
        );
    }

    #[test]
    fn elements_content_uses_the_virtual_tree_as_its_hit_test_root() {
        with_build_context(|ctx| {
            let content = DevtoolsElementsContent::build(ctx).unwrap();

            assert_eq!(content.id(), content.tree.id());
        });
    }

    #[test]
    fn selection_reveal_releases_its_borrow_before_expanding_ancestors() {
        use crate::devtools::widgets::scroll_area::{ScrollArea, ScrollAreaStyle};
        use gfx_ui::{
            elements::Rect,
            ids::ElementId,
            prelude::px,
            testing::{devtools_selection, settled_semantic_snapshot},
        };
        with_build_context(|ctx| {
            let mut scroll =
                ScrollArea::<VirtualTreeView<Rect, DevtoolsTreeItem>>::build(ctx).unwrap();
            scroll.width(px(100.0)).height(px(50.0));
            scroll.setup_styles(ScrollAreaStyle::default()).unwrap();
            scroll.setup_events(ctx, ()).unwrap();
            let controller = scroll.controller();
            let item = |id| DevtoolsTreeItem {
                label: format!("element-{id}"),
                widget_type: "Rect".into(),
                hidden: false,
                selection: devtools_selection(ElementId::new(id), "Rect", &[]),
            };
            let child = item(2);
            let selection = State::new(Some(child.selection.clone()));
            let key = selection_key(&child.selection).to_string();
            let items = State::new(vec![TreeNode::branch(
                "parent",
                item(1),
                false,
                vec![TreeNode::leaf(key, child)],
            )]);
            scroll.content.setup_styles(()).unwrap();
            scroll
                .content
                .attach_scroll_area(controller)
                .unwrap()
                .width(pct(100.0));
            scroll.content.row_height(20.0).unwrap();
            scroll
                .content
                .items(&items)
                .unwrap()
                .bind_row(|_, _, _, _, _| Ok(()));
            scroll.content.setup_events(ctx, ()).unwrap();
            settled_semantic_snapshot(scroll.as_mut(), ctx, (100.0, 50.0)).unwrap();
            settled_semantic_snapshot(scroll.as_mut(), ctx, (100.0, 50.0)).unwrap();
            let changed = selection.clone();
            let _watch = items.get_ref()[0]
                .expanded
                .watch(move |_| changed.set(None));
            reveal_current_selection(&selection, &scroll.content.controller()).unwrap();
            assert!(selection.get_ref().is_none());
            assert!(items.get_ref()[0].is_expanded());
        });
    }
}
