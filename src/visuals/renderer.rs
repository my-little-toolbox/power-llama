//! Draws the scenes with OpenGL, one picture from the one before.

use std::collections::HashMap;
use std::io::Cursor;

use eframe::egui_glow::ShaderVersion;
use eframe::glow::{self, HasContext};

use super::effects::Scene;
use super::sound::{POINTS, Sound};

/// Lines of the picture, at most. It is made larger on bigger screens: these soft pictures do not
/// show it.
const MOST_LINES: u32 = 1080;

/// Of a picture of an effect, in pixels on a side.
const LARGEST: u32 = 4096;
/// The first place for them: the last picture and the sound have the others.
const PICTURES: u32 = 2;

const VERTEX: &str = include_str!("shaders/vertex.glsl");
const COMMON: &str = include_str!("shaders/common.glsl");
const DRAW: &str = include_str!("shaders/draw.glsl");
const SHOW: &str = include_str!("shaders/show.glsl");

#[derive(Debug)]
pub enum Error {
    /// The others may still work.
    Scene(Scene, String),
    All(String),
}

impl From<String> for Error {
    fn from(error: String) -> Self {
        Self::All(error)
    }
}

/// An effect that is ready.
struct Made {
    program: glow::Program,
    /// With their names in the shader.
    pictures: Vec<(String, glow::Texture)>,
    /// Keeps its key from another one.
    _scene: Scene,
}

/// What is drawn in a picture.
#[derive(Clone)]
pub struct Frame {
    pub layers: Vec<(Scene, f32)>,
    pub sound: Sound,
    /// In seconds, since the start.
    pub time: f32,
    /// In seconds, since the last picture.
    pub dt: f32,
}

/// Where the picture goes, in pixels from the bottom left.
#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub framebuffer: Option<glow::Framebuffer>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A picture that is kept for the next one.
struct Buffer {
    texture: glow::Texture,
    framebuffer: glow::Framebuffer,
}

pub struct Renderer {
    version: ShaderVersion,
    /// Without points: the shader makes them. OpenGL still wants one.
    vertices: glow::VertexArray,
    sound: glow::Texture,
    show: glow::Program,
    /// Made when they are first shown.
    scenes: HashMap<usize, Made>,
    /// The last picture, and the one being drawn.
    buffers: Option<[Buffer; 2]>,
    size: (i32, i32),
}

/// Size of the pictures for a window.
fn picture_size(width: i32, height: i32) -> (i32, i32) {
    let zoom = (MOST_LINES as f32 / height.max(1) as f32).min(1.0);
    let zoomed = |side: i32| ((side as f32 * zoom).round() as i32).max(1);
    (zoomed(width), zoomed(height))
}

// SAFETY, for this whole file: these are calls of OpenGL, with objects of the same context, which the
// callers have made current. `glow` checks nothing else, and no pointer goes through them.
impl Renderer {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let version = ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return Err("OpenGL 3.1".to_owned());
        }
        unsafe {
            let show = program(gl, version, &[COMMON, SHOW])?;
            let vertices = gl.create_vertex_array()?;
            let sound = texture(gl, glow::LINEAR, glow::CLAMP_TO_EDGE)?;
            Ok(Self {
                version,
                vertices,
                sound,
                show,
                scenes: HashMap::new(),
                buffers: None,
                size: (0, 0),
            })
        }
    }

    pub fn destroy(self, gl: &glow::Context) {
        unsafe {
            gl.delete_vertex_array(self.vertices);
            gl.delete_texture(self.sound);
            gl.delete_program(self.show);
            for made in self.scenes.into_values() {
                gl.delete_program(made.program);
                for (_, picture) in made.pictures {
                    gl.delete_texture(picture);
                }
            }
            for buffer in self.buffers.into_iter().flatten() {
                buffer.destroy(gl);
            }
        }
    }

    /// `None`: the last picture again. Changes the state of OpenGL: the caller sets its own back.
    pub fn draw(
        &mut self,
        gl: &glow::Context,
        frame: Option<&Frame>,
        to: Target,
    ) -> Result<(), Error> {
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            self.resize(gl, picture_size(to.width, to.height))?;
            gl.bind_vertex_array(Some(self.vertices));
            if let Some(frame) = frame {
                self.draw_picture(gl, frame)?;
            }
            let Some([last, _]) = &self.buffers else {
                return Ok(());
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(last.texture));
            gl.bind_framebuffer(glow::FRAMEBUFFER, to.framebuffer);
            gl.viewport(to.x, to.y, to.width, to.height);
            self.start(gl, self.show);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        Ok(())
    }

    unsafe fn draw_picture(&mut self, gl: &glow::Context, frame: &Frame) -> Result<(), Error> {
        unsafe {
            self.send_sound(gl, &frame.sound);
            for (scene, _) in &frame.layers {
                self.prepare(gl, scene)
                    .map_err(|error| Error::Scene(scene.clone(), error))?;
            }
            let Some([last, next]) = &self.buffers else {
                return Ok(());
            };
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.sound));
            gl.active_texture(glow::TEXTURE0);

            gl.bind_texture(glow::TEXTURE_2D, Some(last.texture));
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(next.framebuffer));
            gl.viewport(0, 0, self.size.0, self.size.1);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            for (scene, opacity) in &frame.layers {
                if *opacity < 1.0 {
                    gl.enable(glow::BLEND);
                }
                self.fill(gl, &self.scenes[&scene.key()], frame, *opacity);
            }
            gl.disable(glow::BLEND);

            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
        }
        if let Some(buffers) = &mut self.buffers {
            buffers.swap(0, 1);
        }
        Ok(())
    }

    /// What all the programs need.
    unsafe fn start(&self, gl: &glow::Context, program: glow::Program) {
        let aspect = self.size.0 as f32 / self.size.1 as f32;
        unsafe {
            let place = |name: &str| gl.get_uniform_location(program, name);
            gl.use_program(Some(program));
            gl.uniform_1_f32(place("aspect").as_ref(), aspect);
            gl.uniform_1_i32(place("last").as_ref(), 0);
            gl.uniform_1_i32(place("sound").as_ref(), 1);
        }
    }

    unsafe fn fill(&self, gl: &glow::Context, made: &Made, frame: &Frame, opacity: f32) {
        let program = made.program;
        let sound = &frame.sound;
        let [bass, mids, trebles] = sound.levels();
        unsafe {
            self.start(gl, program);
            let number = |name: &str, value: f32| {
                gl.uniform_1_f32(gl.get_uniform_location(program, name).as_ref(), value);
            };
            number("line", 2.0 / self.size.1 as f32);
            number("time", frame.time);
            number("travel", sound.travel);
            number("bass", bass);
            number("mids", mids);
            number("trebles", trebles);
            number("pulse", sound.pulse);
            // The speeds are those of 60 pictures per second.
            number("steps", (frame.dt * 60.0).clamp(0.0, 4.0));
            number("opacity", opacity);
            for (at, (name, picture)) in (PICTURES..).zip(&made.pictures) {
                gl.active_texture(glow::TEXTURE0 + at);
                gl.bind_texture(glow::TEXTURE_2D, Some(*picture));
                gl.uniform_1_i32(gl.get_uniform_location(program, name).as_ref(), at as i32);
            }
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            for (at, _) in (PICTURES..).zip(&made.pictures) {
                gl.active_texture(glow::TEXTURE0 + at);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            gl.active_texture(glow::TEXTURE0);
        }
    }

    unsafe fn prepare(&mut self, gl: &glow::Context, scene: &Scene) -> Result<(), String> {
        if self.scenes.contains_key(&scene.key()) {
            return Ok(());
        }
        let files = scene.pictures.iter();
        let decoded = files.map(|(name, file)| Ok((name.clone(), decode(file)?)));
        let decoded = decoded.collect::<Result<Vec<_>, String>>()?;
        let program = unsafe { program(gl, self.version, &[COMMON, &scene.shader, DRAW])? };
        let mut made = Made {
            program,
            pictures: Vec::new(),
            _scene: scene.clone(),
        };
        for (name, picture) in decoded {
            let texture = unsafe { send_picture(gl, &picture)? };
            made.pictures.push((name, texture));
        }
        self.scenes.insert(scene.key(), made);
        Ok(())
    }

    unsafe fn send_sound(&self, gl: &glow::Context, sound: &Sound) {
        let values = sound
            .points
            .iter()
            .flat_map(|[left, right, level]| [*left, *right, *level, 1.0]);
        let bytes: Vec<u8> = values.flat_map(f32::to_ne_bytes).collect();
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.sound));
            // egui leaves its own.
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA16F as i32,
                POINTS as i32,
                1,
                0,
                glow::RGBA,
                glow::FLOAT,
                glow::PixelUnpackData::Slice(Some(&bytes)),
            );
        }
    }

    /// Keeps what was shown.
    unsafe fn resize(&mut self, gl: &glow::Context, size: (i32, i32)) -> Result<(), String> {
        if self.buffers.is_some() && self.size == size {
            return Ok(());
        }
        unsafe {
            let new = [Buffer::new(gl, size)?, Buffer::new(gl, size)?];
            if let Some(old) = self.buffers.take() {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(old[0].framebuffer));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(new[0].framebuffer));
                let (from, to) = (self.size, size);
                let part = glow::COLOR_BUFFER_BIT;
                gl.blit_framebuffer(0, 0, from.0, from.1, 0, 0, to.0, to.1, part, glow::LINEAR);
                old.into_iter().for_each(|buffer| buffer.destroy(gl));
            }
            self.buffers = Some(new);
        }
        self.size = size;
        Ok(())
    }
}

impl Buffer {
    unsafe fn new(gl: &glow::Context, (width, height): (i32, i32)) -> Result<Self, String> {
        unsafe {
            // Around the edges, the picture goes on as in a mirror.
            let texture = texture(gl, glow::LINEAR, glow::MIRRORED_REPEAT)?;
            // With 8 bits, dark colors would not fade to black.
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGB10_A2 as i32,
                width,
                height,
                0,
                glow::RGBA,
                glow::UNSIGNED_INT_2_10_10_10_REV,
                glow::PixelUnpackData::Slice(None),
            );
            let framebuffer = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            if status != glow::FRAMEBUFFER_COMPLETE {
                return Err(format!("framebuffer {status:#x}"));
            }
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            Ok(Self {
                texture,
                framebuffer,
            })
        }
    }

    unsafe fn destroy(self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.framebuffer);
            gl.delete_texture(self.texture);
        }
    }
}

/// With its first line at the bottom, as OpenGL wants it.
fn decode(file: &[u8]) -> Result<image::RgbaImage, String> {
    let mut reader = image::ImageReader::new(Cursor::new(file))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(LARGEST);
    limits.max_image_height = Some(LARGEST);
    reader.limits(limits);
    let picture = reader.decode().map_err(|e| e.to_string())?;
    Ok(picture.flipv().into_rgba8())
}

unsafe fn send_picture(
    gl: &glow::Context,
    picture: &image::RgbaImage,
) -> Result<glow::Texture, String> {
    unsafe {
        let texture = texture(gl, glow::LINEAR, glow::CLAMP_TO_EDGE)?;
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            picture.width() as i32,
            picture.height() as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(picture.as_raw())),
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(texture)
    }
}

unsafe fn texture(gl: &glow::Context, filter: u32, edge: u32) -> Result<glow::Texture, String> {
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, filter),
            (glow::TEXTURE_MAG_FILTER, filter),
            (glow::TEXTURE_WRAP_S, edge),
            (glow::TEXTURE_WRAP_T, edge),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        Ok(texture)
    }
}

unsafe fn program(
    gl: &glow::Context,
    version: ShaderVersion,
    parts: &[&str],
) -> Result<glow::Program, String> {
    let start = format!(
        "{}precision highp float;\nprecision highp int;\n",
        version.version_declaration()
    );
    let fragment = parts.concat();
    unsafe {
        let program = gl.create_program()?;
        let mut result = Ok(());
        for (kind, text) in [
            (glow::VERTEX_SHADER, VERTEX),
            (glow::FRAGMENT_SHADER, fragment.as_str()),
        ] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{start}{text}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                result = Err(gl.get_shader_info_log(shader));
            }
            gl.attach_shader(program, shader);
            // Really deleted with the program.
            gl.delete_shader(shader);
        }
        if result.is_ok() {
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                result = Err(gl.get_program_info_log(program));
            }
        }
        if let Err(error) = result {
            gl.delete_program(program);
            return Err(error);
        }
        Ok(program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_never_larger_than_needed() {
        assert_eq!(picture_size(800, 600), (800, 600));
        assert_eq!(picture_size(3840, 2160), (1920, 1080));
        assert_eq!(picture_size(0, 0), (1, 1));
    }
}
