# psxrecomp_add_launcher(OUTPUT <exe name> CONFIG <launcher.toml>
#                        [VERSION <x.y.z>] [DESTINATION <dir>] [TARGET <target name>])
#
# Builds the framework's launcher (launcher/, Rust + GPUI) for one game. Cargo
# runs with PSX_LAUNCHER_GAME naming the game's launcher.toml; launcher/build.rs
# validates it and embeds the config, theme, fonts and icon, so the exe serves
# only that game. VERSION (the game's) is the one the launcher shows, registers
# and puts in the exe's version data. Cargo decides what to rebuild, so the target always runs.
# Each game build keeps its own cargo target folder (<build>/launcher-target).
# <DESTINATION>/launcher/THIRD_PARTY.txt gets the licence texts of everything
# the exe links; the game ships it with the exe.
# Windows only: the launcher's install, Steam and uninstall code is Windows'.
function(psxrecomp_add_launcher)
    cmake_parse_arguments(ARG "" "OUTPUT;CONFIG;VERSION;DESTINATION;TARGET" "" ${ARGN})
    if(NOT ARG_OUTPUT OR NOT ARG_CONFIG)
        message(FATAL_ERROR "psxrecomp_add_launcher: OUTPUT and CONFIG are required")
    endif()
    if(NOT WIN32)
        message(STATUS "psxrecomp_add_launcher: Windows only, ${ARG_OUTPUT} not built")
        return()
    endif()
    get_filename_component(config "${ARG_CONFIG}" ABSOLUTE BASE_DIR "${CMAKE_CURRENT_SOURCE_DIR}")
    if(NOT EXISTS "${config}")
        message(FATAL_ERROR "psxrecomp_add_launcher: ${config} does not exist")
    endif()
    if(NOT ARG_DESTINATION)
        set(ARG_DESTINATION "${CMAKE_BINARY_DIR}")
    endif()
    if(NOT ARG_TARGET)
        set(ARG_TARGET launcher)
    endif()
    find_program(PSX_CARGO cargo HINTS "$ENV{CARGO_HOME}/bin" "$ENV{USERPROFILE}/.cargo/bin" REQUIRED)
    # The CMake that builds SDL3 for the launcher (sdl3-src, MSVC): an MSYS2
    # cmake earlier on PATH has no Visual Studio generator.
    set(PSX_LAUNCHER_CMAKE "${CMAKE_COMMAND}" CACHE FILEPATH "Windows CMake for the launcher's SDL3 build")
    # The MSVC target whatever the game's compiler is: GPUI builds with MSVC only.
    set(triple x86_64-pc-windows-msvc)
    # the game's Rewind hotkey exists only with the framework's rewind (runtime.cmake)
    if(NOT DEFINED PSXRECOMP_HAS_RBENGINE_SNAP OR PSXRECOMP_HAS_RBENGINE_SNAP)
        set(rewind 1)
    else()
        set(rewind 0)
    endif()
    set(cargo_dir "${CMAKE_BINARY_DIR}/launcher-target")
    # SDL3 builds through MSBuild under ~120 more characters of cargo folders,
    # and MSBuild stops at Windows' 260-character path limit
    string(LENGTH "${cargo_dir}" cargo_dir_length)
    if(cargo_dir_length GREATER 100)
        message(WARNING "psxrecomp_add_launcher: ${cargo_dir} is long; MSBuild may fail past 260 characters")
    endif()
    set(built "${cargo_dir}/${triple}/release/psxrecomp-launcher.exe")
    # the licence texts of what the exe links, for the package (third_party_licenses.py)
    set(licences "${ARG_DESTINATION}/launcher/THIRD_PARTY.txt")
    if(PSX_PYTHON)
        set(python "${PSX_PYTHON}")
    else()
        find_program(PSX_LAUNCHER_PYTHON NAMES python python3 REQUIRED)
        set(python "${PSX_LAUNCHER_PYTHON}")
    endif()
    add_custom_target(${ARG_TARGET} ALL
        COMMAND "${CMAKE_COMMAND}" -E env "PSX_LAUNCHER_GAME=${config}" "CARGO_TARGET_DIR=${cargo_dir}" "CMAKE=${PSX_LAUNCHER_CMAKE}" "PSX_LAUNCHER_VERSION=${ARG_VERSION}" "PSX_LAUNCHER_REWIND=${rewind}"
                "${PSX_CARGO}" build --release --locked --target ${triple}
                --manifest-path "${PSXRECOMP_ROOT}/launcher/Cargo.toml"
        COMMAND "${CMAKE_COMMAND}" -E make_directory "${ARG_DESTINATION}"
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${built}" "${ARG_DESTINATION}/${ARG_OUTPUT}"
        COMMAND "${python}" -I "${PSXRECOMP_ROOT}/launcher/third_party_licenses.py" --config "${config}"
                --target-dir "${cargo_dir}" --cargo "${PSX_CARGO}" --out "${licences}"
        BYPRODUCTS "${ARG_DESTINATION}/${ARG_OUTPUT}" "${licences}"
        COMMENT "Launcher ${ARG_OUTPUT} (cargo)"
        USES_TERMINAL
        VERBATIM)
endfunction()
