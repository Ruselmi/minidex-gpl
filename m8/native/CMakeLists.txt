cmake_minimum_required(VERSION 3.20)
project(minidex_m8_native LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# Vendored dynarmic externals declare old policy versions (robin-map: 3.1), which
# CMake >= 4 refuses unless a lower policy floor is allowed. Keep this working
# without requiring -DCMAKE_POLICY_VERSION_MINIMUM on the command line.
if(NOT DEFINED CMAKE_POLICY_VERSION_MINIMUM)
  set(CMAKE_POLICY_VERSION_MINIMUM 3.5 CACHE STRING "Policy floor for old third-party CMakeLists")
endif()

option(M8_FETCH_DYNARMIC "Fetch dynarmic (BSD-3-Clause) via FetchContent if not installed" ON)
set(M8_DYNARMIC_TAG "9d4582339990d4eae53f1dc7160686920fc2075c" CACHE STRING "yuzu-mirror/dynarmic commit to build against")

# Flat output directory: every static archive (the bridge plus dynarmic and its
# vendored externals) lands here, so M8_NATIVE_LIB_DIR is one link search path
# on Linux and Windows alike.
set(M8_NATIVE_LIB_OUTPUT_DIR "${CMAKE_BINARY_DIR}/lib" CACHE PATH "Directory that M8_NATIVE_LIB_DIR should point at")
set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY "${M8_NATIVE_LIB_OUTPUT_DIR}")
set(CMAKE_RUNTIME_OUTPUT_DIRECTORY "${M8_NATIVE_LIB_OUTPUT_DIR}")

find_package(dynarmic QUIET)
if(NOT dynarmic_FOUND AND M8_FETCH_DYNARMIC)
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
  set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
  FetchContent_MakeAvailable(dynarmic)
endif()

add_library(minidex_m8_native STATIC
  dynarmic_bridge.cpp
)
target_include_directories(minidex_m8_native PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
if(TARGET dynarmic::dynarmic)
  target_link_libraries(minidex_m8_native PRIVATE dynarmic::dynarmic)
elseif(TARGET dynarmic)
  target_link_libraries(minidex_m8_native PRIVATE dynarmic)
endif()

option(M8_BUILD_DYNARMIC_SELFTEST "Build the standalone bridge self-test" ON)
if(M8_BUILD_DYNARMIC_SELFTEST)
  find_package(Threads REQUIRED)
  enable_testing()
  add_executable(m8_dynarmic_selftest dynarmic_selftest.cpp)
  target_link_libraries(m8_dynarmic_selftest PRIVATE minidex_m8_native Threads::Threads)
  if(TARGET dynarmic::dynarmic)
    target_link_libraries(m8_dynarmic_selftest PRIVATE dynarmic::dynarmic)
  elseif(TARGET dynarmic)
    target_link_libraries(m8_dynarmic_selftest PRIVATE dynarmic)
  endif()
  set_target_properties(m8_dynarmic_selftest PROPERTIES
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}")
  add_test(NAME m8_dynarmic_selftest COMMAND m8_dynarmic_selftest)
endif()

if(MSVC)
  # m8/build.rs discovers static libraries by the Unix `lib<name>.a` naming
  # pattern and emits one rustc-link-lib per match. Mirror each MSVC `.lib` under
  # that name in the output directory so the generated link line names every
  # dependency; rustc/link.exe still resolve the real `<name>.lib` files that
  # sit next to the aliases in the same search directory.
  foreach(m8_dep IN ITEMS dynarmic mcl fmt Zydis Zycore)
    if(TARGET ${m8_dep})
      get_target_property(m8_dep_type ${m8_dep} TYPE)
      if(m8_dep_type STREQUAL "STATIC_LIBRARY")
        add_custom_command(TARGET minidex_m8_native POST_BUILD
          COMMAND ${CMAKE_COMMAND} -E copy_if_different
                  "$<TARGET_FILE:${m8_dep}>"
                  "${M8_NATIVE_LIB_OUTPUT_DIR}/lib${m8_dep}.a"
          VERBATIM)
      endif()
    endif()
  endforeach()
endif()

message(STATUS "minidex_m8_native libraries: ${M8_NATIVE_LIB_OUTPUT_DIR} (use as M8_NATIVE_LIB_DIR)")
