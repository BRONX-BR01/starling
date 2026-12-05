#version 330
// Hand of God: os pedaços do corpo desintegrado (`Poeira.fragmento`), já relativos à câmera.
#moj_import <minecraft:dynamictransforms.glsl>
#moj_import <minecraft:projection.glsl>

in vec3 Position;
in vec2 UV0;
in vec4 Color;
in vec4 Mistura;

out vec2 texCoord0;
out vec4 vertexColor;
out vec4 mistura;

void main() {
    gl_Position = ProjMat * ModelViewMat * vec4(Position, 1.0);
    texCoord0 = UV0;
    vertexColor = Color;
    mistura = Mistura;
}
