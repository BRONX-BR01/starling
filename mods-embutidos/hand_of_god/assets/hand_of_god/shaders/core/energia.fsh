#version 330
// Hand of God: `RenderType.energySwirl` do jar (a pele de energia da Telecinese e os brilhos dos
// estouros): a textura vezes a cor do vértice, somada à cena.
uniform sampler2D Energia;

in vec2 texCoord0;
in vec4 vertexColor;

out vec4 fragColor;

void main() {
    vec3 t = texture(Energia, texCoord0).rgb;
    fragColor = vec4(t * vertexColor.rgb, 1.0);
}
