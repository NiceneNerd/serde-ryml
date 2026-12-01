//! Borrowed, allocation-free views over growable and fixed `ryml` trees.

use ryml::{FixedTree, Node, NodeId, NodeType, Span};

#[cfg(feature = "alloc")]
use ryml::Tree;

use crate::error::{Error, ErrorKind, Expected};

/// Which scalar belonging to a node is being deserialized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Key,
    Val,
}

/// A decoded scalar and the representation metadata needed by the schema.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scalar<'de> {
    pub(crate) bytes: &'de [u8],
    pub(crate) quoted: bool,
    pub(crate) tag: Option<&'de [u8]>,
}

/// The common read-only surface of `Tree` and `FixedTree`.
///
/// In particular, scalar access goes through the node's `Scalar` spans. The
/// convenience `Tree::key()` and `Tree::val()` methods deliberately hide
/// malformed spans by turning them into empty scalars, which is unsuitable for
/// deserialization error reporting.
#[derive(Clone, Copy)]
pub(crate) enum TreeView<'de> {
    #[cfg(feature = "alloc")]
    Tree(&'de Tree),
    Fixed(FixedTreeView<'de>),
}

/// A copyable fixed-tree view carrying the source needed to resolve spans.
#[derive(Clone, Copy)]
pub(crate) struct FixedTreeView<'de> {
    pub(crate) tree: &'de FixedTree<'de>,
    pub(crate) source: &'de [u8],
}

impl<'de> TreeView<'de> {
    #[cfg(feature = "alloc")]
    pub(crate) const fn tree(tree: &'de Tree) -> Self {
        Self::Tree(tree)
    }

    pub(crate) const fn fixed(tree: &'de FixedTree<'de>, source: &'de [u8]) -> Self {
        Self::Fixed(FixedTreeView { tree, source })
    }

    pub(crate) fn root(self) -> NodeId {
        match self {
            #[cfg(feature = "alloc")]
            Self::Tree(tree) => tree.root(),
            Self::Fixed(tree) => tree.tree.root(),
        }
    }

    pub(crate) fn node(self, id: NodeId) -> Node {
        match self {
            #[cfg(feature = "alloc")]
            Self::Tree(tree) => *tree.node(id),
            Self::Fixed(tree) => *tree.tree.node(id),
        }
    }

    pub(crate) fn size(self) -> usize {
        match self {
            #[cfg(feature = "alloc")]
            Self::Tree(tree) => tree.len(),
            Self::Fixed(tree) => tree.tree.len(),
        }
    }

    fn resolve(self, span: Span) -> Option<&'de [u8]> {
        match self {
            #[cfg(feature = "alloc")]
            Self::Tree(tree) => tree.resolve(span),
            Self::Fixed(tree) => tree.tree.resolve(span, tree.source),
        }
    }

    fn resolve_at(self, span: Span, id: NodeId) -> Result<&'de [u8], Error> {
        self.resolve(span)
            .ok_or_else(|| Error::new(ErrorKind::InvalidSpan).at(id))
    }

    pub(crate) fn tag(self, id: NodeId, side: Side) -> Result<Option<&'de [u8]>, Error> {
        let node = self.node(id);
        let scalar = match side {
            Side::Key => node.key(),
            Side::Val => node.val(),
        };
        match scalar.tag() {
            Some(span) => self.resolve_at(span, id).map(Some),
            None => Ok(None),
        }
    }

    pub(crate) fn scalar(self, id: NodeId, side: Side) -> Result<Scalar<'de>, Error> {
        let node = self.node(id);
        let ty = node.ty();
        let (present, unfiltered, quoted, scalar) = match side {
            Side::Key => (
                ty.has_key(),
                ty.is_key_unfiltered(),
                ty.is_key_quoted(),
                node.key(),
            ),
            Side::Val => (
                ty.has_val(),
                ty.is_val_unfiltered(),
                ty.is_val_quoted(),
                node.val(),
            ),
        };
        if !present {
            return Err(Error::expected(Expected::Scalar, id));
        }
        if unfiltered {
            return Err(Error::new(ErrorKind::UnfilteredScalar).at(id));
        }
        let bytes = match scalar.get() {
            Some(span) => self.resolve_at(span, id)?,
            // ryml uses an absent scalar view for an empty plain/null scalar.
            None => &[],
        };
        let tag = match scalar.tag() {
            Some(span) => Some(self.resolve_at(span, id)?),
            None => None,
        };
        Ok(Scalar { bytes, quoted, tag })
    }

    pub(crate) fn is_map(self, id: NodeId) -> bool {
        self.node(id).ty().is_map()
    }

    pub(crate) fn is_seq(self, id: NodeId) -> bool {
        self.node(id).ty().is_seq() && !self.node(id).ty().is_stream()
    }

    pub(crate) fn is_stream(self, id: NodeId) -> bool {
        self.node(id).ty().is_stream()
    }

    pub(crate) fn is_value(self, id: NodeId) -> bool {
        self.node(id)
            .ty()
            .has_any(NodeType::VAL | NodeType::MAP | NodeType::SEQ)
    }

    pub(crate) fn first_child(self, id: NodeId) -> Option<NodeId> {
        self.node(id).first_child()
    }

    pub(crate) fn next_sibling(self, id: NodeId) -> Option<NodeId> {
        self.node(id).next_sibling()
    }

    /// Next node in preorder within `root`, without allocating a traversal stack.
    pub(crate) fn next_in_subtree(self, root: NodeId, current: NodeId) -> Option<NodeId> {
        if let Some(child) = self.first_child(current) {
            return Some(child);
        }
        let mut current = current;
        while current != root {
            if let Some(next) = self.next_sibling(current) {
                return Some(next);
            }
            current = self.node(current).parent()?;
        }
        None
    }

    pub(crate) fn check_reference(self, id: NodeId) -> Result<(), Error> {
        if self.node(id).ty().is_ref() {
            let error = ryml::ResolveError {
                kind: ryml::ResolveErrorKind::MissingAnchor,
                node: id,
            };
            Err(Error::new(ErrorKind::Reference(error)).at(id))
        } else {
            Ok(())
        }
    }

    pub(crate) fn is_merge_key(self, id: NodeId) -> Result<bool, Error> {
        if !self.node(id).ty().has_key() {
            return Ok(false);
        }
        let key = self.scalar(id, Side::Key)?;
        Ok(!key.quoted && key.bytes == b"<<")
    }
}
