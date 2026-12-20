---
id: TM-005
title: "Contract runtime test matrix index"
type: TestMatrixIndex
---

# Contract runtime test matrix index

Each subsystem's matrix is the one coverage authority for the requirements in its directory and
declares the test cases beside it. This index declares none.

## Requirements Traceability

| Subsystem | Local Matrix |
| --- | --- |
| Core | [`core/matrix/tests.md`](./core/matrix/tests.md) |
| Accounting | [`accounting/matrix/tests.md`](./accounting/matrix/tests.md) |
| Proptest adapter | [`proptest_adapter/matrix/tests.md`](./proptest_adapter/matrix/tests.md) |
| Exact | [`exact/matrix/tests.md`](./exact/matrix/tests.md) |
| Tick monitor | [`monitor/matrix/tests.md`](./monitor/matrix/tests.md) |

## Requirements and Status Notes

| Subsystem | Requirements | Status |
| --- | --- | --- |
| Core | StR-001, FR-001, FR-002, NFR-001, NFR-002, interface-001 | 🚧 interface-001 pending adoption |
| Accounting | FR-004 | ✅ Complete |
| Proptest adapter | FR-003 | ✅ Complete |
| Exact | FR-006, FR-007, FR-008, FR-009, FR-010, FR-011, FR-012, FR-273, FR-275, FR-277, FR-278 | 🚧 FSL agreement evidence removed (one kernel, FR-275); IR-882 value migration and FR-277 kernel route planned; FR-008-AC-10 and AC-11 have RT consumer evidence, and AC-12 has RT consumer evidence through planned equality |
| Tick monitor | FR-276 | 🚧 Planned; QSL-685 contract specified, QSL-587 producer and RT implementation not yet available |
