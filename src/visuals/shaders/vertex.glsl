// From -1 to 1 on the height of the picture, and further on its width.
out vec2 at;
uniform float aspect;

// A single triangle that covers the whole picture.
void main() {
    vec2 corner = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
    at = corner * vec2(aspect, 1.0);
    gl_Position = vec4(corner, 0.0, 1.0);
}
