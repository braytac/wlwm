#version 100

//_DEFINES_

// Una textura recortada con esquinas redondeadas. Es el sombreador de smithay más el recorte.
#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif

precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

uniform float alpha;
varying vec2 v_coords;

#if defined(DEBUG_FLAGS)
uniform float tint;
#endif

// Llevan de la textura a la posición en píxeles dentro del recorte.
uniform vec3 to_x;
uniform vec3 to_y;
uniform vec2 clip_size;
uniform float clip_radius;

void main() {
    vec4 color = texture2D(tex, v_coords);
#if defined(NO_ALPHA)
    color = vec4(color.rgb, 1.0);
#endif

    vec3 place = vec3(v_coords, 1.0);
    vec2 middle = clip_size * 0.5;
    vec2 q = abs(vec2(dot(to_x, place), dot(to_y, place)) - middle) - middle + clip_radius;
    float away = min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - clip_radius;
    color *= alpha * clamp(0.5 - away, 0.0, 1.0);

#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif
    gl_FragColor = color;
}
