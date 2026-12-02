/* stb_image's code for texture_image_decode.cpp, made as the runtime makes it
 * (runtime/src/psx_window_icon.cpp): PNG and JPEG from memory only. */
#define STB_IMAGE_IMPLEMENTATION
#define STBI_ONLY_PNG
#define STBI_ONLY_JPEG
#define STBI_NO_STDIO
#include "../../runtime/third_party/stb_image.h"
