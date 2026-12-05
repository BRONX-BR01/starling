#version 330
// Hand of God: `TelecineseParticula` (o sprite `glow`, translúcido e aceso).
uniform sampler2D Brilho;

in vec2 texCoord0;
in vec4 vertexColor;

out vec4 fragColor;

void main() {
    vec4 c = texture(Brilho, texCoord0) * vertexColor;
    if (c.a < 0.1) {
        discard;
    }
    fragColor = c;
}
