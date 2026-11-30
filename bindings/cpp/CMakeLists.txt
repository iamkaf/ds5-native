cmake_minimum_required(VERSION 3.14)
project(ds5native_cpp CXX)

# The header-only wrapper. Needs ds5_native.h on the include path (the release archives'
# include/ directory, or crates/ds5-native-ffi/include in the repository) and the ds5native
# library at link time.
add_library(ds5native_cpp INTERFACE)
add_library(ds5native::cpp ALIAS ds5native_cpp)
target_include_directories(ds5native_cpp INTERFACE
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/../../crates/ds5-native-ffi/include>)
target_compile_features(ds5native_cpp INTERFACE cxx_std_17)

option(DS5_BUILD_EXAMPLE "Build the example" ON)
set(DS5_NATIVE_LIB_DIR "${PROJECT_SOURCE_DIR}/../../target/debug"
    CACHE PATH "Directory with the prebuilt ds5native library")

if(DS5_BUILD_EXAMPLE)
    find_library(DS5_NATIVE_LIB ds5native PATHS "${DS5_NATIVE_LIB_DIR}" NO_DEFAULT_PATH REQUIRED)
    add_executable(ds5_cpp_example example.cpp)
    target_link_libraries(ds5_cpp_example PRIVATE ds5native::cpp "${DS5_NATIVE_LIB}")
    if(NOT MSVC)
        target_compile_options(ds5_cpp_example PRIVATE -Wall -Wextra -Wpedantic -Werror)
    endif()
    if(NOT WIN32)
        set_target_properties(ds5_cpp_example PROPERTIES BUILD_RPATH "${DS5_NATIVE_LIB_DIR}")
    endif()
endif()
