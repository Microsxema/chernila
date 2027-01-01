#!/bin/sh
# Все проверки одной командой.
set -eu
cd "$(dirname "$0")/.."
for f in *.sh */*.sh; do sh -n "$f"; done
command -v cargo >/dev/null || { echo "нужен cargo"; exit 1; }
(cd rust && cargo fmt --check) || { echo "rust: форматирование (запустите: cd rust && cargo fmt)"; exit 1; }
(cd rust && cargo test --workspace -q 2>&1 | grep -E "^test result|FAILED|panicked|^error" | grep -v " 0 passed" || true)
(cd rust && cargo test --workspace -q >/dev/null 2>&1) || { echo "rust: тесты упали"; (cd rust && cargo test --workspace 2>&1 | tail -30); exit 1; }
(cd rust && cargo build --release -p chernila-desk -p chernila-backend -p chernila-tools -q 2>&1 | grep -E "^error" -A5 || true)
tests/test_lock.sh
tests/test_install.sh
tests/test_ui_desk.sh
sh tests/test_ui_workflows.sh
echo "всё прошло"
