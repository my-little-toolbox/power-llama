in vec2 at;
out vec4 result;

// The picture before this one.
uniform sampler2D last;
// Left, right, and spectrum.
uniform sampler2D sound;
uniform float aspect;
// Height of a line of the picture, in the units of `at`.
uniform float line;
// In seconds. `travel` goes faster when the music is stronger.
uniform float time;
uniform float travel;
// Around 1, more when they are stronger than usual.
uniform float bass;
uniform float mids;
uniform float trebles;
// 1 on a beat, then back to 0.
uniform float pulse;
// Pictures of 1/60 second since the last one.
uniform float steps;
uniform float opacity;

const float PI = 3.14159265;

mat2 turn(float angle) {
    float c = cos(angle), s = sin(angle);
    return mat2(c, s, -s, c);
}

float hash(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

// Smooth, from 0 to 1.
float noise(vec2 p) {
    vec2 cell = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float below = mix(hash(cell), hash(cell + vec2(1.0, 0.0)), f.x);
    float above = mix(hash(cell + vec2(0.0, 1.0)), hash(cell + vec2(1.0, 1.0)), f.x);
    return mix(below, above, f.y);
}

// Colors that follow one another, and change slowly.
vec3 color(float t) {
    vec3 shift = vec3(0.0, 0.33, 0.67) + 0.15 * sin(time * vec3(0.07, 0.05, 0.03));
    return 0.5 + 0.5 * cos(2.0 * PI * (t + time * 0.02 + shift));
}

// `x` from 0 to 1.
vec2 sides(float x) {
    return texture(sound, vec2(x, 0.5)).rg;
}

float wave(float x) {
    vec2 both = sides(x);
    return 0.5 * (both.x + both.y);
}

// The same, but its end joins its start: for circles.
float ring(float x) {
    x = fract(x);
    float to_end = smoothstep(0.85, 1.0, x);
    return mix(wave(x * 0.9), wave(0.0), to_end);
}

float level(float x) {
    return texture(sound, vec2(x, 0.5)).b;
}

// Light of a line at some distance.
float glow(float away, float width) {
    float near = width / (abs(away) + width);
    return near * near;
}
