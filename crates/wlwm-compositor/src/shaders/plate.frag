// Rectángulo redondeado con relleno, borde y sombra. Las medidas van en píxeles y los colores,
// multiplicados por su opacidad.
precision highp float;

uniform float alpha;
#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

// Tamaño de lo que se dibuja.
uniform vec2 area;
// Contorno de afuera y de adentro del borde: esquina y tamaño.
uniform vec4 outer;
uniform vec4 inner;
// Radio de cada uno, arriba y abajo.
uniform vec4 radii;
uniform float outline_width;
uniform vec4 outline_color;
// Cuánto se extiende y cuánto baja.
uniform vec2 shadow;
uniform vec4 fill_color;
uniform vec4 border_color;
uniform vec4 shadow_color;

varying vec2 v_coords;

float distance_to(vec2 point, vec4 rect, vec2 corners) {
    vec2 middle = rect.zw * 0.5;
    float radius = point.y < rect.y + middle.y ? corners.x : corners.y;
    vec2 q = abs(point - rect.xy - middle) - middle + radius;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - radius;
}

void main() {
    vec2 point = v_coords * area;
    float edge = distance_to(point, outer, radii.xy);
    float whole = clamp(0.5 - edge, 0.0, 1.0);
    float inside = clamp(0.5 - distance_to(point, inner, radii.zw), 0.0, 1.0);

    vec4 color = fill_color * whole;
    float line = max(whole - inside, 0.0);
    color = border_color * line + color * (1.0 - border_color.a * line);
    float rim = max(whole - clamp(0.5 - edge - outline_width, 0.0, 1.0), 0.0);
    color = outline_color * rim + color * (1.0 - outline_color.a * rim);

    // Debajo del rectángulo no hay sombra: se vería a través de lo translúcido.
    if (shadow.x > 0.0 && whole < 1.0) {
        float away = distance_to(point - vec2(0.0, shadow.y), outer, radii.xy);
        float strength = 1.0 - smoothstep(-shadow.x, shadow.x, away);
        color += shadow_color * strength * strength * (1.0 - whole);
    }
    color *= alpha;

#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif
    gl_FragColor = color;
}
