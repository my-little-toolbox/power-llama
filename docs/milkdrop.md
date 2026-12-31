# Full screen visualizations

Study for [issue 39](https://github.com/my-little-toolbox/power-llama/issues/39), December 2026: can
Power Llama show MilkDrop presets with [projectM](https://github.com/projectM-visualizer/projectm)?
From its sources, packages and documentation: nothing was built nor run.

**Yes, as an optional library that is loaded when it is there.** Its license and size are fine. Building it
into the program is what costs: C++, CMake and, on Windows, vcpkg would be needed by `cargo run`.

## License

| Part | License | Consequence |
| --- | --- | --- |
| libprojectM | LGPL 2.1 or later | fine next to MIT code, as a shared library that users can replace |
| Rust crates `projectm`, `projectm-sys` | LGPL 3 or later | the same; they are Rust, thus always linked statically |
| Presets | none, in almost all cases | **never include them**: as for skins, users bring their own |

Static linking also asks to give users what they need to link the program again. That is easy with
public sources, but this repository is still private. Loading a shared library avoids the question,
and so does writing the few bindings here rather than using the crates: the C interface is small.

## Size

| | Installed | Compressed |
| --- | --- | --- |
| libprojectM 4.1.8 (Arch Linux package) | 1.2 MB | 0.45 MB |
| The AppImage of Power Llama 0.5.0 | | 13.0 MB |

About 3 % more. The largest collection of presets is a repository of 23 MB, the original one of 1 MB, without
their textures.

## The three systems

It only needs OpenGL, which eframe already uses here (`glow`).

| System | State |
| --- | --- |
| Linux | in distributions, but not always version 4: Ubuntu still has 2.1, whose interface is another one. The AppImage would carry its own |
| Windows | the crate needs vcpkg, GLEW and Visual Studio 2022, for x64 only. We would build the DLL ourselves |
| macOS | OpenGL works but Apple deprecated it in 10.14. The rest of the program has the same problem |

## How it would fit

- A window of its own, full screen or not, drawn by a callback of `glow`: each window has its picture,
  which `projectm_opengl_render_frame` fills. Drawing in a texture (`..._render_frame_fbo`) is only for the
  next version, 4.2.
- `Shared::latest` (`src/audio/chain.rs`) already gives the left and right samples.
- Presets are read in a folder of the user, next to `skins`.
- Without the library, the menu does not show it, and nothing else changes.

To check first, with a small prototype on Linux: whether the OpenGL context of eframe is recent enough for
projectM, whether egui finds the state of OpenGL as it left it, and the cost of a full screen picture.

## Other ways

- [butterchurn](https://github.com/jberg/butterchurn) (MIT) is JavaScript for browsers: it needs a web view.
- [MilkRust](https://github.com/snapetech/MilkRust) is Rust, but started in 2026 and under the AGPL.
- Our own renderer: [projectm-eval](https://github.com/projectM-visualizer/projectm-eval) (MIT) runs the
  equations of presets, but translating their shaders is a project of its own.

**Chosen since** ([issue 130](https://github.com/my-little-toolbox/power-llama/issues/130)): effects of our own, in
`src/visuals/`, which do not read presets. What follows would only be for presets.

## Next steps

1. The prototype above, on Linux, with an installed library.
2. If it works: the window, its keys, and the choice of a preset.
3. The library in the AppImage, with its license; then Windows and macOS, once the program runs there.
