.PHONY: check check-console kernel
check: check-console
	cargo test --locked
	./scripts/check-board.sh

check-console:
	./scripts/kernel.sh check

kernel:
	./scripts/kernel.sh kernel

.PHONY: linux-prepare linux-headers linux-build linux-check
linux-prepare:
	./scripts/linux-kernel.sh prepare
linux-headers:
	./scripts/linux-kernel.sh headers
linux-build:
	./scripts/linux-kernel.sh build
linux-check:
	./scripts/linux-kernel.sh check

.PHONY: check-payload
check-payload:
	python3 -IB tests/payload.py

.PHONY: check-handoff
check-handoff:
	python3 -IB tests/payload.py --emulate
