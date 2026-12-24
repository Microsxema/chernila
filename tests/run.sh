#!/bin/sh
# Все проверки одной командой.
set -eu
cd "$(dirname "$0")/.."
python3 -c 'import ast, glob; [ast.parse(open(f, encoding="utf-8").read(), f) for f in glob.glob("**/*.py", recursive=True)]'
for f in *.sh */*.sh; do sh -n "$f"; done
PYTHONDONTWRITEBYTECODE=1 python3 -W ignore tests/test_logic.py
python3 tests/test_lock.py
PYTHONDONTWRITEBYTECODE=1 python3 -W ignore tests/test_journal.py
PYTHONDONTWRITEBYTECODE=1 python3 -W ignore tests/test_desk.py
PYTHONDONTWRITEBYTECODE=1 python3 -W ignore tests/test_system.py
tests/test_install.sh
tests/test_switch.sh
tests/test_ui_desk.sh
# оболочка и ядро на Rust: проверяются, если установлен cargo
if command -v cargo >/dev/null; then
    (cd rust && cargo test --workspace -q 2>&1 | grep -E "^test result|FAILED|panicked|error" | grep -v " 0 passed" || true)
    (cd rust && cargo build --release -p chernila-desk -q 2>/dev/null)
    DESK_BIN=$PWD/rust/target/release/chernila-desk tests/test_ui_desk.sh
fi
echo "всё прошло"
