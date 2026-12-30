# CPU memory: narrow, owned host allocation

`fruki_cpu_memory` is an original, platform-neutral storage component. Existing
`fruki_memory`, `fruki_spill` and `contrato` are GPU/host-budget admission
ledgers: they do not themselves own aligned CPU blocks. The PE mapper owns a
different class of memory with Windows image protections. Neither is replaced.

The arena uses the public Rust global allocator
([`Layout`](https://doc.rust-lang.org/stable/std/alloc/struct.Layout.html),
[`alloc_zeroed`](https://doc.rust-lang.org/std/alloc/fn.alloc_zeroed.html),
[`dealloc`](https://doc.rust-lang.org/stable/std/alloc/fn.dealloc.html)).
Requests use a nonzero byte size, power-of-two alignment and a caller-chosen
live-byte budget. A failed layout, overflowing size, exceeded budget,
unavailable storage or exhausted identity does not grant storage. Allocation
returns an address plus a unique generation, so stale, foreign and repeated
releases fail. Mutations require exclusive borrows; byte slices are tied to
the owner. Range queries only inspect owned metadata and perform checked
arithmetic; they never dereference arbitrary addresses. Release and owner Drop
return storage exactly once using the original pointer/layout. Address reuse is
not token reuse. The index is a sorted vector: lookup O(log n), insertion and
removal O(n); intended for a compact owner, not a process-global allocator.

No external signatures, exports, module loading, address space mapping, memory
hooks or deferred GPU release are implemented. Storage is ordinary host heap
memory, not a reserved or pinned region, and its alignment is not a promise
of page protection or physical residency. The budget counts requested live
bytes, not heap metadata, working set, physical RAM or aligned padding. OS
overcommit or a global allocator configured to abort on OOM is not eliminated;
the normal null allocation result is handled without granting a block.
No cross-thread allocator protocol or ABI compatibility is claimed.

The tests use only original fixture byte buffers: alignments 1–65536, actual
zeroed data, isolated writes, range endpoints, overlap and overflow, budget,
invalid alignment/size, stale identity/foreign token/double release, simulated
null allocator failure, and release plus owner cleanup.
