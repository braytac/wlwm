#version 100

//_DEFINES_

// Desenfoque gaussiano en una dirección. Se aplica dos veces: a lo ancho y a lo alto.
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

// Dos píxeles de la textura en la dirección que se desenfoca.
uniform vec2 blur_step;

void main() {
    vec3 sum = vec3(0.0);
    float total = 0.0;
    for (int index = -6; index <= 6; index++) {
        // Entre dos píxeles la GPU da el promedio: así ninguno queda sin contar.
        float away = float(index) + 0.25;
        float weight = exp(-away * away / 12.0);
        sum += texture2D(tex, v_coords + blur_step * away).rgb * weight;
        total += weight;
    }
    vec4 color = vec4(sum / total, 1.0) * alpha;

#if defined(DEBUG_FLAGS)
    if (tint == 1.0)
        color = vec4(0.0, 0.2, 0.0, 0.2) + color * 0.8;
#endif
    gl_FragColor = color;
}
