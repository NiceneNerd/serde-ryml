//! Document-stream entry points and document-scoped reference handling.
//!
//! `ryml`'s resolver operates on a whole tree. Single-document owned helpers
//! can therefore use it directly. Multi-document parsing deliberately does
//! not: doing so could make anchors visible across document boundaries. Until
//! a per-document mutable subtree resolver is available, streams containing
//! references that require expansion return a structured reference error.

#[cfg(feature = "alloc")]
use alloc::vec::Vec;
#[cfg(feature = "alloc")]
use ryml::{NodeId, Tree};
#[cfg(feature = "alloc")]
use serde::{Deserialize, de::DeserializeOwned};

#[cfg(feature = "alloc")]
use crate::error::{Error, ErrorKind};
#[cfg(feature = "alloc")]
use crate::options::{ReadOptions, ReferencePolicy};
#[cfg(feature = "alloc")]
use crate::read::tree::TreeView;
#[cfg(feature = "alloc")]
use crate::read::{NodeDeserializer, check_nodes};

#[cfg(feature = "std")]
use std::io::Read;

#[cfg(feature = "alloc")]
fn reference_error(kind: ryml::ResolveErrorKind, node: NodeId) -> Error {
    Error::new(ErrorKind::Reference(ryml::ResolveError { kind, node })).at(node)
}

/// Validate disabled reference features, then resolve the one document in an
/// owned tree. Repeated keys are preserved for NodeMapAccess's schema-aware
/// duplicate policies.
#[cfg(feature = "alloc")]
pub(crate) fn resolve_owned_single(tree: &mut Tree, options: ReadOptions) -> Result<(), Error> {
    let view = TreeView::tree(tree);
    let document = super::one_document(view)?;
    let mut stack = Vec::new();
    stack.push(document);
    let mut aliases = false;
    let mut merges = false;
    while let Some(node) = stack.pop() {
        if view.node(node).ty().is_ref() {
            aliases = true;
            let reject = match options.references {
                ReferencePolicy::Reject => true,
                ReferencePolicy::Resolve { aliases, .. } => !aliases,
            };
            if reject {
                return Err(reference_error(ryml::ResolveErrorKind::MissingAnchor, node));
            }
        }
        if view.is_merge_key(node)? {
            merges = true;
            if options.references == ReferencePolicy::Reject {
                return Err(reference_error(
                    ryml::ResolveErrorKind::MergeTargetNotMap,
                    node,
                ));
            }
        }
        let mut child = view.first_child(node);
        while let Some(id) = child {
            stack.push(id);
            child = view.next_sibling(id);
        }
    }

    let (resolve_aliases, resolve_merge) = match options.references {
        ReferencePolicy::Reject => (false, false),
        ReferencePolicy::Resolve { aliases, merge } => (aliases, merge),
    };
    if !aliases && !merges {
        return Ok(());
    }
    if merges && !resolve_merge {
        if aliases && resolve_aliases {
            // ryml has no aliases-without-merge switch. Refuse rather than
            // silently applying a merge policy the caller disabled.
            return Err(reference_error(
                ryml::ResolveErrorKind::InvalidState,
                document,
            ));
        }
        return Ok(());
    }
    if !resolve_aliases && !resolve_merge {
        return Ok(());
    }

    let resolve_options = ryml::ResolveOptions::default()
        // Alias expansion itself must not silently apply a duplicate policy.
        // Merge expansion, on the other hand, must remove overridden merged-in
        // entries or a derived struct would see its own fields twice.
        .keep_repeated_keys(!merges)
        .max_size_multiplier(options.limits.max_expansion);
    tree.resolve_refs(resolve_options).map_err(|error| {
        if error.kind == ryml::ResolveErrorKind::SizeLimitExceeded {
            Error::new(ErrorKind::ExpansionLimitExceeded).at(error.node)
        } else {
            Error::new(ErrorKind::Reference(error)).at(error.node)
        }
    })?;
    check_nodes(TreeView::tree(tree), options)
}

/// Multi-document expansion is not delegated to ryml's whole-stream resolver.
#[cfg(feature = "alloc")]
fn reject_unresolved_stream(view: TreeView<'_>, options: ReadOptions) -> Result<(), Error> {
    let mut stack = Vec::new();
    stack.push(view.root());
    while let Some(node) = stack.pop() {
        if view.node(node).ty().is_ref() {
            return Err(reference_error(ryml::ResolveErrorKind::MissingAnchor, node));
        }
        let reject_merge = match options.references {
            ReferencePolicy::Reject => true,
            ReferencePolicy::Resolve { merge, .. } => merge,
        };
        if reject_merge && view.is_merge_key(node)? {
            return Err(reference_error(
                ryml::ResolveErrorKind::MergeTargetNotMap,
                node,
            ));
        }
        let mut child = view.first_child(node);
        while let Some(id) = child {
            stack.push(id);
            child = view.next_sibling(id);
        }
    }
    Ok(())
}

#[cfg(feature = "alloc")]
fn deserialize_documents<'de, T>(view: TreeView<'de>, options: ReadOptions) -> Result<Vec<T>, Error>
where
    T: Deserialize<'de>,
{
    check_nodes(view, options)?;
    let root = view.root();
    let mut output = Vec::new();
    if view.is_stream(root) {
        let mut document = view.first_child(root);
        while let Some(node) = document {
            super::validate_borrowed_document(view, node, options)?;
            output.push(T::deserialize(NodeDeserializer::new(
                view, node, options, None,
            ))?);
            document = view.next_sibling(node);
        }
    } else if view.is_value(root) {
        super::validate_borrowed_document(view, root, options)?;
        output.push(T::deserialize(NodeDeserializer::new(
            view, root, options, None,
        ))?);
    }
    Ok(output)
}

/// Deserialize all documents from UTF-8 YAML, preserving stream order.
///
/// Owned multi-document reference expansion is currently rejected rather than
/// risking cross-document anchor visibility. Documents without references are
/// fully supported.
#[cfg(feature = "alloc")]
pub fn from_str_stream<T>(input: &str) -> Result<Vec<T>, Error>
where
    T: DeserializeOwned,
{
    from_str_stream_with(input, ReadOptions::default())
}

/// Deserialize all documents from UTF-8 YAML with explicit options.
#[cfg(feature = "alloc")]
pub fn from_str_stream_with<T>(input: &str, options: ReadOptions) -> Result<Vec<T>, Error>
where
    T: DeserializeOwned,
{
    from_slice_stream_with(input.as_bytes(), options)
}

/// Deserialize all documents from YAML bytes, preserving stream order.
#[cfg(feature = "alloc")]
pub fn from_slice_stream<T>(input: &[u8]) -> Result<Vec<T>, Error>
where
    T: DeserializeOwned,
{
    from_slice_stream_with(input, ReadOptions::default())
}

/// Deserialize all documents from YAML bytes with explicit options.
#[cfg(feature = "alloc")]
pub fn from_slice_stream_with<T>(input: &[u8], options: ReadOptions) -> Result<Vec<T>, Error>
where
    T: DeserializeOwned,
{
    if input.len() > options.limits.max_input_size {
        return Err(Error::new(ErrorKind::InputLimitExceeded {
            limit: options.limits.max_input_size,
        }));
    }
    let tree = ryml::parse::parse_tree(input)?;
    let view = TreeView::tree(&tree);
    reject_unresolved_stream(view, options)?;
    deserialize_documents(view, options)
}

/// Deserialize every document in an already resolved growable tree.
#[cfg(feature = "alloc")]
pub fn from_tree_stream<'de, T>(tree: &'de Tree) -> Result<Vec<T>, Error>
where
    T: Deserialize<'de>,
{
    from_tree_stream_with(tree, ReadOptions::default())
}

/// Deserialize every document in a growable tree with explicit options.
#[cfg(feature = "alloc")]
pub fn from_tree_stream_with<'de, T>(tree: &'de Tree, options: ReadOptions) -> Result<Vec<T>, Error>
where
    T: Deserialize<'de>,
{
    deserialize_documents(TreeView::tree(tree), options)
}

/// Deserialize every document in an already resolved fixed tree.
#[cfg(feature = "alloc")]
pub fn from_fixed_tree_stream<'de, T>(
    tree: &'de ryml::FixedTree<'de>,
    source: &'de [u8],
) -> Result<Vec<T>, Error>
where
    T: Deserialize<'de>,
{
    from_fixed_tree_stream_with(tree, source, ReadOptions::default())
}

/// Deserialize every fixed-tree document with explicit options.
#[cfg(feature = "alloc")]
pub fn from_fixed_tree_stream_with<'de, T>(
    tree: &'de ryml::FixedTree<'de>,
    source: &'de [u8],
    options: ReadOptions,
) -> Result<Vec<T>, Error>
where
    T: Deserialize<'de>,
{
    deserialize_documents(TreeView::fixed(tree, source), options)
}

#[cfg(feature = "std")]
pub(crate) fn read_limited<R>(reader: R, limit: usize) -> Result<Vec<u8>, Error>
where
    R: Read,
{
    use serde::de::Error as _;

    let maximum = u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes = Vec::new();
    let mut limited = reader.take(maximum);
    limited.read_to_end(&mut bytes).map_err(Error::custom)?;
    if bytes.len() > limit {
        Err(Error::new(ErrorKind::InputLimitExceeded { limit }))
    } else {
        Ok(bytes)
    }
}

/// Read and deserialize all documents from a reader.
#[cfg(feature = "std")]
pub fn from_reader_stream<R, T>(reader: R) -> Result<Vec<T>, Error>
where
    R: Read,
    T: DeserializeOwned,
{
    from_reader_stream_with(reader, ReadOptions::default())
}

/// Read and deserialize all documents from a reader with explicit options.
#[cfg(feature = "std")]
pub fn from_reader_stream_with<R, T>(reader: R, options: ReadOptions) -> Result<Vec<T>, Error>
where
    R: Read,
    T: DeserializeOwned,
{
    let bytes = read_limited(reader, options.limits.max_input_size)?;
    from_slice_stream_with(&bytes, options)
}
