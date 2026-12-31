
void main() {
    vec2 from = at + (origin(at) - at) * steps;
    vec3 before = texture(last, from / vec2(aspect, 1.0) * 0.5 + 0.5).rgb;
    // What is subtracted makes sure that dark colors end.
    before = max(before * pow(fade(), steps) - 0.0012 * steps, 0.0);
    // Light over light, without going over white.
    vec3 light = 1.0 - pow(1.0 - clamp(paint(at), 0.0, 0.999), vec3(steps));
    result = vec4(before + light * (1.0 - before), opacity);
}
