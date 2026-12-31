
void main() {
    vec2 place = at / vec2(aspect, 1.0);
    vec3 light = texture(last, place * 0.5 + 0.5).rgb;
    // Darker corners.
    light *= 1.0 - 0.25 * dot(place, place) * 0.5;
    result = vec4(light, 1.0);
}
