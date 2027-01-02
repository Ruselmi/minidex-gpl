# AArch64 JIT ISA coverage expansion (stage "ISA next")

Files touched:
- `m8/src/arm64_jit.rs` — decoder/translator coverage + helper routines.
- `m8/tests/m8_jit_isa_next.rs` — new hand-encoded integration tests.
- `m8/notes/jit-isa-next.md` — this note.

All encodings were cross-checked against `clang --target=aarch64-none-elf`
plus `llvm-objdump -d`, then exercised end-to-end via `M8Runtime::call`.

## What is now translated

Scalar FP (S and D):
- `FADD/FSUB/FMUL/FDIV/FMAX/FMIN` (both precisions).
- `FMADD/FMSUB/FNMADD/FNMSUB` (both precisions, fused via Cranelift `fma`).
- `FMOV` general <-> scalar FP (`Sd,Wn`, `Sd,Xn`, `Dd,Wn`, `Dd,Xn` and reverse).
- `FMOV/FABS/FNEG/FSQRT` register forms; `FCVT` S<->D.
- `SCVTF/UCVTF` (W/X -> S/D) and `FCVTZS/FCVTZU` (S/D -> W/X).
- `FCMP` register and `#0.0` forms for S and D, with ARM NZCV encoding.

NEON / SIMD basics:
- Three-same integer `ADD/SUB/MUL` for 8B/16B, 4H/8H, 2S/4S, 2D
  (lane-masked, wrap semantics, Q=0 zeroes the upper 64 bits).
- Three-same logical `AND/BIC/ORR/ORN/EOR` (covers `MOV Vd, Vn`).
- `DUP Vd.<T>, Wn/Xn` (8B/16B, 4H/8H, 2S/4S, 2D).
- `LD1/ST1` one register, no-offset and post/pre-index (immediate and register),
  Q=1 (16 bytes) or Q=0 (8 bytes, upper half zeroed).
- `LDR/STR` SIMD immediate for B/H/S/D and Q (128-bit), plus unscaled
  `LDUR/STUR` and pre/post-index forms; S/D/Q loads zero unused register bits.

Atomics / ordering (verified by tests, existing implementation retained):
- `LDXR/LDAXR`, `STXR/STLXR` (32/64-bit, single-core success status = 0).
- LSE `CAS` (match/mismatch), `SWP`, `LDADD` (32/64-bit).
- `DMB SY`, `DSB SY`, `ISB`.

Branches:
- Existing `B/BL`, `B.cond`, `CBZ/CBNZ`, `TBZ/TBNZ`, `BR/BLR/RET`
  are all exercised: forward branches, taken conditional branches, BL/BLR
  with LR save/restore, BR tail jump, and RET to the exit sentinel.
  (No new decoder entries were required here; coverage was expanded in tests.)

Signed loads:
- `LDRSB/LDRSH/LDRSW` with unsigned offset and register offsets, both
  W (32-bit sign-extended result) and X destinations, plus `LDURSB/LDURSH`.

Integer:
- `ADC/ADCS/SBC/SBCS` (32/64-bit) with full NZCV (N,Z,C,V) update.
- `ADDS/SUBS` flags now compute V correctly and preserve C semantics.
- `CLZ/CLS/RBIT/REV/REV16/REV32` (32/64-bit).
- Logical immediate `AND/ORR/EOR/ANDS` with ARM `DecodeBitMasks` (covers TST).
- Logical shifted register now honors LSL/LSR/ASR/ROR and the N-inversion
  bit (BIC/ORN/EON/BICS), fixing previously ignored shift/invert fields.
- `RORV` (register rotate alias) added to data-processing 2-source.
- Full `UBFM/SBFM/BFM` semantics (LSL/LSR/ASR imm, UBFX/SBFX,
  UBFIZ/SBFIZ, BFI/BFXIL, UXTB/H, SXTB/H/W).
- `LDP/STP` now also handles 32-bit W register pairs (post/pre/signed).

Unknown encodings still trap with `TRAP_UNIMPL | insn`, so unimplemented
instructions fail loudly rather than executing incorrectly.

## Limitations / notes
- `Arm64CpuState::v` still holds 8 vector registers (`v0..v7`); NEON/FP
  register fields are masked to 3 bits as before, so programs using v8+ alias
  v0+. Expanding the state array would change ABI used by tests/backends.
- SIMD scalar/vector lanes support only the listed instruction families;
  other NEON opcodes (e.g. widening, pairwise, saturating) still trap.
- FP conversions support truncation/round-toward-zero (`FCVTZS/ZU`) and
  precision conversion; other rounding modes (FCVTNS/PS/MS/AS) still trap.

## Verification
- `m8/tests/m8_jit_isa_next.rs`: 6 tests pass (FP64, FP32 extras/FMA,
  NEON, atomics, signed loads/branches/ADC/SBC/CLZ/RBIT, logical/bitfield/
  RORV/STP32) against an isolated harness containing the exact `arm64_jit.rs`
  and `memory.rs` sources.
- Pre-existing JIT tests (fibonacci, NDK ISA bytes/div/csel/ubfm, FP32 math,
  stage5 signed loads/TBZ/TPIDR, stage5 FP32 mem/FCMP/convert/FMADD) all
  pass unchanged against the same harness.
