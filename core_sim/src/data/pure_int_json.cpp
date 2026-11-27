#include "iron_horizon/data/pure_int_json.hpp"

#include <cstddef>
#include <cstdint>
#include <limits>
#include <string>
#include <string_view>

namespace iron_horizon::sim {

namespace {

bool IsDigit(char c) noexcept {
    return c >= '0' && c <= '9';
}

int HexDigitValue(char c) noexcept {
    if (c >= '0' && c <= '9') {
        return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
        return 10 + (c - 'a');
    }
    if (c >= 'A' && c <= 'F') {
        return 10 + (c - 'A');
    }
    return -1;
}

void AppendUtf8(std::string& out, uint32_t cp) {
    if (cp <= 0x7FU) {
        out.push_back(static_cast<char>(cp));
    } else if (cp <= 0x7FFU) {
        out.push_back(static_cast<char>(0xC0U | (cp >> 6U)));
        out.push_back(static_cast<char>(0x80U | (cp & 0x3FU)));
    } else if (cp <= 0xFFFFU) {
        out.push_back(static_cast<char>(0xE0U | (cp >> 12U)));
        out.push_back(static_cast<char>(0x80U | ((cp >> 6U) & 0x3FU)));
        out.push_back(static_cast<char>(0x80U | (cp & 0x3FU)));
    } else {
        out.push_back(static_cast<char>(0xF0U | (cp >> 18U)));
        out.push_back(static_cast<char>(0x80U | ((cp >> 12U) & 0x3FU)));
        out.push_back(static_cast<char>(0x80U | ((cp >> 6U) & 0x3FU)));
        out.push_back(static_cast<char>(0x80U | (cp & 0x3FU)));
    }
}

class Parser {
public:
    Parser(std::string_view input, uint32_t max_depth) noexcept
        : input_(input), max_depth_(max_depth) {}

    JsonParseResult Parse() {
        SkipWhitespace();
        JsonValue root{};
        if (!ParseValue(root, 0U)) {
            return MakeError();
        }
        SkipWhitespace();
        if (pos_ != input_.size()) {
            SetError("Unexpected trailing token after root JSON value");
            return MakeError();
        }
        JsonParseResult res{};
        res.ok = true;
        res.value = std::move(root);
        return res;
    }

private:
    char Peek() const noexcept {
        return pos_ < input_.size() ? input_[pos_] : '\0';
    }

    bool AtEnd() const noexcept {
        return pos_ >= input_.size();
    }

    char Advance() noexcept {
        const char ch = input_[pos_++];
        if (ch == '\n') {
            ++line_;
            col_ = 1U;
        } else {
            ++col_;
        }
        return ch;
    }

    void SkipWhitespace() noexcept {
        while (!AtEnd()) {
            const char c = Peek();
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n') {
                Advance();
            } else {
                break;
            }
        }
    }

    void SetError(std::string msg) {
        if (error_.empty()) {
            error_ = std::move(msg);
            error_line_ = line_;
            error_col_ = col_;
        }
    }

    void SetErrorAt(std::string msg, uint32_t line, uint32_t col) {
        if (error_.empty()) {
            error_ = std::move(msg);
            error_line_ = line;
            error_col_ = col;
        }
    }

    JsonParseResult MakeError() const {
        JsonParseResult res{};
        res.ok = false;
        res.error = error_;
        res.error_line = error_line_;
        res.error_col = error_col_;
        return res;
    }

    bool ParseValue(JsonValue& out, uint32_t depth) {
        if (depth > max_depth_) {
            SetError("Maximum JSON nesting depth exceeded");
            return false;
        }
        SkipWhitespace();
        if (AtEnd()) {
            SetError("Unexpected end of JSON input");
            return false;
        }
        const char c = Peek();
        if (c == '{') {
            return ParseObject(out, depth + 1U);
        }
        if (c == '[') {
            return ParseArray(out, depth + 1U);
        }
        if (c == '"') {
            std::string s;
            if (!ParseString(s)) {
                return false;
            }
            out = JsonValue(std::move(s));
            return true;
        }
        if (c == 't') {
            if (!ConsumeLiteral("true")) {
                return false;
            }
            out = JsonValue(true);
            return true;
        }
        if (c == 'f') {
            if (!ConsumeLiteral("false")) {
                return false;
            }
            out = JsonValue(false);
            return true;
        }
        if (c == 'n') {
            if (!ConsumeLiteral("null")) {
                return false;
            }
            out = JsonValue(nullptr);
            return true;
        }
        if (c == '-' || IsDigit(c)) {
            int64_t val = 0;
            if (!ParseInt64(val)) {
                return false;
            }
            out = JsonValue(val);
            return true;
        }
        SetError("Unexpected character while parsing JSON value");
        return false;
    }

    bool ConsumeLiteral(std::string_view lit) {
        const uint32_t start_line = line_;
        const uint32_t start_col = col_;
        if (input_.substr(pos_, lit.size()) != lit) {
            SetErrorAt("Invalid JSON literal", start_line, start_col);
            return false;
        }
        for (std::size_t i = 0; i < lit.size(); ++i) {
            Advance();
        }
        return true;
    }

    bool ParseHex4(uint32_t& code_unit) {
        code_unit = 0U;
        for (int i = 0; i < 4; ++i) {
            if (AtEnd()) {
                SetError("Truncated \\uXXXX escape sequence");
                return false;
            }
            const int d = HexDigitValue(Advance());
            if (d < 0) {
                SetError("Invalid hex digit in \\uXXXX escape sequence");
                return false;
            }
            code_unit = (code_unit << 4U) | static_cast<uint32_t>(d);
        }
        return true;
    }

    bool ParseString(std::string& out) {
        const uint32_t start_line = line_;
        const uint32_t start_col = col_;
        if (Advance() != '"') {
            SetErrorAt("Expected '\"' at start of string", start_line, start_col);
            return false;
        }
        out.clear();
        while (!AtEnd()) {
            const unsigned char uch = static_cast<unsigned char>(Advance());
            if (uch == '"') {
                return true;
            }
            if (uch < 0x20U) {
                SetError("Unescaped control character in JSON string");
                return false;
            }
            if (uch == '\\') {
                if (AtEnd()) {
                    SetError("Unterminated escape sequence in JSON string");
                    return false;
                }
                const char esc = Advance();
                switch (esc) {
                    case '"':  out.push_back('"'); break;
                    case '\\': out.push_back('\\'); break;
                    case '/':  out.push_back('/'); break;
                    case 'b':  out.push_back('\b'); break;
                    case 'f':  out.push_back('\f'); break;
                    case 'n':  out.push_back('\n'); break;
                    case 'r':  out.push_back('\r'); break;
                    case 't':  out.push_back('\t'); break;
                    case 'u': {
                        uint32_t cp = 0U;
                        if (!ParseHex4(cp)) {
                            return false;
                        }
                        if (cp >= 0xD800U && cp <= 0xDBFFU) {
                            if (input_.substr(pos_, 2U) != "\\u") {
                                SetError("Unpaired high UTF-16 surrogate in JSON string");
                                return false;
                            }
                            Advance();
                            Advance();
                            uint32_t low = 0U;
                            if (!ParseHex4(low)) {
                                return false;
                            }
                            if (low < 0xDC00U || low > 0xDFFFU) {
                                SetError("Invalid low UTF-16 surrogate in JSON string");
                                return false;
                            }
                            cp = 0x10000U + ((cp - 0xD800U) << 10U) + (low - 0xDC00U);
                        } else if (cp >= 0xDC00U && cp <= 0xDFFFU) {
                            SetError("Unpaired low UTF-16 surrogate in JSON string");
                            return false;
                        }
                        AppendUtf8(out, cp);
                        break;
                    }
                    default:
                        SetError("Invalid escape character in JSON string");
                        return false;
                }
            } else {
                out.push_back(static_cast<char>(uch));
            }
        }
        SetErrorAt("Unterminated JSON string", start_line, start_col);
        return false;
    }

    bool ParseInt64(int64_t& out) {
        const uint32_t start_line = line_;
        const uint32_t start_col = col_;
        bool neg = false;
        if (Peek() == '-') {
            neg = true;
            Advance();
        }
        if (AtEnd() || !IsDigit(Peek())) {
            SetErrorAt("Expected digit in integer literal", start_line, start_col);
            return false;
        }

        const uint64_t max_mag = neg ? 0x8000000000000000ULL : 0x7FFFFFFFFFFFFFFFULL;
        uint64_t mag = 0ULL;

        if (Peek() == '0') {
            Advance();
            if (!AtEnd() && IsDigit(Peek())) {
                SetErrorAt("Leading zeros are not permitted in JSON integers", start_line, start_col);
                return false;
            }
            if (neg) {
                SetErrorAt("Negative zero '-0' is forbidden in pure-integer JSON", start_line, start_col);
                return false;
            }
        } else {
            while (!AtEnd() && IsDigit(Peek())) {
                const uint64_t digit = static_cast<uint64_t>(Advance() - '0');
                if (mag > (max_mag - digit) / 10ULL) {
                    SetErrorAt("Integer literal overflows signed 64-bit range", start_line, start_col);
                    return false;
                }
                mag = mag * 10ULL + digit;
            }
        }

        // Explicitly reject floating-point decimals or scientific notation
        if (!AtEnd()) {
            const char next = Peek();
            if (next == '.' || next == 'e' || next == 'E') {
                SetError("Floating-point or scientific notation literal is strictly forbidden in pure-integer JSON");
                return false;
            }
        }

        if (neg) {
            if (mag == 0x8000000000000000ULL) {
                out = std::numeric_limits<int64_t>::min();
            } else {
                out = -static_cast<int64_t>(mag);
            }
        } else {
            out = static_cast<int64_t>(mag);
        }
        return true;
    }

    bool ParseArray(JsonValue& out, uint32_t depth) {
        Advance(); // '['
        JsonValue::Array arr;
        SkipWhitespace();
        if (!AtEnd() && Peek() == ']') {
            Advance();
            out = JsonValue(std::move(arr));
            return true;
        }
        for (;;) {
            JsonValue elem{};
            if (!ParseValue(elem, depth)) {
                return false;
            }
            arr.push_back(std::move(elem));
            SkipWhitespace();
            if (AtEnd()) {
                SetError("Unterminated JSON array");
                return false;
            }
            const char c = Peek();
            if (c == ',') {
                Advance();
                continue;
            }
            if (c == ']') {
                Advance();
                out = JsonValue(std::move(arr));
                return true;
            }
            SetError("Expected ',' or ']' in JSON array");
            return false;
        }
    }

    bool ParseObject(JsonValue& out, uint32_t depth) {
        Advance(); // '{'
        JsonValue::Object obj;
        SkipWhitespace();
        if (!AtEnd() && Peek() == '}') {
            Advance();
            out = JsonValue(std::move(obj));
            return true;
        }
        for (;;) {
            SkipWhitespace();
            if (AtEnd() || Peek() != '"') {
                SetError("Expected string key in JSON object");
                return false;
            }
            const uint32_t key_line = line_;
            const uint32_t key_col = col_;
            std::string key;
            if (!ParseString(key)) {
                return false;
            }
            SkipWhitespace();
            if (AtEnd() || Peek() != ':') {
                SetError("Expected ':' after JSON object key");
                return false;
            }
            Advance();
            JsonValue val{};
            if (!ParseValue(val, depth)) {
                return false;
            }
            auto [it, inserted] = obj.emplace(std::move(key), std::move(val));
            if (!inserted) {
                SetErrorAt("Duplicate key in JSON object", key_line, key_col);
                return false;
            }
            SkipWhitespace();
            if (AtEnd()) {
                SetError("Unterminated JSON object");
                return false;
            }
            const char c = Peek();
            if (c == ',') {
                Advance();
                continue;
            }
            if (c == '}') {
                Advance();
                out = JsonValue(std::move(obj));
                return true;
            }
            SetError("Expected ',' or '}' in JSON object");
            return false;
        }
    }

    std::string_view input_;
    std::size_t pos_{0U};
    uint32_t line_{1U};
    uint32_t col_{1U};
    uint32_t max_depth_{64U};
    std::string error_{};
    uint32_t error_line_{0U};
    uint32_t error_col_{0U};
};

} // namespace

JsonParseResult ParsePureIntJson(std::string_view input, uint32_t max_depth) {
    Parser parser(input, max_depth);
    return parser.Parse();
}

} // namespace iron_horizon::sim
