cmake_minimum_required(VERSION 3.20)
project(minidex_m8_native LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

option(M8_FETCH_DYNARMIC "Fetch MerryMage/dynarmic (BSD-3-Clause) via FetchContent if not installed" ON)

find_package(dynarmic QUIET)
if(NOT dynarmic_FOUND AND M8_FETCH_DYNARMIC)
  include(FetchContent)
  FetchContent_Declare(
    dynarmic
    GIT_REPOSITORY https://github.com/MerryMage/dynarmic.git
    GIT_TAG        master
    GIT_SHALLOW    TRUE
  )
  set(DYNARMIC_FRONTENDS "A64" CACHE STRING "" FORCE)
  set(DYNARMIC_TESTS OFF CACHE BOOL "" FORCE)
  set(DYNARMIC_EXAMPLES OFF CACHE BOOL "" FORCE)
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
