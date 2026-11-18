// wsp-capture: replay token sequences through a GGUF model with llama.cpp and
// record, for each sequence, the mean over its reasoning span of
//   l_out-L        the residual stream after layer L,
//   attn_gated-L   the input of a full-attention layer's output matrix,
//   final_output-L the input of a linear-attention (Gated DeltaNet) layer's
//                  output matrix.
// The sums over tokens run on the GPU in the CUDA C++ kernel
// wsp_masked_token_sum, directly on llama.cpp's device buffers.
//
// Usage: wsp-capture MODEL.gguf INPUT.bin OUTPUT.bin [N_CTX]
// INPUT  (from `claw-wsp capture-input`): "WSPI", u32 version 1, u32 records;
//        per record u32 id length, id, u32 prompt tokens, u32 span tokens,
//        then the prompt and span token IDs (u32).
// OUTPUT (read by src/discovery.rs): "WSPA", u32 version 1, u32 slots,
//        u32 records, slots as (kind, layer, width) u32 triples, then per
//        record u32 id length, id, u32 span tokens and the FP32 means.
// OUTPUT must not exist. Select the GPU with CUDA_VISIBLE_DEVICES.

#include "ggml-backend.h"
#include "ggml.h"
#include "llama.h"
#include "wsp_cuda.h"

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <map>
#include <stdexcept>
#include <string>
#include <vector>

namespace {

enum Kind : uint32_t { residual = 0, attention_input = 1, linear_input = 2 };

struct Slot {
    uint32_t kind;
    uint32_t layer;
    uint32_t width;
};

struct Record {
    std::string id;
    std::vector<int32_t> tokens;
    size_t prompt = 0;
    size_t span = 0;
};

struct State {
    bool discovering = false;  // first pass: learn which tensors exist and their widths
    bool capturing = false;
    std::map<std::string, size_t> slot_by_name;
    std::vector<Slot> slots;
    std::map<std::string, Slot> seen;  // discovery results
    std::vector<std::vector<double>> sums;
    size_t chunk_first = 0;
    size_t chunk_length = 0;
    size_t span_begin = 0;
    size_t span_end = 0;
    size_t hits = 0;
    std::string error;
};

bool parse_name(const char * name, Kind * kind, uint32_t * layer) {
    static const std::pair<const char *, Kind> prefixes[] = {
        {"l_out-", residual}, {"attn_gated-", attention_input}, {"final_output-", linear_input}};
    for (const auto & [prefix, k] : prefixes) {
        const size_t n = std::strlen(prefix);
        if (std::strncmp(name, prefix, n) == 0) {
            char * end = nullptr;
            const unsigned long value = std::strtoul(name + n, &end, 10);
            if (end != name + n && *end == '\0') {
                *kind = k;
                *layer = static_cast<uint32_t>(value);
                return true;
            }
        }
    }
    return false;
}

bool callback(ggml_tensor * t, bool ask, void * user) {
    State & s = *static_cast<State *>(user);
    if (!s.error.empty()) {
        return false;
    }
    if (s.discovering) {
        Kind kind;
        uint32_t layer;
        if (!parse_name(t->name, &kind, &layer)) {
            return ask ? false : true;
        }
        if (!ask) {
            s.seen[t->name] = Slot{kind, layer, static_cast<uint32_t>(t->ne[0])};
        }
        return true;
    }
    const auto it = s.slot_by_name.find(t->name);
    if (ask) {
        return s.capturing && it != s.slot_by_name.end();
    }
    if (it == s.slot_by_name.end() || !s.capturing) {
        return true;
    }
    const Slot & slot = s.slots[it->second];
    const size_t width = static_cast<size_t>(t->ne[0]);
    const size_t tokens = static_cast<size_t>(t->ne[1] * t->ne[2] * t->ne[3]);
    if (t->type != GGML_TYPE_F32 || t->nb[0] != sizeof(float) || width != slot.width ||
        tokens != s.chunk_length || t->nb[1] % sizeof(float) != 0 ||
        (t->ne[2] > 1 && t->nb[2] != t->nb[1] * static_cast<size_t>(t->ne[1]))) {
        s.error = std::string("unexpected layout for ") + t->name;
        return false;
    }
    const size_t stride = t->nb[1] / sizeof(float);
    const size_t first = std::max(s.chunk_first, s.span_begin);
    const size_t last = std::min(s.chunk_first + s.chunk_length, s.span_end);
    if (first < last) {
        const size_t local = first - s.chunk_first;
        const size_t count = last - first;
        std::vector<double> & sums = s.sums[it->second];
        if (t->buffer == nullptr || ggml_backend_buffer_is_host(t->buffer)) {
            const float * x = static_cast<const float *>(t->data);
            for (size_t j = 0; j < width; ++j) {
                double sum = 0.0;
                for (size_t k = local; k < local + count; ++k) {
                    sum += static_cast<double>(x[k * stride + j]);
                }
                sums[j] += sum;
            }
        } else if (wsp_masked_token_sum(static_cast<const float *>(t->data), width, stride, local, count, sums.data()) != 0) {
            s.error = std::string("wsp_masked_token_sum: ") + wsp_cuda_last_error();
            return false;
        }
    }
    ++s.hits;
    return true;
}

uint32_t read_u32(std::ifstream & in) {
    uint32_t v = 0;
    in.read(reinterpret_cast<char *>(&v), 4);
    if (!in) throw std::runtime_error("truncated input");
    return v;
}

void write_u32(std::FILE * f, uint32_t v) {
    if (std::fwrite(&v, 4, 1, f) != 1) throw std::runtime_error("write failed");
}

std::vector<Record> read_input(const char * path, int32_t n_vocab) {
    std::ifstream in(path, std::ios::binary);
    if (!in) throw std::runtime_error("cannot open input");
    char magic[4];
    in.read(magic, 4);
    if (!in || std::memcmp(magic, "WSPI", 4) != 0 || read_u32(in) != 1) throw std::runtime_error("not a capture input");
    const uint32_t count = read_u32(in);
    if (count == 0 || count > 100000) throw std::runtime_error("implausible record count");
    std::vector<Record> records(count);
    for (Record & r : records) {
        const uint32_t length = read_u32(in);
        if (length > 4096) throw std::runtime_error("id too long");
        r.id.resize(length);
        in.read(r.id.data(), length);
        r.prompt = read_u32(in);
        r.span = read_u32(in);
        if (r.prompt == 0 || r.span == 0 || r.prompt + r.span > (1u << 20)) throw std::runtime_error("bad record lengths");
        r.tokens.resize(r.prompt + r.span);
        for (int32_t & token : r.tokens) {
            token = static_cast<int32_t>(read_u32(in));
            if (token < 0 || token >= n_vocab) throw std::runtime_error("token out of vocabulary in " + r.id);
        }
    }
    char extra;
    if (in.read(&extra, 1)) throw std::runtime_error("trailing bytes in input");
    return records;
}

void decode(llama_context * ctx, const std::vector<int32_t> & tokens, size_t first, size_t length) {
    llama_batch batch = llama_batch_init(static_cast<int32_t>(length), 0, 1);
    for (size_t i = 0; i < length; ++i) {
        batch.token[i] = tokens[first + i];
        batch.pos[i] = static_cast<llama_pos>(first + i);
        batch.n_seq_id[i] = 1;
        batch.seq_id[i][0] = 0;
        batch.logits[i] = i + 1 == length;
    }
    batch.n_tokens = static_cast<int32_t>(length);
    const int32_t status = llama_decode(ctx, batch);
    llama_batch_free(batch);
    if (status != 0) throw std::runtime_error("llama_decode failed with status " + std::to_string(status));
}

}  // namespace

int main(int argc, char ** argv) {
    if (argc < 4 || argc > 5) {
        std::fprintf(stderr, "usage: %s MODEL.gguf INPUT.bin OUTPUT.bin [N_CTX]\n", argv[0]);
        return 2;
    }
    std::FILE * out = std::fopen(argv[3], "wbx");
    if (out == nullptr) {
        std::fprintf(stderr, "output exists or cannot be created: %s\n", argv[3]);
        return 2;
    }
    try {
        llama_backend_init();
        llama_model_params model_params = llama_model_default_params();
        model_params.n_gpu_layers = 999;
        llama_model * model = llama_model_load_from_file(argv[1], model_params);
        if (model == nullptr) throw std::runtime_error("model load failed");
        const llama_vocab * vocab = llama_model_get_vocab(model);
        std::vector<Record> records = read_input(argv[2], llama_vocab_n_tokens(vocab));
        size_t longest = 0;
        for (const Record & r : records) longest = std::max(longest, r.tokens.size());
        const uint32_t n_ctx = argc == 5 ? static_cast<uint32_t>(std::stoul(argv[4]))
                                         : static_cast<uint32_t>((longest + 255) / 256 * 256);
        if (longest > n_ctx) throw std::runtime_error("a record exceeds N_CTX");

        State state;
        llama_context_params params = llama_context_default_params();
        params.n_ctx = n_ctx;
        params.n_batch = 512;
        params.n_ubatch = 512;
        params.n_seq_max = 1;
        params.no_perf = true;
        params.cb_eval = callback;
        params.cb_eval_user_data = &state;
        llama_context * ctx = llama_init_from_model(model, params);
        if (ctx == nullptr) throw std::runtime_error("context creation failed");

        // Discovery pass on one token: which named tensors exist, and their widths.
        state.discovering = true;
        decode(ctx, records[0].tokens, 0, 1);
        state.discovering = false;
        llama_memory_clear(llama_get_memory(ctx), true);
        for (const auto & [name, slot] : state.seen) {
            state.slot_by_name[name] = state.slots.size();
            state.slots.push_back(slot);
        }
        if (state.slots.empty()) throw std::runtime_error("no capturable tensors found");
        std::fprintf(stderr, "capturing %zu tensors per token over %zu records\n", state.slots.size(), records.size());

        std::fwrite("WSPA", 1, 4, out);
        write_u32(out, 1);
        write_u32(out, static_cast<uint32_t>(state.slots.size()));
        write_u32(out, static_cast<uint32_t>(records.size()));
        for (const Slot & slot : state.slots) {
            write_u32(out, slot.kind);
            write_u32(out, slot.layer);
            write_u32(out, slot.width);
        }
        for (size_t index = 0; index < records.size(); ++index) {
            const Record & r = records[index];
            state.sums.assign(state.slots.size(), {});
            for (size_t k = 0; k < state.slots.size(); ++k) state.sums[k].assign(state.slots[k].width, 0.0);
            state.span_begin = r.prompt;
            state.span_end = r.prompt + r.span;
            llama_memory_clear(llama_get_memory(ctx), true);
            for (size_t first = 0; first < r.tokens.size(); first += 512) {
                const size_t length = std::min<size_t>(512, r.tokens.size() - first);
                state.chunk_first = first;
                state.chunk_length = length;
                state.capturing = first + length > state.span_begin;
                state.hits = 0;
                decode(ctx, r.tokens, first, length);
                if (!state.error.empty()) throw std::runtime_error(state.error);
                if (state.capturing && state.hits != state.slots.size())
                    throw std::runtime_error("captured " + std::to_string(state.hits) + " of " +
                                             std::to_string(state.slots.size()) + " tensors in " + r.id);
            }
            write_u32(out, static_cast<uint32_t>(r.id.size()));
            std::fwrite(r.id.data(), 1, r.id.size(), out);
            write_u32(out, static_cast<uint32_t>(r.span));
            for (const std::vector<double> & sums : state.sums) {
                std::vector<float> means(sums.size());
                for (size_t j = 0; j < sums.size(); ++j) means[j] = static_cast<float>(sums[j] / static_cast<double>(r.span));
                if (std::fwrite(means.data(), sizeof(float), means.size(), out) != means.size()) throw std::runtime_error("write failed");
            }
            std::fprintf(stderr, "%zu/%zu %s tokens=%zu span=%zu\n", index + 1, records.size(), r.id.c_str(), r.tokens.size(), r.span);
        }
        if (std::fclose(out) != 0) throw std::runtime_error("close failed");
        out = nullptr;
        llama_free(ctx);
        llama_model_free(model);
        llama_backend_free();
    } catch (const std::exception & e) {
        std::fprintf(stderr, "wsp-capture: %s\n", e.what());
        if (out != nullptr) {
            std::fclose(out);
            std::remove(argv[3]);
        }
        return 1;
    }
    return 0;
}
