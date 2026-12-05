#version 330
// Hand of God: um triângulo que cobre a tela inteira (a passada da lente e da onda de choque).
in vec3 Position;
in vec2 UV0;
in vec4 Color;

void main() {
    gl_Position = vec4(Position.xy, 0.0, 1.0);
}
