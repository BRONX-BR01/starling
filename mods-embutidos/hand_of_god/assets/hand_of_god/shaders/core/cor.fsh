#version 330
// Hand of God: cor do vértice, com o alfa de cada canto no uv.x (as fitas, o brilho aditivo,
// a onda de choque e a inversão da tela).
in vec2 texCoord0;
in vec4 vertexColor;
out vec4 fragColor;

void main() {
    fragColor = vec4(vertexColor.rgb, vertexColor.a * clamp(texCoord0.x, 0.0, 1.0));
}
