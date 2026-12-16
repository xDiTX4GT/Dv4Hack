#!/bin/sh
# Runs inside the Vercel Rust builder before `cargo build`.
# btls-sys compiles BoringSSL with CMake and uses bindgen (libclang), so make
# sure the build image has those native tools available on PATH.
set -eu

if command -v cmake >/dev/null 2>&1 \
  && command -v clang >/dev/null 2>&1 \
  && command -v g++ >/dev/null 2>&1 \
  && command -v make >/dev/null 2>&1; then
  exit 0
fi

if command -v dnf >/dev/null 2>&1; then
  dnf install -y cmake clang clang-devel clang-libs gcc gcc-c++ make
elif command -v apt-get >/dev/null 2>&1; then
  apt-get update
  apt-get install -y cmake clang libclang-dev g++ make
fi
