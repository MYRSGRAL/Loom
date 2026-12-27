#![allow(unsafe_code)]
use super::{Sink, open, present};
use crate::{FAILED_ANSWER, LoomBridgeAnswer};
use std::panic::catch_unwind;

#[unsafe(no_mangle)]
extern "C" fn loom_ca_open() -> LoomBridgeAnswer {
    catch_unwind(open).unwrap_or(FAILED_ANSWER)
}
#[unsafe(no_mangle)]
extern "C" fn loom_ca_present(
    handle: u64,
    page: u64,
    scale: f64,
    context: usize,
    sink: Option<Sink>,
) -> u32 {
    catch_unwind(|| present(handle, page, scale, context, sink?))
        .ok()
        .flatten()
        .unwrap_or(2)
}
