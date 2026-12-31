use std::alloc::{self, Layout};
use std::cell::Cell;
use std::ptr;
use std::rc::Rc;

use rquickjs::allocator::Allocator;

const ALIGN: usize = 16;
const HEADER: usize = size_of::<Block>();
const SPARE_PART: usize = 8;

#[repr(C, align(16))]
struct Block {
    size: usize,
    before: *mut Block,
    after: *mut Block,
}

pub(crate) struct Budget {
    limit: usize,
    used: Cell<usize>,
    held_outside: Cell<usize>,
    is_exceeded: Cell<bool>,
    newest: Cell<*mut Block>,
}

impl Budget {
    pub(crate) fn new(limit: usize) -> Rc<Self> {
        Rc::new(Self {
            limit,
            used: Cell::new(0),
            held_outside: Cell::new(0),
            is_exceeded: Cell::new(false),
            newest: Cell::new(ptr::null_mut()),
        })
    }

    pub(crate) fn is_exceeded(&self) -> bool {
        self.is_exceeded.get()
    }

    pub(crate) fn has_room_for(&self, more: usize) -> bool {
        self.wanted(more) <= self.limit
    }

    pub(crate) fn held_outside(&self) -> usize {
        self.held_outside.get()
    }

    pub(crate) fn hold(&self, bytes: usize) {
        self.held_outside
            .set(self.held_outside.get().saturating_add(bytes));
    }

    pub(crate) fn release(&self, bytes: usize) {
        self.held_outside
            .set(self.held_outside.get().saturating_sub(bytes));
    }

    fn wanted(&self, more: usize) -> usize {
        self.used
            .get()
            .saturating_add(self.held_outside.get())
            .saturating_add(more)
    }

    fn allows(&self, more: usize) -> bool {
        let wanted = self.wanted(more);
        if wanted > self.limit {
            self.is_exceeded.set(true);
        }
        wanted <= self.limit.saturating_add(self.limit / SPARE_PART)
    }

    /// # Safety
    ///
    /// Nothing may read or free a block of this budget afterwards.
    pub(crate) unsafe fn release_everything(&self) {
        let mut block = self.newest.replace(ptr::null_mut());
        while !block.is_null() {
            // SAFETY: the list holds only blocks that `alloc` made and that are not freed yet.
            unsafe {
                let next = (*block).before;
                alloc::dealloc(block.cast(), layout_of((*block).size));
                block = next;
            }
        }
        self.used.set(0);
    }
}

pub(crate) struct Metered(pub(crate) Rc<Budget>);

fn layout(size: usize) -> Option<Layout> {
    Layout::from_size_align(size.checked_add(HEADER)?, ALIGN).ok()
}

/// # Safety
///
/// `size` must be the size of a block that `layout` accepted.
unsafe fn layout_of(size: usize) -> Layout {
    // SAFETY: `layout` accepted this size when the block was made.
    unsafe { Layout::from_size_align_unchecked(size + HEADER, ALIGN) }
}

impl Metered {
    fn make(&mut self, size: usize, fill: unsafe fn(Layout) -> *mut u8) -> *mut u8 {
        let Some(layout) = layout(size).filter(|layout| self.0.allows(layout.size())) else {
            return ptr::null_mut();
        };
        // SAFETY: the layout holds at least the header, so its size is not zero.
        let block: *mut Block = unsafe { fill(layout) }.cast();
        if block.is_null() {
            return ptr::null_mut();
        }
        self.0.used.set(self.0.used.get() + layout.size());
        // SAFETY: the block is new, aligned for `Block` and large enough for it.
        unsafe {
            block.write(Block {
                size,
                before: ptr::null_mut(),
                after: ptr::null_mut(),
            });
            self.link(block);
            block.add(1).cast()
        }
    }

    /// # Safety
    ///
    /// `block` must be a block of this budget that is not in the list.
    unsafe fn link(&self, block: *mut Block) {
        let newest = self.0.newest.replace(block);
        // SAFETY: the caller hands over a valid block, and the list holds only valid blocks.
        unsafe {
            (*block).before = newest;
            (*block).after = ptr::null_mut();
            if !newest.is_null() {
                (*newest).after = block;
            }
        }
    }

    /// # Safety
    ///
    /// `block` must be a block in the list of this budget.
    unsafe fn unlink(&self, block: *mut Block) {
        // SAFETY: the neighbours of a block in the list are valid blocks or null.
        unsafe {
            let Block { before, after, .. } = *block;
            if !before.is_null() {
                (*before).after = after;
            }
            if after.is_null() {
                self.0.newest.set(before);
            } else {
                (*after).before = before;
            }
        }
    }
}

// SAFETY: each block is aligned to 16 bytes and at least as large as asked, its size is in the
// header in front of it, and a refusal is a null pointer that leaves the old block as it was.
unsafe impl Allocator for Metered {
    fn alloc(&mut self, size: usize) -> *mut u8 {
        self.make(size, alloc::alloc)
    }

    fn calloc(&mut self, count: usize, size: usize) -> *mut u8 {
        count
            .checked_mul(size)
            .map_or(ptr::null_mut(), |size| self.make(size, alloc::alloc_zeroed))
    }

    unsafe fn dealloc(&mut self, ptr: *mut u8) {
        // SAFETY: the caller hands over a pointer of this allocator, so a block is in front of it.
        unsafe {
            let block = ptr.cast::<Block>().sub(1);
            let layout = layout_of((*block).size);
            self.unlink(block);
            self.0.used.set(self.0.used.get() - layout.size());
            alloc::dealloc(block.cast(), layout);
        }
    }

    unsafe fn realloc(&mut self, ptr: *mut u8, new_size: usize) -> *mut u8 {
        if ptr.is_null() {
            return self.alloc(new_size);
        }
        // SAFETY: the caller hands over a pointer of this allocator, so a block is in front of it.
        unsafe {
            let block = ptr.cast::<Block>().sub(1);
            let old_size = (*block).size;
            let Some(wanted) = layout(new_size)
                .filter(|_| new_size <= old_size || self.0.allows(new_size - old_size))
            else {
                return ptr::null_mut();
            };
            self.unlink(block);
            let moved = alloc::realloc(block.cast(), layout_of(old_size), wanted.size());
            if moved.is_null() {
                self.link(block);
                return ptr::null_mut();
            }
            let moved: *mut Block = moved.cast();
            (*moved).size = new_size;
            self.link(moved);
            self.0.used.set(self.0.used.get() - old_size + new_size);
            moved.add(1).cast()
        }
    }

    unsafe fn usable_size(ptr: *mut u8) -> usize {
        // SAFETY: the caller hands over a pointer of this allocator, so a block is in front of it.
        unsafe { (*ptr.cast::<Block>().sub(1)).size }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_keep_their_content_and_the_budget_counts_them() {
        let budget = Budget::new(10_000);
        let mut memory = Metered(Rc::clone(&budget));
        let first = memory.alloc(100);
        let second = memory.calloc(10, 10);
        // SAFETY: both blocks are 100 bytes and still held.
        unsafe {
            first.write_bytes(7, 100);
            assert_eq!(second.add(99).read(), 0);
            let first = memory.realloc(first, 1_000);
            assert_eq!((first.read(), first.add(99).read()), (7, 7));
            assert_eq!(Metered::usable_size(first), 1_000);
            assert_eq!(budget.used.get(), 1_100 + 2 * HEADER);
            memory.dealloc(first);
            assert_eq!(budget.used.get(), 100 + HEADER);
            memory.dealloc(second);
        }
        assert_eq!(budget.used.get(), 0);
        assert!(budget.newest.get().is_null());
        assert!(!budget.is_exceeded());
    }

    #[test]
    fn what_is_held_outside_leaves_less_room_until_it_is_released() {
        let budget = Budget::new(1_000);
        let mut memory = Metered(Rc::clone(&budget));
        budget.hold(900);
        assert!(budget.has_room_for(100));
        assert!(!budget.has_room_for(101));
        assert!(memory.alloc(300).is_null());
        budget.release(900);
        let block = memory.alloc(300);
        assert!(!block.is_null());
        // SAFETY: the block is held and nothing reads it afterwards.
        unsafe { budget.release_everything() };
    }

    #[test]
    fn a_block_over_the_limit_is_noticed_and_one_far_over_it_is_refused() {
        let budget = Budget::new(1_000);
        let mut memory = Metered(Rc::clone(&budget));
        let held = memory.alloc(1_000);
        assert!(!held.is_null());
        assert!(budget.is_exceeded());
        assert!(memory.alloc(200).is_null());
        assert!(memory.calloc(usize::MAX, 2).is_null());
        // SAFETY: the block is held, and a refused `realloc` leaves it as it was.
        unsafe {
            assert!(memory.realloc(held, 9_000).is_null());
            assert_eq!(Metered::usable_size(held), 1_000);
            budget.release_everything();
        }
        assert_eq!(budget.used.get(), 0);
    }
}
