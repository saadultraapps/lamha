#!/bin/sh
# The Windows 7 build. Thread-local storage goes through Windows' own TlsAlloc
# (-Zhas-thread-local=no): the program's built-in thread storage crashed on a real
# Windows 7 PC before main started.
set -e
cd "$(dirname "$0")/.."
RUSTFLAGS="-Zhas-thread-local=no" cargo +nightly build --release -Z build-std=std,panic_unwind \
  --target x86_64-win7-windows-gnu --no-default-features --features win7 --target-dir target-win7
mkdir -p dist
cp target-win7/x86_64-win7-windows-gnu/release/lamha.exe dist/Lamha-Win7.exe
python3 tools/win7_fix_imports.py dist/Lamha-Win7.exe
(cd installer && makensis -DWIN7 installer.nsi)
