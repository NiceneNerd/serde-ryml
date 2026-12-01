#![no_std]
#![no_main]
#![deny(unsafe_code)]

use core::panic::PanicInfo;

use ryml::parse::{FixedParserScratch, State, TagCacheEntry, parse_fixed_tree};
use ryml::{FixedTree, Node};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, PartialEq)]
struct Config {
    workers: u8,
    enabled: bool,
}

fn run() -> bool {
    let mut source = *b"workers: 4\nenabled: true\n";
    let mut nodes = [Node::default(); 8];
    let mut arena = [0u8; 64];
    let mut states = [State::default(); 8];
    let mut tags = [TagCacheEntry::default(); 4];
    let tree = match FixedTree::new(&mut nodes, &mut arena) {
        Ok(tree) => tree,
        Err(_) => return false,
    };
    let mut parser_scratch = FixedParserScratch::new(&mut states, &mut tags);
    let tree = match parse_fixed_tree(tree, &mut source, &mut parser_scratch) {
        Ok(tree) => tree,
        Err(_) => return false,
    };
    let parsed: Config = match serde_ryml::from_fixed_tree(&tree, &source) {
        Ok(value) => value,
        Err(_) => return false,
    };
    if parsed != (Config { workers: 4, enabled: true }) {
        return false;
    }

    let mut out_nodes = [Node::default(); 8];
    let mut out_arena = [0u8; 64];
    let mut scratch_bytes = [0u8; 64];
    let mut scratch = serde_ryml::Scratch::new(&mut scratch_bytes);
    let mut output = [0u8; 64];
    let outcome = match serde_ryml::to_fixed_yaml(
        &parsed,
        &mut out_nodes,
        &mut out_arena,
        &mut scratch,
        &mut output,
    ) {
        Ok(outcome) => outcome,
        Err(_) => return false,
    };
    outcome.is_complete() && !outcome.bytes.is_empty()
}

/// The unsafe attribute only exports the embedded entry symbol; this function
/// performs no unsafe operations. The library itself remains forbid(unsafe_code).
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    let _ = run();
    loop {}
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    loop {}
}
