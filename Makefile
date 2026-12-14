.PHONY: check check-console kernel
check: check-console
	cargo test --locked
	./scripts/check-board.sh

check-console:
	./scripts/kernel.sh check

kernel:
	./scripts/kernel.sh kernel
