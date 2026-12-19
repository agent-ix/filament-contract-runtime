# =============================================================================
# Filament Contract Runtime Makefile
# =============================================================================
#
# Native orchestration. Every target calls the toolchain that owns the job:
# cargo for the crate, Kani for the proofs, binutils for the footprint, quire
# for specification validation.

CARGO ?= cargo
# --locked only when no local patch is active: a patch rewrites the resolution.
LOCKED ?= $(if $(wildcard .cargo/config.toml),,--locked)
QUIRE ?= quire

MSRV := $(shell python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["package"]["rust-version"])' 2>/dev/null)
TOOLCHAIN := $(shell python3 -c 'import tomllib; print(tomllib.load(open("rust-toolchain.toml", "rb"))["toolchain"]["channel"])' 2>/dev/null)
FOOTPRINT_TARGET := thumbv7em-none-eabi
FOOTPRINT_TARGET_DIR := target/footprint-msrv
EXACT_PANIC_TARGET_DIR := $(FOOTPRINT_TARGET_DIR)

.PHONY: help
help:
	@echo "Available targets:"
	@echo "  make figures          - Regenerate docs/images from docs/images/figures.json (ixd build)"
	@echo "  make figures-check    - Fail when docs/images are stale; writes nothing"
	@echo "  make fmt              - Format with rustfmt"
	@echo "  make fmt-check        - Verify formatting (CI gate)"
	@echo "  make lint             - Clippy with -D warnings"
	@echo "  make test             - cargo test with all features"
	@echo "  make test-features    - test every supported feature set"
	@echo "  make test-ignored     - run #[ignore]d tests, to re-detect a cleared blocker"
	@echo "  make doc              - warning-denied docs for runtime and footprint"
	@echo "  make build            - Release build"
	@echo "  make msrv             - Check all targets and features with Rust $(TOOLCHAIN) (declared floor $(MSRV))"
	@echo "  make size             - Measure the linked $(FOOTPRINT_TARGET) footprint"
	@echo "  make exact-panic      - Inspect retained exact-profile RT panic relocations"
	@echo "  make spec             - Validate and cover the specification with Quire"
	@echo "  make clean            - cargo clean"
	@echo "  make deny             - cargo-deny policy and owned lock coherence"
	@echo "  make deny-mutations   - Require FSL Git dependencies to fail cargo-deny in a scratch copy"
	@echo "  make use-local        - patch first-party git deps to sibling checkouts"
	@echo "  make use-remote       - Remove the local patch file and restore Cargo.lock; build from GitHub"
	@echo "  make kani             - Run the Kani proofs"
	@echo "  make kani-mutations   - Require injected defects to fail their owning proofs"
	@echo "  make ci               - All CI gates locally (hosted CI is manual-only)"

# =============================================================================
# Format / Lint / Test
# =============================================================================

.PHONY: fmt
fmt:
	$(CARGO) fmt --all

.PHONY: fmt-check
fmt-check:
	$(CARGO) fmt --all -- --check

.PHONY: lint
lint:
	$(CARGO) clippy -p filament-contract-runtime --all-targets --all-features -- -D warnings
	$(CARGO) clippy -p filament-contract-runtime-footprint --lib --release --target $(FOOTPRINT_TARGET) -- -D warnings

.PHONY: test
test:
	$(CARGO) test --all-features

.PHONY: test-features
test-features:
	$(CARGO) run $(LOCKED) -p filament-contract-runtime-gates -- feature-matrix

# `#[ignore]`d tests are evidence blocked on an open defect, not dropped
# coverage: this is the only target that runs them, so a fix that clears the
# blocking defect is re-detected here rather than staying silently ignored.
.PHONY: test-ignored
test-ignored:
	$(CARGO) test --all-features -- --ignored

.PHONY: doc
doc:
	RUSTDOCFLAGS=-Dwarnings $(CARGO) doc -p filament-contract-runtime --all-features --no-deps
	RUSTDOCFLAGS=-Dwarnings $(CARGO) doc -p filament-contract-runtime-footprint --no-deps --target $(FOOTPRINT_TARGET)

.PHONY: build
build:
	$(CARGO) build --release --no-default-features

.PHONY: require-msrv
require-msrv:
	@test -n "$(MSRV)" || { echo "root Cargo.toml has no package rust-version" >&2; exit 1; }
	@test -n "$(TOOLCHAIN)" || { echo "rust-toolchain.toml has no toolchain channel" >&2; exit 1; }
	@rustup run "$(TOOLCHAIN)" rustc --version >/dev/null || { echo "selected compiler $(TOOLCHAIN) is unavailable" >&2; exit 1; }

.PHONY: msrv
msrv: require-msrv
	rustup run $(TOOLCHAIN) $(CARGO) check $(LOCKED) --all-targets --all-features

# Link the footprint staticlib on the selected compiler, then measure it.
.PHONY: size
size: require-msrv
	$(CARGO) +$(TOOLCHAIN) build $(LOCKED) --release --manifest-path measurement/footprint/Cargo.toml \
		--target $(FOOTPRINT_TARGET) --target-dir $(FOOTPRINT_TARGET_DIR)
	$(CARGO) run $(LOCKED) --quiet --bin check_linked_footprint --
	@# FR-275-AC-10: the footprint graph must not resolve a shared exact dependency. The size band alone
	@# would not catch a regression that enabled `exact` there, so the graph is checked directly.
	@set -e; graph=$$($(CARGO) tree $(LOCKED) -p filament-contract-runtime-footprint \
		--target $(FOOTPRINT_TARGET) --edges normal,build,dev --prefix none); \
	for crate in filament-exact filament-semantic-value filament-canonical filament-canonical-derive; do \
		if printf '%s\n' "$$graph" | grep -q "^$$crate "; then \
			echo "footprint graph resolves $$crate (FR-275-AC-10)" >&2; exit 1; \
		fi; \
	done; echo "footprint graph holds no shared exact dependencies"

.PHONY: spec
spec:
	python3 -m unittest discover -s tools/tests
	$(QUIRE) validate --scope . 'spec/**/*.md' 'plan/**/*.md' \
		'reviews/**/*.md' --summary
	python3 tools/coverage_refs.py --quire "$(QUIRE)" $(if $(INTEGRATION_DIR),--integration-dir "$(INTEGRATION_DIR)",)

.PHONY: exact-panic-probe
exact-panic-probe: require-msrv
	$(CARGO) +$(TOOLCHAIN) build $(LOCKED) --profile exact-panic --manifest-path measurement/exact-panic/Cargo.toml \
		--target $(FOOTPRINT_TARGET) --target-dir $(EXACT_PANIC_TARGET_DIR)
	$(CARGO) run $(LOCKED) --quiet -p filament-contract-runtime-gates -- exact-panic-probe \
		$(EXACT_PANIC_TARGET_DIR)/$(FOOTPRINT_TARGET)/exact-panic/libfilament_contract_runtime_exact_panic.a \
		$(EXACT_PANIC_TARGET_DIR) $(TOOLCHAIN) $(FOOTPRINT_TARGET)

.PHONY: exact-panic
exact-panic: require-msrv
	$(CARGO) test $(LOCKED) --test exact_panic_gate
	$(CARGO) +$(TOOLCHAIN) test $(LOCKED) -p filament-contract-runtime-kernel-api-check --lib
	$(CARGO) +$(TOOLCHAIN) test $(LOCKED) -p filament-contract-runtime-kernel-api-check --doc

.PHONY: clean
clean:
	$(CARGO) clean

# =============================================================================
# Local development against sibling checkouts
#
# `use-local` writes a gitignored .cargo/config.toml that patches each
# first-party git dependency to its working tree at $(SIBLINGS)/<repo>, uncommitted
# edits included. `use-local` first snapshots Cargo.lock to the gitignored
# .cargo/Cargo.lock.pre-local; `use-remote` deletes the config and restores the
# lock from that snapshot (and does nothing to the lock if there is none). So the
# lock returns to its state before the first `use-local`; lock changes made while
# a patch is active are discarded, and a `cargo update -p` made without a patch is kept.
# Format: <repo>:<crate>:<crate-dir>; entries are grouped by repo here, in any
# order, so each repo gets exactly one [patch] table.
# SIBLINGS is the directory holding the sibling clones: the parent of the main
# checkout, so it is also right from a linked worktree. Override to relocate.
# =============================================================================

SIBLINGS ?= $(abspath $(shell git rev-parse --path-format=absolute --git-common-dir)/../..)
LOCAL_PATCHES ?=

.PHONY: use-local
use-local:
	@set -e; mkdir -p .cargo; \
	for spec in $(LOCAL_PATCHES); do \
	  if [ "$$(printf '%s' "$$spec" | tr -cd ':' | wc -c)" != 2 ] || printf '%s' "$$spec" | grep -q '::\|^:\|:$$'; then \
	    echo "use-local: malformed LOCAL_PATCHES entry '$$spec' (want repo:crate:dir)" >&2; exit 1; \
	  fi; \
	  repo=$${spec%%:*}; rest=$${spec#*:}; dir=$${rest#*:}; \
	  if [ ! -f "$(SIBLINGS)/$$repo/$$dir/Cargo.toml" ]; then \
	    echo "use-local: $(SIBLINGS)/$$repo is not cloned (no Cargo.toml at $(SIBLINGS)/$$repo/$$dir); clone agent-ix/$$repo next to this repo" >&2; exit 1; \
	  fi; \
	done; \
	[ -f .cargo/Cargo.lock.pre-local ] || cp Cargo.lock .cargo/Cargo.lock.pre-local; \
	: > .cargo/config.toml; \
	repos=$$(for spec in $(LOCAL_PATCHES); do printf '%s\n' "$${spec%%:*}"; done | awk '!seen[$$0]++'); \
	first=1; \
	for repo in $$repos; do \
	  [ "$$first" = 1 ] || printf '\n' >> .cargo/config.toml; first=0; \
	  printf '[patch."https://github.com/agent-ix/%s"]\n' "$$repo" >> .cargo/config.toml; \
	  for spec in $(LOCAL_PATCHES); do \
	    [ "$${spec%%:*}" = "$$repo" ] || continue; \
	    rest=$${spec#*:}; crate=$${rest%%:*}; dir=$${rest#*:}; \
	    printf '%s = { path = "%s/%s/%s" }\n' "$$crate" "$(SIBLINGS)" "$$repo" "$$dir" >> .cargo/config.toml; \
	  done; \
	done; echo "wrote .cargo/config.toml"; \
	meta=$$(mktemp); \
	if ! $(CARGO) metadata --format-version 1 >/dev/null 2>"$$meta"; then \
	  cat "$$meta" >&2; rm -f "$$meta" .cargo/config.toml; \
	  [ ! -f .cargo/Cargo.lock.pre-local ] || { cp .cargo/Cargo.lock.pre-local Cargo.lock; rm -f .cargo/Cargo.lock.pre-local; }; \
	  echo "use-local: cargo metadata failed under the patch" >&2; exit 1; \
	fi; \
	if grep -q 'patch .* was not used' "$$meta"; then \
	  cat "$$meta" >&2; rm -f "$$meta" .cargo/config.toml; \
	  [ ! -f .cargo/Cargo.lock.pre-local ] || { cp .cargo/Cargo.lock.pre-local Cargo.lock; rm -f .cargo/Cargo.lock.pre-local; }; \
	  echo "use-local: a patch was not used; the sibling's version does not satisfy the requirement" >&2; exit 1; \
	fi; \
	rm -f "$$meta"

.PHONY: use-remote
use-remote:
	rm -f .cargo/config.toml
	@if [ -f .cargo/Cargo.lock.pre-local ]; then mv .cargo/Cargo.lock.pre-local Cargo.lock; echo "restored Cargo.lock from the pre-local snapshot"; fi

# =============================================================================
# Supply chain & safety
# =============================================================================

.PHONY: deny
deny:
	$(QUIRE) check-lock Cargo.lock
	$(CARGO) deny --workspace check licenses bans sources

# Mutation check of the FSL Git source policy (FR-275-AC-8, TC-198): each scratch dependency
# must fail `cargo deny` with the FSL source rejection diagnostic.
.PHONY: deny-mutations
deny-mutations:
	$(CARGO) run $(LOCKED) --quiet --bin check_deny_source --

.PHONY: cargo-audit
cargo-audit:
	$(CARGO) audit

# =============================================================================
# Proofs
#
# `cargo kani` exits non-zero when a proof fails, and cargo itself exits
# non-zero when `cargo-kani` is not installed, so a green `make kani` means the
# proofs ran here.
# =============================================================================

# CBMC segfaults on some harnesses under the field-sensitivity metadata flag
# without an unlimited stack. `ulimit -s unlimited` itself fails where the
# hard limit is finite, so the fallback raises the soft limit to the hard one
# instead of leaving it unset.
KANI_STACK := bash -c 'ulimit -s unlimited 2>/dev/null || ulimit -s "$$(ulimit -H -s)"; exec "$$@"' --

.PHONY: kani
kani:
	$(KANI_STACK) $(CARGO) kani --features exact

.PHONY: kani-mutations
kani-mutations:
	$(KANI_STACK) $(CARGO) run $(LOCKED) -p filament-contract-runtime-gates -- kani-mutations

# =============================================================================
# Composite
# =============================================================================

.NOTPARALLEL: ci
.PHONY: ci
ci: fmt-check spec lint test-features doc msrv size exact-panic deny deny-mutations kani kani-mutations test

# =============================================================================
# Documentation figures
# =============================================================================
# docs/images/figures.json defines the figures; ixd-figures (agent-ix/ix-diagrams) renders them.
# Install it with: cargo install --git https://github.com/agent-ix/ix-diagrams ix-diagrams

IXD ?= ixd

.PHONY: figures
figures:
	$(IXD) build docs/images/figures.json --out docs/images

.PHONY: figures-check
figures-check:
	$(IXD) build docs/images/figures.json --out docs/images --check
