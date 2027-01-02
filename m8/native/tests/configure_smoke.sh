#!/usr/bin/env bash
# Configure-only smoke test for m8/native/CMakeLists.txt.
# Uses a stub installed dynarmic package so it does not need network access.
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
native_dir="$(cd "${script_dir}/.." && pwd)"
cmake_bin="${CMAKE:-cmake}"

if ! command -v "${cmake_bin}" >/dev/null 2>&1; then
  echo "configure_smoke: cmake not found (set CMAKE=/path/to/cmake)" >&2
  exit 1
fi

if [[ -n "${CMAKE_GENERATOR:-}" ]]; then
  generator="${CMAKE_GENERATOR}"
elif command -v ninja >/dev/null 2>&1; then
  generator="Ninja"
else
  generator="Unix Makefiles"
fi

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT

# CMake for Windows is a native executable and does not understand MSYS /c/...
# paths, while Linux has no cygpath. Convert only when needed.
to_cmake_path() {
  if command -v cygpath >/dev/null 2>&1 && [[ "$1" == /* ]]; then
    cygpath -m "$1"
  else
    printf '%s' "$1"
  fi
}

stub_prefix="${work}/stub-prefix"
mkdir -p "${stub_prefix}/lib/cmake/dynarmic"
cat > "${stub_prefix}/lib/cmake/dynarmic/dynarmicConfig.cmake" <<'EOF'
if(NOT TARGET dynarmic::dynarmic)
  add_library(dynarmic::dynarmic STATIC IMPORTED)
  set_target_properties(dynarmic::dynarmic PROPERTIES
    IMPORTED_LOCATION "${CMAKE_CURRENT_LIST_DIR}/libdynarmic.a")
endif()
EOF

common_args=(
  -S "$(to_cmake_path "${native_dir}")"
  -G "${generator}"
  -DCMAKE_BUILD_TYPE=Release
  -DM8_FETCH_DYNARMIC=OFF
  -DCMAKE_PREFIX_PATH="$(to_cmake_path "${stub_prefix}")"
  -DCMAKE_EXPORT_COMPILE_COMMANDS=ON
  # A caller asking for shared libraries must still get the static archives
  # that build.rs expects.
  -DBUILD_SHARED_LIBS=ON
)

"${cmake_bin}" "${common_args[@]}" -B "$(to_cmake_path "${work}/build")" >/dev/null

cache="${work}/build/CMakeCache.txt"
failures=0
check_cache() {
  local expected="$1"
  if ! grep -qx "${expected}" "${cache}"; then
    echo "FAIL: expected CMakeCache entry '${expected}'" >&2
    failures=$((failures + 1))
  fi
}

check_cache "CMAKE_POSITION_INDEPENDENT_CODE:BOOL=ON"
check_cache "BUILD_SHARED_LIBS:BOOL=OFF"
check_cache "M8_DYNARMIC_USE_BUNDLED_EXTERNALS:BOOL=ON"

if [[ -f "${work}/build/compile_commands.json" ]]; then
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) ;;
    *)
      # Windows toolchains do not emit -fPIC; POSIX ones must for Rust PIE links.
      if ! grep -F 'dynarmic_bridge.cpp' "${work}/build/compile_commands.json" | grep -q -- '-fPIC'; then
        echo "FAIL: dynarmic_bridge.cpp is not compiled with -fPIC" >&2
        failures=$((failures + 1))
      fi
      ;;
  esac
fi

if ! grep -Rqs "lib/libminidex_m8_native\.a" "${work}/build" --include='build.ninja' --include='*.make'; then
  echo "FAIL: minidex_m8_native archive is not emitted into the flat lib/ directory" >&2
  failures=$((failures + 1))
fi

if "${cmake_bin}" -S "$(to_cmake_path "${native_dir}")" -B "$(to_cmake_path "${work}/build-missing")" -G "${generator}" \
  -DCMAKE_BUILD_TYPE=Release -DM8_FETCH_DYNARMIC=OFF \
  -DCMAKE_DISABLE_FIND_PACKAGE_dynarmic=ON >"${work}/missing.log" 2>&1; then
  echo "FAIL: configure succeeded without a dynarmic target" >&2
  failures=$((failures + 1))
elif ! grep -q "No dynarmic target found" "${work}/missing.log"; then
  echo "FAIL: missing-dynarmic configure did not report the expected error" >&2
  cat "${work}/missing.log" >&2
  failures=$((failures + 1))
fi

if [[ "${failures}" -ne 0 ]]; then
  echo "configure_smoke: ${failures} check(s) failed" >&2
  exit 1
fi

echo "configure_smoke: PASS"
