# M8 — Clean-room DWARF unwinder (`unwind`)

Status: implemented in `m8/src/unwind.rs`, tests in `m8/tests/m8_unwind.rs`.
`std` only, no external crates, no TinyDroid code. Already registered in
`m8/src/lib.rs` as `pub mod unwind;`.

## What it does

Parses `.eh_frame` and `.debug_frame` CIE/FDE tables (ELF64 little-endian) and
walks AArch64 call frames from a PC/SP/register snapshot.

### Parsing

- `UnwindInfo::parse_eh_frame(bytes, section_va)`,
  `parse_eh_frame_64(bytes, section_va, address_size)`,
  `parse_debug_frame(bytes, section_va)`, `parse_debug_frame_32(bytes, section_va)`,
  or the general `UnwindInfo::parse(bytes, section_va, is_eh_frame, default_address_size, bias)`.
- Record framing: 32-bit lengths, DWARF64 `0xffff_ffff` + 64-bit length, zero-length
  terminator; CIE id `0` for `.eh_frame`, all-ones CIE id and absolute CIE pointers
  for `.debug_frame`; CIE pointer relative to its own field in `.eh_frame`.
- CIE versions 1, 3, 4 (v4 address/segment-selector sizes); common augmentation
  strings `zR`, `zPLR`, `zLR`, `zS` (`L` LSDA encoding, `P` personality with
  encoded pointer, `R` FDE encoding, `S` signal frame). Unknown augmentation
  characters are reported as `UnsupportedAugmentation`.
- Pointer encodings (`DW_EH_PE_*`): all formats (absptr, uleb/sleb, udata/sdata
  2/4/8) and applications (pcrel, textrel, datarel, funcrel). `PointerEncoding::decode`
  is public for testing/tooling. FDE address ranges are read with the format bits
  only, per the LSB.
- FDEs are indexed and sorted by initial location (`fde_for_pc`,
  `fde_index_for_pc`, `fde_index_for_pc_or_prev` falls back to `pc - 1` for a
  return address at the exact end of a range).
- `bias` shifts `.debug_frame` link-time addresses to a module's runtime base
  (`set_bias`, `UnwindContext::add_debug_frame`).

### CFA / register rules

`FrameRow { cfa, registers: BTreeMap<u16, RegisterRule> }` with `CfaRule`:
`Undefined`, `RegisterOffset { register, offset }`, `Expression(Vec<u8>)`.
`RegisterRule`: `Undefined`, `SameValue`, `Offset(i64)`, `ValOffset(i64)`,
`Register(u16)`, `Expression(Vec<u8>)`, `ValExpression(Vec<u8>)`. An unlisted
column defaults to `same_value` (matching libgcc/libunwind behaviour).

Supported `DW_CFA_*` opcodes: nop, set_loc, advance_loc/1/2/4, offset, offset_extended,
offset_extended_sf, restore, restore_extended, undefined, same_value, register,
remember_state, restore_state, def_cfa, def_cfa_register, def_cfa_offset,
def_cfa_expression, expression, def_cfa_sf, def_cfa_offset_sf, val_offset,
val_offset_sf, val_expression, GNU_args_size (ignored), AArch64
negate_ra_state/GNU_window_save (ignored), GNU_negative_offset_extended.
Unknown opcodes return `UnsupportedCfaOpcode` when the row is evaluated.

Expression evaluator (`eval_expression`, public): constants of all widths,
`addr`, `deref`, `deref_size`, `breg0..31`, `bregx`, `reg0..31`, `regx`,
`fbreg`, `call_frame_cfa`, `stack_value`, literals 0..31, arithmetic/bitwise
(`plus`, `minus`, `mul`, `div`, `mod`, `neg`, `abs`-less, `and`, `or`, `xor`,
`not`, `shl`, `shr`, `shra`, `plus_uconst`), comparisons, `bra`, `skip`,
`dup`, `drop`, `over`, `pick`, `swap`, `rot`, `nop`. Memory faults surface as
`MemoryFault { address, size }`. Unsupported opcodes return
`UnsupportedExpressionOpcode`.

## Unwinding API

- `Registers { x: [u64; 31], sp, pc }` with `from_cpu(&Arm64CpuState)` /
  `apply_to_cpu(&mut Arm64CpuState)`; DWARF columns 0..=30 = x0..x30, 31 = sp,
  32 = pc.
- `UnwindContext`:
  - `add_eh_frame(name, base_va, bytes, eh_frame_va)` — raw section bytes.
  - `add_debug_frame(name, base_va, bytes, section_va, bias)`.
  - `add_guest_elf(name, base_va, &GuestMemory)` — reads the ELF header and
    program headers at `base_va`, finds `PT_GNU_EH_FRAME` (`.eh_frame_hdr`),
    decodes its `eh_frame_ptr`, then streams `.eh_frame` records out of guest
    memory (bounded at 16 MiB). `locate_guest_eh_frame` exposes just the lookup.
  - `add_info(name, base_va, UnwindInfo)`.
  - `add_stop_pc(pc)` (e.g. `EXIT_SENTINEL_VA`), `with_max_frames(n)` (default 64).
  - `find_fde(pc) -> Option<FdeMatch>` with `lookup_pc`/`link_pc`.
  - `step(&Registers, &dyn MemoryReader) -> Result<UnwindStep>` — computes CFA,
    the return address, and the caller register set (`caller: None` when the
    return-address column is `undefined`). Caller `sp = cfa`, caller `pc = ra`.
  - `unwind` / `unwind_max` / `unwind_cpu` / `unwind_cpu_max` →
    `UnwindChain { frames: Vec<UnwindFrame>, stop_reason: StopReason }`.
- `MemoryReader` trait (`read_at(va, &mut [u8]) -> bool`), implemented for
  `GuestMemory` and `&T`.
- Stop reasons: `ReturnAddressZero`, `UndefinedReturnAddress`,
  `NoUnwindInfo(pc)` (leaf frame kept with `cfa: None`), `StopPc(pc)`,
  `MaxFrames`, `Cycle` (repeated `(pc, sp)`), `Error(UnwindError)`.

Interpreting the return-address column (typically 30/x30 on AArch64):
`Offset` reads memory at `cfa + off`; `ValOffset` is `cfa + off`; `Register(r)`
uses the current frame's `r`; `Expression` evaluates to an address then reads
memory; `ValExpression` uses the expression value directly; `Undefined` ends the
chain; `SameValue` uses the current register value. All listed non-RA columns
are restored into the caller snapshot (undefined → 0).

## Integration notes

- `UnwindContext` is stateless with respect to `GuestMemory`; build it after
  `.so` loading (e.g. in `M8Runtime::load_arm64_so`) via
  `ctx.add_guest_elf(name, img.base_va, &self.mem)` (skip on error — e.g. when
  a guest ELF lacks `PT_GNU_EH_FRAME`), then after a `SIGSEGV`/abort-style
  syscall or HLE error call
  `ctx.unwind_cpu(&self.cpu, &self.mem)` and format `chain.frames`.
- For frames from `.debug_frame` use `add_debug_frame` with `bias = base_va - link_va`.
- `UnwindInfo::frame_row_for_pc(pc)` is exposed for diagnostics/tests.
- The current loader (`Elf64Image`) does not record `.eh_frame`; `add_guest_elf`
  works off the mapped ELF image, so no loader changes are required. If the
  loader later exposes the section address, `add_eh_frame` can be used instead.

## Limitations

- AArch64 register columns only (0..=32); SIMD columns 64..=95 are rejected in
  expressions.
- Signal frames (`S` augmentation) are parsed and flagged, but signal trampoline
  register shuffling is not special-cased.
- Indirect pointer encodings (`DW_EH_PE_indirect`) are rejected.
- `.eh_frame_hdr` search tables are not used; FDEs are parsed from `.eh_frame`.
- `UnwindContext::unwind` does not include the stop PC frame itself.

## Tests

`m8/tests/m8_unwind.rs` (22 tests): CIE/FDE parsing, DWARF64 records, pointer
encodings, CFA transitions with `remember_state`/`restore_state`, operand
variants, all register-rule kinds, `pc - 1` fallback, full 3-frame chain from
registers and from `Arm64CpuState`, CFA-expression deref, expression evaluator
ops/errors, `.debug_frame` with bias (v3/v4/32-bit), guest ELF discovery via
`PT_GNU_EH_FRAME`, multi-module context, and malformed-table/memory-fault/cycle/
max-frame/missing-FDE error paths. Two unit tests live in `unwind.rs`
(LEB128 round-trip, pointer encodings). All 24 pass.
