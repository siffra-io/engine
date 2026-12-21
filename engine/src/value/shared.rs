//! R24, R132: values are shared by pointer, and the pointer type is a build switch.

#[cfg(not(feature = "thread-safe"))]
use std::rc::{Rc as Pointer, Weak as WeakPointer};
#[cfg(feature = "thread-safe")]
use std::sync::{Arc as Pointer, Weak as WeakPointer};

/// The pointer every shared value uses (R24). Single-thread by default; the
/// `thread-safe` feature swaps in the thread-safe pointer (R132).
pub(crate) type Shared<T> = Pointer<T>;

/// A pointer that doesn't keep its value alive: the document's table of
/// compiled formulas uses it (R56).
pub(crate) type WeakShared<T> = WeakPointer<T>;

/// Shared text (R24).
pub(crate) type Text = Shared<str>;
