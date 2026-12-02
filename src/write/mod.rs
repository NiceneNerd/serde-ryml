//! Tree-backed YAML serialization.

mod serializer;
pub mod stream;

#[cfg(feature = "std")]
pub use stream::StreamSerializer;
#[cfg(feature = "alloc")]
pub use stream::{to_string_stream, to_string_stream_with, to_vec_stream, to_vec_stream_with};

use ryml::{CapacityError, EmitOptions, EmitOutcome, FixedTree, Node, NodeId, NodeType};
use serde::Serialize;
#[cfg(feature = "std")]
use serde::ser::Error as _;

use crate::error::Error;
#[cfg(feature = "alloc")]
use crate::error::ErrorKind;
use crate::options::WriteOptions;
use crate::scratch::Scratch;

#[cfg(feature = "alloc")]
use alloc::{string::String, vec::Vec};
#[cfg(feature = "alloc")]
use ryml::Tree;

/// A growable output sink that avoids the emitter's sizing pass.
#[cfg(feature = "alloc")]
struct VecWriter(Vec<u8>);

#[cfg(feature = "alloc")]
impl VecWriter {
    fn reserve(&mut self, additional: usize) -> Result<(), ryml::EmitError> {
        self.0.try_reserve(additional).map_err(|_| {
            ryml::EmitError::Capacity(CapacityError {
                resource: ryml::Resource::Output,
                required: Some(self.0.len().saturating_add(additional)),
            })
        })
    }
}

#[cfg(feature = "alloc")]
impl ryml::Writer for VecWriter {
    fn append(&mut self, bytes: &[u8]) -> Result<(), ryml::EmitError> {
        self.reserve(bytes.len())?;
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    fn repeat(&mut self, byte: u8, count: usize) -> Result<(), ryml::EmitError> {
        self.reserve(count)?;
        let new_len = self.0.len() + count;
        self.0.resize(new_len, byte);
        Ok(())
    }
}

/// The tree mutations shared by owning and fixed trees.
///
/// Scalar setters copy into the tree arena. Consequently every tree produced
/// by this module can be emitted without retaining a source buffer.
pub(crate) trait TreeBuild {
    /// Append a fresh child.
    fn append_child(&mut self, parent: NodeId) -> Result<NodeId, CapacityError>;
    /// Parent of a node, if it has one.
    fn parent(&self, id: NodeId) -> Option<NodeId>;
    /// Whether the node carries a key tag.
    fn has_key_tag(&self, id: NodeId) -> bool;
    /// Remove a node and its subtree.
    fn remove_node(&mut self, id: NodeId);
    /// Read the mapping key's scalar style.
    fn key_style(&self, id: NodeId) -> NodeType;
    /// Set a mapping key.
    fn set_key(&mut self, id: NodeId, key: &[u8]) -> Result<(), CapacityError>;
    /// Set a scalar value, using the direct path for a fresh node.
    fn set_val(&mut self, id: NodeId, value: &[u8], fresh: bool) -> Result<(), CapacityError>;
    /// Set a key tag.
    fn set_key_tag(&mut self, id: NodeId, tag: &[u8]) -> Result<(), CapacityError>;
    /// Set a value tag.
    fn set_val_tag(&mut self, id: NodeId, tag: &[u8]) -> Result<(), CapacityError>;
    /// Replace the key scalar style.
    fn set_key_style(&mut self, id: NodeId, style: NodeType);
    /// Replace the value scalar style.
    fn set_val_style(&mut self, id: NodeId, style: NodeType);
    /// Remove all descendants while preserving the node and its key.
    fn remove_children(&mut self, id: NodeId);
    /// Change a node to a mapping while preserving its mapping key.
    fn to_map(&mut self, id: NodeId);
    /// Change a node to a sequence while preserving its mapping key.
    fn to_seq(&mut self, id: NodeId);
}

#[cfg(feature = "alloc")]
impl TreeBuild for Tree {
    fn append_child(&mut self, parent: NodeId) -> Result<NodeId, CapacityError> {
        Tree::append_child(self, parent)
    }

    fn parent(&self, id: NodeId) -> Option<NodeId> {
        Tree::node(self, id).parent()
    }

    fn has_key_tag(&self, id: NodeId) -> bool {
        Tree::node(self, id).key().tag().is_some()
    }

    fn remove_node(&mut self, id: NodeId) {
        Tree::remove(self, id)
    }

    fn key_style(&self, id: NodeId) -> NodeType {
        Tree::node(self, id).ty().key_style()
    }

    fn set_key(&mut self, id: NodeId, key: &[u8]) -> Result<(), CapacityError> {
        Tree::set_key(self, id, key)
    }

    fn set_val(&mut self, id: NodeId, value: &[u8], fresh: bool) -> Result<(), CapacityError> {
        if fresh {
            return Tree::set_val(self, id, value);
        }
        let key_style = self.key_style(id);
        Tree::change_type(self, id, NodeType::VAL);
        Tree::set_val(self, id, value)?;
        Tree::set_key_style(self, id, key_style);
        Ok(())
    }

    fn set_key_tag(&mut self, id: NodeId, tag: &[u8]) -> Result<(), CapacityError> {
        Tree::set_key_tag(self, id, tag)
    }

    fn set_val_tag(&mut self, id: NodeId, tag: &[u8]) -> Result<(), CapacityError> {
        Tree::set_val_tag(self, id, tag)
    }

    fn set_key_style(&mut self, id: NodeId, style: NodeType) {
        Tree::set_key_style(self, id, style);
    }

    fn set_val_style(&mut self, id: NodeId, style: NodeType) {
        Tree::set_val_style(self, id, style);
    }

    fn remove_children(&mut self, id: NodeId) {
        Tree::remove_children(self, id);
    }

    fn to_map(&mut self, id: NodeId) {
        let key_style = self.key_style(id);
        Tree::change_type(self, id, NodeType::MAP);
        Tree::set_key_style(self, id, key_style);
    }

    fn to_seq(&mut self, id: NodeId) {
        let key_style = self.key_style(id);
        Tree::change_type(self, id, NodeType::SEQ);
        Tree::set_key_style(self, id, key_style);
    }
}

impl TreeBuild for FixedTree<'_> {
    fn append_child(&mut self, parent: NodeId) -> Result<NodeId, CapacityError> {
        FixedTree::append_child(self, parent)
    }

    fn parent(&self, id: NodeId) -> Option<NodeId> {
        FixedTree::node(self, id).parent()
    }

    fn has_key_tag(&self, id: NodeId) -> bool {
        FixedTree::node(self, id).key().tag().is_some()
    }

    fn remove_node(&mut self, id: NodeId) {
        FixedTree::remove(self, id)
    }

    fn key_style(&self, id: NodeId) -> NodeType {
        FixedTree::node(self, id).ty().key_style()
    }

    fn set_key(&mut self, id: NodeId, key: &[u8]) -> Result<(), CapacityError> {
        FixedTree::set_key(self, id, key)
    }

    fn set_val(&mut self, id: NodeId, value: &[u8], fresh: bool) -> Result<(), CapacityError> {
        if fresh {
            return FixedTree::set_val(self, id, value);
        }
        let key_style = self.key_style(id);
        FixedTree::change_type(self, id, NodeType::VAL);
        FixedTree::set_val(self, id, value)?;
        FixedTree::set_key_style(self, id, key_style);
        Ok(())
    }

    fn set_key_tag(&mut self, id: NodeId, tag: &[u8]) -> Result<(), CapacityError> {
        FixedTree::set_key_tag(self, id, tag)
    }

    fn set_val_tag(&mut self, id: NodeId, tag: &[u8]) -> Result<(), CapacityError> {
        FixedTree::set_val_tag(self, id, tag)
    }

    fn set_key_style(&mut self, id: NodeId, style: NodeType) {
        FixedTree::set_key_style(self, id, style);
    }

    fn set_val_style(&mut self, id: NodeId, style: NodeType) {
        FixedTree::set_val_style(self, id, style);
    }

    fn remove_children(&mut self, id: NodeId) {
        FixedTree::remove_children(self, id);
    }

    fn to_map(&mut self, id: NodeId) {
        let key_style = self.key_style(id);
        FixedTree::change_type(self, id, NodeType::MAP);
        FixedTree::set_key_style(self, id, key_style);
    }

    fn to_seq(&mut self, id: NodeId) {
        let key_style = self.key_style(id);
        FixedTree::change_type(self, id, NodeType::SEQ);
        FixedTree::set_key_style(self, id, key_style);
    }
}

fn emit_options(options: WriteOptions) -> EmitOptions {
    EmitOptions::default().max_depth(options.max_depth)
}

/// Serialize a value into a new owning tree with default options.
#[cfg(feature = "alloc")]
pub fn to_tree<T>(value: &T) -> Result<Tree, Error>
where
    T: ?Sized + Serialize,
{
    to_tree_with(value, WriteOptions::default())
}

/// Serialize a value into a new owning tree.
#[cfg(feature = "alloc")]
pub fn to_tree_with<T>(value: &T, options: WriteOptions) -> Result<Tree, Error>
where
    T: ?Sized + Serialize,
{
    let mut tree = Tree::new()?;
    let root = tree.root();
    serializer::serialize_owned(&mut tree, root, value, options)?;
    Ok(tree)
}

/// Serialize a value into an existing owning-tree node.
///
/// The selected node may be the root or any existing child. Compound values
/// replace its value/container representation; children are appended in Serde
/// order.
#[cfg(feature = "alloc")]
pub fn to_tree_at<T>(
    tree: &mut Tree,
    node: NodeId,
    value: &T,
    options: WriteOptions,
) -> Result<NodeId, Error>
where
    T: ?Sized + Serialize,
{
    serializer::serialize_owned(tree, node, value, options)
}

/// Serialize a value into a new fixed tree with default options.
pub fn to_fixed_tree<'tree, T>(
    value: &T,
    nodes: &'tree mut [Node],
    arena: &'tree mut [u8],
    scratch: &mut Scratch<'_>,
) -> Result<FixedTree<'tree>, Error>
where
    T: ?Sized + Serialize,
{
    to_fixed_tree_with(value, nodes, arena, scratch, WriteOptions::default())
}

/// Serialize a value into a new fixed tree.
///
/// `scratch` is used for arbitrary `Display` strings and base64 temporary
/// storage. All retained scalars are copied into `arena`.
pub fn to_fixed_tree_with<'tree, T>(
    value: &T,
    nodes: &'tree mut [Node],
    arena: &'tree mut [u8],
    scratch: &mut Scratch<'_>,
    options: WriteOptions,
) -> Result<FixedTree<'tree>, Error>
where
    T: ?Sized + Serialize,
{
    let mut tree = FixedTree::new(nodes, arena)?;
    let root = tree.root();
    serializer::serialize_fixed(&mut tree, root, value, scratch, options)?;
    Ok(tree)
}

/// Serialize a value into an existing fixed-tree node.
pub fn to_fixed_tree_at<T>(
    tree: &mut FixedTree<'_>,
    node: NodeId,
    value: &T,
    scratch: &mut Scratch<'_>,
    options: WriteOptions,
) -> Result<NodeId, Error>
where
    T: ?Sized + Serialize,
{
    serializer::serialize_fixed(tree, node, value, scratch, options)
}

/// Serialize a value as YAML bytes with default options.
#[cfg(feature = "alloc")]
pub fn to_vec<T>(value: &T) -> Result<Vec<u8>, Error>
where
    T: ?Sized + Serialize,
{
    to_vec_with(value, WriteOptions::default())
}

/// Serialize a value as YAML bytes.
#[cfg(feature = "alloc")]
pub fn to_vec_with<T>(value: &T, options: WriteOptions) -> Result<Vec<u8>, Error>
where
    T: ?Sized + Serialize,
{
    let tree = to_tree_with(value, options)?;
    let mut writer = VecWriter(Vec::new());
    // Retained scalar bytes are a useful initial estimate for output size.
    writer.reserve(tree.arena_len()).map_err(Error::from)?;
    ryml::emit_yaml_to(&tree, tree.root(), emit_options(options), &mut writer)
        .map_err(Error::from)?;
    Ok(writer.0)
}

/// Serialize a value as a YAML string with default options.
#[cfg(feature = "alloc")]
pub fn to_string<T>(value: &T) -> Result<String, Error>
where
    T: ?Sized + Serialize,
{
    to_string_with(value, WriteOptions::default())
}

/// Serialize a value as a YAML string.
#[cfg(feature = "alloc")]
pub fn to_string_with<T>(value: &T, options: WriteOptions) -> Result<String, Error>
where
    T: ?Sized + Serialize,
{
    String::from_utf8(to_vec_with(value, options)?).map_err(|_| Error::new(ErrorKind::InvalidUtf8))
}

/// Serialize a value as YAML to an I/O writer with default options.
#[cfg(feature = "std")]
pub fn to_writer<W, T>(writer: W, value: &T) -> Result<(), Error>
where
    W: std::io::Write,
    T: ?Sized + Serialize,
{
    to_writer_with(writer, value, WriteOptions::default())
}

/// Serialize a value as YAML to an I/O writer.
#[cfg(feature = "std")]
pub fn to_writer_with<W, T>(writer: W, value: &T, options: WriteOptions) -> Result<(), Error>
where
    W: std::io::Write,
    T: ?Sized + Serialize,
{
    let tree = to_tree_with(value, options)?;
    let mut writer = ryml::IoWriter::new(writer);
    ryml::emit_yaml_to(&tree, tree.root(), emit_options(options), &mut writer).map_err(Error::from)
}

/// Serialize a value as YAML to a file with default options.
#[cfg(feature = "std")]
pub fn to_file<P, T>(path: P, value: &T) -> Result<(), Error>
where
    P: AsRef<std::path::Path>,
    T: ?Sized + Serialize,
{
    to_file_with(path, value, WriteOptions::default())
}

/// Serialize a value as YAML to a file.
#[cfg(feature = "std")]
pub fn to_file_with<P, T>(path: P, value: &T, options: WriteOptions) -> Result<(), Error>
where
    P: AsRef<std::path::Path>,
    T: ?Sized + Serialize,
{
    let file = std::fs::File::create(path).map_err(Error::custom)?;
    to_writer_with(file, value, options)
}

/// Serialize directly to a fixed YAML output buffer with default options.
///
/// The returned outcome reports both the initialized output and the total
/// required size. An undersized buffer yields an incomplete outcome rather
/// than partial YAML.
pub fn to_fixed_yaml<'out, T>(
    value: &T,
    nodes: &mut [Node],
    arena: &mut [u8],
    scratch: &mut Scratch<'_>,
    out: &'out mut [u8],
) -> Result<EmitOutcome<'out>, Error>
where
    T: ?Sized + Serialize,
{
    to_fixed_yaml_with(value, nodes, arena, scratch, out, WriteOptions::default())
}

/// Serialize directly to a fixed YAML output buffer.
pub fn to_fixed_yaml_with<'out, T>(
    value: &T,
    nodes: &mut [Node],
    arena: &mut [u8],
    scratch: &mut Scratch<'_>,
    out: &'out mut [u8],
    options: WriteOptions,
) -> Result<EmitOutcome<'out>, Error>
where
    T: ?Sized + Serialize,
{
    let tree = to_fixed_tree_with(value, nodes, arena, scratch, options)?;
    ryml::emit_fixed_yaml(&tree, b"", tree.root(), emit_options(options), out).map_err(Error::from)
}

/// Serialize directly to a fixed JSON output buffer with default options.
pub fn to_fixed_json<'out, T>(
    value: &T,
    nodes: &mut [Node],
    arena: &mut [u8],
    scratch: &mut Scratch<'_>,
    out: &'out mut [u8],
) -> Result<EmitOutcome<'out>, Error>
where
    T: ?Sized + Serialize,
{
    to_fixed_json_with(value, nodes, arena, scratch, out, WriteOptions::default())
}

/// Serialize directly to a fixed JSON output buffer.
pub fn to_fixed_json_with<'out, T>(
    value: &T,
    nodes: &mut [Node],
    arena: &mut [u8],
    scratch: &mut Scratch<'_>,
    out: &'out mut [u8],
    options: WriteOptions,
) -> Result<EmitOutcome<'out>, Error>
where
    T: ?Sized + Serialize,
{
    let tree = to_fixed_tree_with(value, nodes, arena, scratch, options)?;
    ryml::emit_fixed_json(&tree, b"", tree.root(), emit_options(options), out).map_err(Error::from)
}
