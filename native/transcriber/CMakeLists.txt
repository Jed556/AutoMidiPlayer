cmake_minimum_required(VERSION 3.24)
project(amp_muscriptor LANGUAGES C CXX)

# Sources are fetched and verified by scripts/build-transcriber.mjs.
# Standalone and portable installations must also work without a separately
# installed MSVC runtime. Use the same CRT for the helper and its static libraries.
if(MSVC)
    set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
endif()
set(FETCHCONTENT_FULLY_DISCONNECTED ON)
set(FETCHCONTENT_SOURCE_DIR_GGML_STATIC "${AMP_SOURCES}/ggml-static")
set(FETCHCONTENT_SOURCE_DIR_GGML "${AMP_SOURCES}/ggml")
set(BUILD_TESTING OFF)
set(MUSCRIPTOR_BUILD_TESTS OFF)
set(MUSCRIPTOR_BUILD_BENCH OFF)
option(GGS_METAL "Include Metal" OFF)
option(GGS_VULKAN "Include Vulkan" OFF)

# ggml diagnostics embed __FILE__ even in optimized binaries. Apply the
# mapping before creating any dependency targets, including CPU variants.
get_filename_component(AMP_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../.." ABSOLUTE)
if(CMAKE_CXX_COMPILER_ID STREQUAL "MSVC")
    add_compile_options(/experimental:deterministic
        "/pathmap:${AMP_ROOT}=/build/project"
        "/pathmap:${CMAKE_BINARY_DIR}=/build/transcriber")
else()
    set(prefix "")
    if(MSVC)
        set(prefix "/clang:")
    endif()
    add_compile_options(
        "${prefix}-ffile-prefix-map=${AMP_ROOT}=/build/project"
        "${prefix}-ffile-prefix-map=${CMAKE_BINARY_DIR}=/build/transcriber")
    if(WIN32)
        file(TO_NATIVE_PATH "${AMP_ROOT}" root_native)
        file(TO_NATIVE_PATH "${CMAKE_BINARY_DIR}" build_native)
        add_compile_options(
            "${prefix}-ffile-prefix-map=${root_native}=/build/project"
            "${prefix}-ffile-prefix-map=${build_native}=/build/transcriber")
    endif()
endif()

add_subdirectory("${AMP_SOURCES}/engine/cpp" engine)

if(MSVC)
    # Keep the pinned checkout clean. Work in the build tree, normalize line
    # endings and fail configuration if the upstream loader stops matching.
    find_package(Git REQUIRED)
    set(reader_dir "${CMAKE_CURRENT_BINARY_DIR}/windows-gguf")
    set(upstream "${AMP_SOURCES}/engine/cpp/src/gguf_file.cpp")
    configure_file("${upstream}" "${reader_dir}/gguf_file.cpp" @ONLY NEWLINE_STYLE LF)
    configure_file(windows-gguf.patch "${reader_dir}/reader.patch" @ONLY NEWLINE_STYLE LF)
    execute_process(
        COMMAND "${CMAKE_COMMAND}" -E env "GIT_CEILING_DIRECTORIES=${CMAKE_CURRENT_BINARY_DIR}"
            "${GIT_EXECUTABLE}" apply --no-index reader.patch
        WORKING_DIRECTORY "${reader_dir}"
        COMMAND_ERROR_IS_FATAL ANY)

    # Only replace the compilation unit. Keep the engine's own flags and includes.
    configure_file("${reader_dir}/gguf_file.cpp" "${CMAKE_CURRENT_BINARY_DIR}/gguf_file.cpp" COPYONLY)
    set_source_files_properties("${upstream}" TARGET_DIRECTORY muscriptor_ggml PROPERTIES HEADER_FILE_ONLY TRUE)
    target_sources(muscriptor_ggml PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/gguf_file.cpp")

    # The CPU kit exercises the loader shared by both Windows backends.
    if(NOT GGS_VULKAN)
        enable_testing()
        add_executable(amp-gguf-reader-test tests/gguf_reader.cpp)
        target_include_directories(amp-gguf-reader-test PRIVATE "${AMP_SOURCES}/engine/cpp/src")
        target_link_libraries(amp-gguf-reader-test PRIVATE muscriptor_ggml)
        target_compile_options(amp-gguf-reader-test PRIVATE /W4 /utf-8)
        add_test(NAME windows-gguf-reader COMMAND amp-gguf-reader-test)
    endif()
endif()

add_executable(amp-muscriptor main.cpp)
target_link_libraries(amp-muscriptor PRIVATE muscriptor_ggml)
target_compile_features(amp-muscriptor PRIVATE cxx_std_23)
if(MSVC)
    target_compile_options(amp-muscriptor PRIVATE /W4 /utf-8)
    target_link_options(amp-muscriptor PRIVATE /DEPENDENTLOADFLAG:0x800)
endif()
if(GGS_METAL)
    ggs_add_metal_library(amp-muscriptor)
endif()
if(NOT AMP_ENGINE_REVISION)
    message(FATAL_ERROR "Use scripts/build-transcriber.mjs to pin the engine revision")
endif()
target_compile_definitions(amp-muscriptor PRIVATE AMP_ENGINE_REVISION="${AMP_ENGINE_REVISION}")
install(TARGETS amp-muscriptor RUNTIME DESTINATION .)
