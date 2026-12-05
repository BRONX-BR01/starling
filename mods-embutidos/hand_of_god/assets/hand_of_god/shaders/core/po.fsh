#version 330
// Hand of God: o pedaço com a textura do mob, indo para o cinza do pó (`corPo`) e aceso pelo
// brilho da frente de dissolução (`corBrilho`). mistura = (cinza, brilho, luz).
uniform sampler2D Pele;

in vec2 texCoord0;
in vec4 vertexColor;
in vec4 mistura;

out vec4 fragColor;

void main() {
    vec4 t = texture(Pele, texCoord0);
    if (t.a < 0.1) {
        discard;
    }
    // mistura.w: 0 no corpo preto da silhueta do Void (`Estilo.corpoPreto`).
    vec3 base = mistura.w > 0.5 ? t.rgb : vec3(0.0);
    vec3 c = mix(base, vertexColor.rgb, mistura.x);
    c = mix(c, vec3(0.93, 0.89, 0.82), mistura.y);
    c *= mistura.z;
    fragColor = vec4(c, vertexColor.a);
}
