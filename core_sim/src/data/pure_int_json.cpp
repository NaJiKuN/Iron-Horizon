#include "iron_horizon/data/pure_int_json.hpp"

#include <algorithm>
#include <limits>
#include <utility>

namespace iron_horizon::sim {

JsonValue JsonValue::MakeBool(bool v) noexcept {
    JsonValue out;
    out.type_ = JsonType::Bool;
    out.bool_val_ = v;
    return out;
}

JsonValue JsonValue::MakeInt64(int64_t v) noexcept {
    JsonValue out;
    out.type_ = JsonType::Int64;
    out.int_val_ = v;
    return out;
}

JsonValue JsonValue::MakeString(std::string v) noexcept {
    JsonValue out;
    out.type_ = JsonType::String;
    out.str_val_ = std::move(v);
    return out;
}

JsonValue JsonValue::MakeArray(ArrayType v) noexcept {
    JsonValue out;
    out.type_ = JsonType::Array;
    out.array_val_ = std::move(v);
    return out;
}

JsonValue JsonValue::MakeObject(ObjectType v) noexcept {
    JsonValue out;
    out.type_ = JsonType::Object;
    std::sort(v.begin(), v.end(),
              [](const ObjectEntry& a, const ObjectEntry& b) { return a.first < b.first; });
    out.object_val_ = std::move(v);
    return out;
}

const JsonValue* JsonValue::Find(std::string_view key) const noexcept {
    if (type_ != JsonType::Object) {
        return nullptr;
    }
    const auto it = std::lower_bound(
        object_val_.begin(), object_val_.end(), key,
        [](const ObjectEntry& entry, std::string_view k) { return entry.first < k; });
    if (it != object_val_.end() && it->first == key) {
        return &it->second;
    }
    return nullptr;
}

namespace {

class Parser {
public:
    explicit Parser(std::string_view src) noexcept : src_(src) {}

    JsonParseResult Run() noexcept {
        SkipWhitespace();
        JsonValue root;
        if (!ParseValue(root, 0)) {
            return MakeErrorResult();
        }
        SkipWhitespace();
        if (pos_ != src_.size()) {
            SetError("Unexpected trailing characters after root JSON value");
            return MakeErrorResult();
        }
        JsonParseResult res;
        res.ok = true;
        res.root = std::move(root);
        return res;
    }

private:
    char Peek() const noexcept { return pos_ < src_.size() ? src_[pos_] : '\0'; }

    char Advance() noexcept {
        const char ch = src_[pos_++];
        if (ch == '\n') {
            ++line_;
            col_ = 1;
        } else {
            ++col_;
        }
        return ch;
    }

    void SkipWhitespace() noexcept {
        while (pos_ < src_.size()) {
            const char c = src_[pos_];
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n') {
                Advance();
            } else {
                break;
            }
        }
    }

    void SetError(std::string msg) noexcept {
        if (error_.empty()) {
            error_ = std::move(msg);
            err_line_ = line_;
            err_col_ = col_;
        }
    }

    JsonParseResult MakeErrorResult() const noexcept {
        JsonParseResult res;
        res.ok = false;
        res.error = error_.empty() ? std::string("Unknown JSON parse error") : error_;
        res.error_line = err_line_;
        res.error_column = err_col_;
        return res;
    }

    bool ParseValue(JsonValue& out, uint32_t depth) noexcept {
        if (depth > PureIntJson::kMaxDepth) {
            SetError("Maximum JSON nesting depth exceeded");
            return false;
        }
        SkipWhitespace();
        if (pos_ >= src_.size()) {
            SetError("Unexpected end of JSON input");
            return false;
        }
        const char c = Peek();
        if (c == '{') {
            return ParseObject(out, depth + 1);
        }
        if (c == '[') {
            return ParseArray(out, depth + 1);
        }
        if (c == '"') {
            std::string str;
            if (!ParseString(str)) {
                return false;
            }
            out = JsonValue::MakeString(std::move(str));
            return true;
        }
        if (c == 't') {
            if (ConsumeLiteral("true")) {
                out = JsonValue::MakeBool(true);
                return true;
            }
            SetError("Invalid literal (expected 'true')");
            return false;
        }
        if (c == 'f') {
            if (ConsumeLiteral("false")) {
                out = JsonValue::MakeBool(false);
                return true;
            }
            SetError("Invalid literal (expected 'false')");
            return false;
        }
        if (c == 'n') {
            if (ConsumeLiteral("null")) {
                out = JsonValue::MakeNull();
                return true;
            }
            SetError("Invalid literal (expected 'null')");
            return false;
        }
        if (c == '-' || (c >= '0' && c <= '9')) {
            return ParseInteger(out);
        }
        SetError("Unexpected token while parsing JSON value");
        return false;
    }

    bool ConsumeLiteral(std::string_view lit) noexcept {
        if (src_.size() - pos_ < lit.size()) {
            return false;
        }
        if (src_.substr(pos_, lit.size()) != lit) {
            return false;
        }
        for (size_t i = 0; i < lit.size(); ++i) {
            Advance();
        }
        return true;
    }

    bool ParseObject(JsonValue& out, uint32_t depth) noexcept {
        Advance();  // '{'
        SkipWhitespace();
        JsonValue::ObjectType entries;
        if (Peek() == '}') {
            Advance();
            out = JsonValue::MakeObject(std::move(entries));
            return true;
        }
        for (;;) {
            SkipWhitespace();
            if (Peek() != '"') {
                SetError("Expected string key in JSON object");
                return false;
            }
            std::string key;
            if (!ParseString(key)) {
                return false;
            }
            SkipWhitespace();
            if (Peek() != ':') {
                SetError("Expected ':' after object key");
                return false;
            }
            Advance();
            JsonValue val;
            if (!ParseValue(val, depth)) {
                return false;
            }
            entries.emplace_back(std::move(key), std::move(val));
            SkipWhitespace();
            const char sep = Peek();
            if (sep == '}') {
                Advance();
                break;
            }
            if (sep == ',') {
                Advance();
                continue;
            }
            SetError("Expected ',' or '}' in JSON object");
            return false;
        }

        std::sort(entries.begin(), entries.end(),
                  [](const JsonValue::ObjectEntry& a, const JsonValue::ObjectEntry& b) {
                      return a.first < b.first;
                  });
        for (size_t i = 1; i < entries.size(); ++i) {
            if (entries[i - 1].first == entries[i].first) {
                SetError("Duplicate key in JSON object: " + entries[i].first);
                return false;
            }
        }
        out = JsonValue::MakeObject(std::move(entries));
        return true;
    }

    bool ParseArray(JsonValue& out, uint32_t depth) noexcept {
        Advance();  // '['
        SkipWhitespace();
        JsonValue::ArrayType items;
        if (Peek() == ']') {
            Advance();
            out = JsonValue::MakeArray(std::move(items));
            return true;
        }
        for (;;) {
            JsonValue elem;
            if (!ParseValue(elem, depth)) {
                return false;
            }
            items.push_back(std::move(elem));
            SkipWhitespace();
            const char sep = Peek();
            if (sep == ']') {
                Advance();
                break;
            }
            if (sep == ',') {
                Advance();
                continue;
            }
            SetError("Expected ',' or ']' in JSON array");
            return false;
        }
        out = JsonValue::MakeArray(std::move(items));
        return true;
    }

    bool ParseHex4(uint32_t& codepoint) noexcept {
        if (src_.size() - pos_ < 4) {
            SetError("Incomplete \\uXXXX unicode escape");
            return false;
        }
        codepoint = 0;
        for (int i = 0; i < 4; ++i) {
            const char c = Advance();
            uint32_t nibble = 0;
            if (c >= '0' && c <= '9') {
                nibble = static_cast<uint32_t>(c - '0');
            } else if (c >= 'a' && c <= 'f') {
                nibble = static_cast<uint32_t>(10 + (c - 'a'));
            } else if (c >= 'A' && c <= 'F') {
                nibble = static_cast<uint32_t>(10 + (c - 'A'));
            } else {
                SetError("Invalid hex digit in \\uXXXX escape");
                return false;
            }
            codepoint = (codepoint << 4) | nibble;
        }
        return true;
    }

    static void AppendUtf8(std::string& dst, uint32_t cp) noexcept {
        if (cp <= 0x7FU) {
            dst.push_back(static_cast<char>(cp));
        } else if (cp <= 0x7FFU) {
            dst.push_back(static_cast<char>(0xC0U | (cp >> 6)));
            dst.push_back(static_cast<char>(0x80U | (cp & 0x3FU)));
        } else if (cp <= 0xFFFFU) {
            dst.push_back(static_cast<char>(0xE0U | (cp >> 12)));
            dst.push_back(static_cast<char>(0x80U | ((cp >> 6) & 0x3FU)));
            dst.push_back(static_cast<char>(0x80U | (cp & 0x3FU)));
        } else {
            dst.push_back(static_cast<char>(0xF0U | (cp >> 18)));
            dst.push_back(static_cast<char>(0x80U | ((cp >> 12) & 0x3FU)));
            dst.push_back(static_cast<char>(0x80U | ((cp >> 6) & 0x3FU)));
            dst.push_back(static_cast<char>(0x80U | (cp & 0x3FU)));
        }
    }

    bool ParseString(std::string& out) noexcept {
        Advance();  // '"'
        out.clear();
        while (pos_ < src_.size()) {
            const char c = Advance();
            if (c == '"') {
                return true;
            }
            if (static_cast<unsigned char>(c) < 0x20U) {
                SetError("Unescaped control character in JSON string");
                return false;
            }
            if (c == '\\') {
                if (pos_ >= src_.size()) {
                    SetError("Unterminated escape sequence in JSON string");
                    return false;
                }
                const char esc = Advance();
                switch (esc) {
                    case '"': out.push_back('"'); break;
                    case '\\': out.push_back('\\'); break;
                    case '/': out.push_back('/'); break;
                    case 'b': out.push_back('\b'); break;
                    case 'f': out.push_back('\f'); break;
                    case 'n': out.push_back('\n'); break;
                    case 'r': out.push_back('\r'); break;
                    case 't': out.push_back('\t'); break;
                    case 'u': {
                        uint32_t cp = 0;
                        if (!ParseHex4(cp)) {
                            return false;
                        }
                        if (cp >= 0xD800U && cp <= 0xDBFFU) {
                            if (src_.size() - pos_ < 2 || src_[pos_] != '\\' ||
                                src_[pos_ + 1] != 'u') {
                                SetError("Invalid high surrogate without low surrogate");
                                return false;
                            }
                            Advance();
                            Advance();
                            uint32_t low = 0;
                            if (!ParseHex4(low) || low < 0xDC00U || low > 0xDFFFU) {
                                SetError("Invalid low surrogate in unicode escape");
                                return false;
                            }
                            cp = 0x10000U + (((cp - 0xD800U) << 10) | (low - 0xDC00U));
                        }
                        AppendUtf8(out, cp);
                        break;
                    }
                    default:
                        SetError("Invalid escape character in JSON string");
                        return false;
                }
            } else {
                out.push_back(c);
            }
        }
        SetError("Unterminated JSON string literal");
        return false;
    }

    bool ParseInteger(JsonValue& out) noexcept {
        bool neg = false;
        if (Peek() == '-') {
            neg = true;
            Advance();
        }
        if (pos_ >= src_.size() || Peek() < '0' || Peek() > '9') {
            SetError("Invalid numeric literal");
            return false;
        }

        uint64_t acc = 0;
        const uint64_t limit = neg ? 0x8000000000000000ULL : 0x7FFFFFFFFFFFFFFFULL;

        if (Peek() == '0') {
            Advance();
            if (pos_ < src_.size() && Peek() >= '0' && Peek() <= '9') {
                SetError("Leading zeros forbidden in JSON integer");
                return false;
            }
        } else {
            while (pos_ < src_.size() && Peek() >= '0' && Peek() <= '9') {
                const uint64_t digit = static_cast<uint64_t>(Advance() - '0');
                if (acc > (limit - digit) / 10ULL) {
                    SetError("Integer literal overflows signed 64-bit range");
                    return false;
                }
                acc = acc * 10ULL + digit;
            }
        }

        // Strict PureIntJson invariant: reject floating-point or scientific notation tokens.
        if (pos_ < src_.size()) {
            const char next = Peek();
            if (next == '.') {
                SetError("Floating-point literal ('.') forbidden in PureIntJson");
                return false;
            }
            if (next == 'e' || next == 'E') {
                SetError("Scientific notation ('e'/'E') forbidden in PureIntJson");
                return false;
            }
        }

        if (neg) {
            if (acc == 0x8000000000000000ULL) {
                out = JsonValue::MakeInt64(std::numeric_limits<int64_t>::min());
            } else {
                out = JsonValue::MakeInt64(-static_cast<int64_t>(acc));
            }
        } else {
            out = JsonValue::MakeInt64(static_cast<int64_t>(acc));
        }
        return true;
    }

    std::string_view src_;
    size_t pos_{0};
    uint32_t line_{1};
    uint32_t col_{1};
    std::string error_{};
    uint32_t err_line_{1};
    uint32_t err_col_{1};
};

}  // namespace

JsonParseResult PureIntJson::Parse(std::string_view input) noexcept {
    Parser parser(input);
    return parser.Run();
}

}  // namespace iron_horizon::sim
