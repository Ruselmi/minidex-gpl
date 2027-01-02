cmake_minimum_required(VERSION 3.20)
project(minidex_m8_native LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

# Vendored dynarmic externals declare old policy versions (robin-map: 3.1), which
# CMake >= 4 refuses unless a lower policy floor is allowed. Keep this working
# without requiring -DCMAKE_POLICY_VERSION_MINIMUM on the command line.
if(NOT DEFINED CMAKE_POLICY_VERSION_MINIMUM)
  set(CMAKE_POLICY_VERSION_MINIMUM 3.5 CACHE STRING "Policy floor for old third-party CMakeLists")
endif()

option(M8_FETCH_DYNARMIC "Fetch dynarmic (BSD-3-Clause) via FetchContent if not installed" ON)
option(M8_DYNARMIC_USE_BUNDLED_EXTERNALS "Build dynarmic's vendored externals (fmt, mcl, Zydis, ...) as static archives" ON)
set(M8_DYNARMIC_TAG "9d4582339990d4eae53f1dc7160686920fc2075c" CACHE STRING "yuzu-mirror/dynarmic commit to build against")

# Every archive in this build tree (the bridge, dynarmic and its vendored
# externals) is a position-independent static library, so Rust can link it into
# PIE binaries on Linux and MSVC consumers get self-contained archives.
set(BUILD_SHARED_LIBS OFF CACHE BOOL "Force static libraries for the native bridge and its dependencies" FORCE)
set(CMAKE_POSITION_INDEPENDENT_CODE ON CACHE BOOL "Build native static archives as position independent code" FORCE)

# Rust's MSVC targets link against the dynamic CRT (/MD in Release, /MDd in
# Debug). Compile every archive in this tree with the same runtime so the final
# link never mixes CRT variants.
if(MSVC AND NOT DEFINED CMAKE_MSVC_RUNTIME_LIBRARY)
  set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>DLL" CACHE STRING "MSVC runtime library for all native archives")
endif()
# Let fetched externals with older cmake_minimum_required honour
# CMAKE_MSVC_RUNTIME_LIBRARY without patching their CMakeLists.
set(CMAKE_POLICY_DEFAULT_CMP0091 NEW)

# Deterministic object files and archives on MSVC.
if(MSVC)
  add_compile_options(/Brepro)
  add_link_options(/Brepro)
  if(NOT CMAKE_STATIC_LINKER_FLAGS MATCHES "/Brepro")
    string(APPEND CMAKE_STATIC_LINKER_FLAGS " /Brepro")
  endif()
endif()

# Flat output directory: every static archive (the bridge plus dynarmic and its
# vendored externals) lands here, so M8_NATIVE_LIB_DIR is one link search path
# on Linux and Windows alike. Multi-config generators would otherwise add a
# per-configuration subdirectory, so pin the per-config paths too.
set(M8_NATIVE_LIB_OUTPUT_DIR "${CMAKE_BINARY_DIR}/lib" CACHE PATH "Directory that M8_NATIVE_LIB_DIR should point at")
set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY "${M8_NATIVE_LIB_OUTPUT_DIR}")
set(CMAKE_RUNTIME_OUTPUT_DIRECTORY "${M8_NATIVE_LIB_OUTPUT_DIR}")
foreach(m8_config IN ITEMS DEBUG RELEASE RELWITHDEBINFO MINSIZEREL)
  set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY_${m8_config} "${M8_NATIVE_LIB_OUTPUT_DIR}")
  set(CMAKE_RUNTIME_OUTPUT_DIRECTORY_${m8_config} "${M8_NATIVE_LIB_OUTPUT_DIR}")
endforeach()

function(m8_pin_flat_archive_output target)
  get_target_property(m8_type ${target} TYPE)
  if(NOT m8_type STREQUAL "STATIC_LIBRARY")
    return()
  endif()
  get_target_property(m8_imported ${target} IMPORTED)
  if(m8_imported)
    return()
  endif()
  set_target_properties(${target} PROPERTIES
    ARCHIVE_OUTPUT_DIRECTORY "${M8_NATIVE_LIB_OUTPUT_DIR}")
  foreach(m8_config IN ITEMS DEBUG RELEASE RELWITHDEBINFO MINSIZEREL)
    set_target_properties(${target} PROPERTIES
      ARCHIVE_OUTPUT_DIRECTORY_${m8_config} "${M8_NATIVE_LIB_OUTPUT_DIR}")
  endforeach()
endfunction()

find_package(dynarmic QUIET)
set(M8_DYNARMIC_TARGET "")
if(TARGET dynarmic::dynarmic)
  set(M8_DYNARMIC_TARGET dynarmic::dynarmic)
elseif(TARGET dynarmic)
  set(M8_DYNARMIC_TARGET dynarmic)
endif()

if(NOT M8_DYNARMIC_TARGET AND M8_FETCH_DYNARMIC)
  include(FetchContent)
  FetchContent_Declare(
    dynarmic
    GIT_REPOSITORY https://github.com/yuzu-mirror/dynarmic.git
    GIT_TAG        ${M8_DYNARMIC_TAG}
    GIT_SHALLOW    FALSE
  )
  set(DYNARMIC_FRONTENDS "A64" CACHE STRING "" FORCE)
  set(DYNARMIC_TESTS OFF CACHE BOOL "" FORCE)
  set(DYNARMIC_EXAMPLES OFF CACHE BOOL "" FORCE)
  set(DYNARMIC_WARNINGS_AS_ERRORS OFF CACHE BOOL "" FORCE)
  set(DYNARMIC_USE_BUNDLED_EXTERNALS ${M8_DYNARMIC_USE_BUNDLED_EXTERNALS} CACHE BOOL "Use dynarmic's vendored externals" FORCE)
  FetchContent_MakeAvailable(dynarmic)
  if(TARGET dynarmic::dynarmic)
    set(M8_DYNARMIC_TARGET dynarmic::dynarmic)
  elseif(TARGET dynarmic)
    set(M8_DYNARMIC_TARGET dynarmic)
  endif()
endif()

if(NOT M8_DYNARMIC_TARGET)
  message(FATAL_ERROR "No dynarmic target found. Install dynarmic (CMake package) or configure with -DM8_FETCH_DYNARMIC=ON.")
endif()

add_library(minidex_m8_native STATIC
  dynarmic_bridge.cpp
)
target_include_directories(minidex_m8_native PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(minidex_m8_native PRIVATE ${M8_DYNARMIC_TARGET})
m8_pin_flat_archive_output(minidex_m8_native)

foreach(m8_dep IN ITEMS dynarmic fmt mcl Zydis Zycore)
  if(TARGET ${m8_dep})
    m8_pin_flat_archive_output(${m8_dep})
    if(MSVC)
      get_target_property(m8_dep_type ${m8_dep} TYPE)
      get_target_property(m8_dep_imported ${m8_dep} IMPORTED)
      if(m8_dep_type STREQUAL "STATIC_LIBRARY" AND NOT m8_dep_imported)
        set_target_properties(${m8_dep} PROPERTIES MSVC_RUNTIME_LIBRARY "${CMAKE_MSVC_RUNTIME_LIBRARY}")
      endif()
    endif()
  endif()
endforeach()

if(MSVC)
  # m8/build.rs discovers static libraries by the Unix `lib<name>.a` naming
  # pattern and emits one rustc-link-lib per match. Mirror each MSVC `.lib` under
  # that name in the output directory so the generated link line names every
  # dependency; rustc/link.exe still resolve the real `<name>.lib` files that
  # sit next to the aliases in the same search directory. Resolve both plain and
  # namespaced targets so an installed dynarmic package is covered as well.
  foreach(m8_dep IN ITEMS dynarmic fmt mcl Zydis Zycore)
    set(m8_dep_target "")
    if(TARGET ${m8_dep})
      set(m8_dep_target ${m8_dep})
    elseif(TARGET ${m8_dep}::${m8_dep})
      set(m8_dep_target ${m8_dep}::${m8_dep})
    elseif(m8_dep STREQUAL "mcl" AND TARGET merry::mcl)
      set(m8_dep_target merry::mcl)
    endif()
    if(m8_dep_target)
      get_target_property(m8_dep_type ${m8_dep_target} TYPE)
      if(m8_dep_type STREQUAL "STATIC_LIBRARY")
        add_custom_command(TARGET minidex_m8_native POST_BUILD
          COMMAND ${CMAKE_COMMAND} -E copy_if_different
                  "$<TARGET_FILE:${m8_dep_target}>"
                  "${M8_NATIVE_LIB_OUTPUT_DIR}/lib${m8_dep}.a"
          VERBATIM)
      endif()
    endif()
  endforeach()
endif()

message(STATUS "minidex_m8_native libraries: ${M8_NATIVE_LIB_OUTPUT_DIR} (use as M8_NATIVE_LIB_DIR)")
