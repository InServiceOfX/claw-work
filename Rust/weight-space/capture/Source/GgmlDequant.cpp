// wsp-ggml-dequant: independent oracle. Dequantize a raw tensor payload with
// ggml's own CPU routine (ggml_get_type_traits(type)->to_float) and write the
// FP32 values, so `claw-wsp dequant-check` can compare them with the CUDA C++
// kernels and the Rust reference.
//
// Usage: wsp-ggml-dequant TYPE INPUT.bin ELEMENTS OUTPUT.f32   (OUTPUT must not exist)

#include "ggml.h"

#include <cstdio>
#include <cstdlib>
#include <string>
#include <vector>

int main(int argc, char ** argv) {
    if (argc != 5) {
        std::fprintf(stderr, "usage: %s TYPE INPUT.bin ELEMENTS OUTPUT.f32\n", argv[0]);
        return 2;
    }
    const auto type = static_cast<ggml_type>(std::atoi(argv[1]));
    const long long elements = std::atoll(argv[3]);
    if (type < 0 || type >= GGML_TYPE_COUNT || elements <= 0) {
        std::fprintf(stderr, "invalid type or element count\n");
        return 2;
    }
    const ggml_type_traits * traits = ggml_get_type_traits(type);
    if (traits == nullptr || traits->to_float == nullptr) {
        std::fprintf(stderr, "type %d has no to_float routine\n", static_cast<int>(type));
        return 2;
    }
    std::FILE * in = std::fopen(argv[2], "rb");
    if (in == nullptr) {
        std::fprintf(stderr, "cannot open input\n");
        return 2;
    }
    std::vector<unsigned char> raw;
    unsigned char buffer[1 << 16];
    size_t n;
    while ((n = std::fread(buffer, 1, sizeof(buffer), in)) > 0) raw.insert(raw.end(), buffer, buffer + n);
    std::fclose(in);
    if (raw.size() != ggml_row_size(type, elements)) {
        std::fprintf(stderr, "input holds %zu bytes, type needs %zu\n", raw.size(), ggml_row_size(type, elements));
        return 1;
    }
    std::vector<float> values(static_cast<size_t>(elements));
    traits->to_float(raw.data(), values.data(), elements);
    std::FILE * out = std::fopen(argv[4], "wbx");
    if (out == nullptr || std::fwrite(values.data(), sizeof(float), values.size(), out) != values.size() || std::fclose(out) != 0) {
        std::fprintf(stderr, "cannot write output (it must not exist)\n");
        return 1;
    }
    return 0;
}
