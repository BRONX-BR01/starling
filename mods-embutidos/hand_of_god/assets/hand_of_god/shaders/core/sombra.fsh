#version 330
// Hand of God: `SolRenderTypes.sombraMultiplicar` — a sombra assada do Void multiplica a cor da
// superfície (128 é neutro: o blend é DST_COLOR * SRC_COLOR + SRC_COLOR * DST_COLOR).
uniform sampler2D Sombra;

in vec2 texCoord0;
in vec4 vertexColor;

out vec4 fragColor;

void main() {
    vec4 c = texture(Sombra, texCoord0);
    fragColor = vec4(mix(vec3(0.5), c.rgb, vertexColor.a), 1.0);
}
