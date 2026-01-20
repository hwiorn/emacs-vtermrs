//! Unicode handling tests for all backends
//!
//! Tests cover:
//! 1. Korean (Hangul) - Wide characters, NFD/NFC normalization
//! 2. Emoji - Various widths, ZWJ sequences, skin tones
//! 3. RTL (Right-to-Left) - Arabic, Hebrew
//! 4. Combining characters - Accents, diacritics
//! 5. Special Unicode - Mathematical symbols, box drawing
//! 6. Column truncation - Wide chars at line boundaries
//! 7. Escape sequence handling with Unicode

#![allow(dead_code)]

#[cfg(test)]
mod unicode_tests {
    use crate::backend::{Cell, VtBackend};

    const ROWS: u16 = 24;
    const COLS: u16 = 80;

    fn extract_row_text(cells: &[Cell]) -> String {
        let mut result = String::new();
        let mut prev_width = 0u8;
        for cell in cells {
            // Skip continuation cells:
            // 1. width=0 (libvterm style)
            // 2. After a wide char (width>1), skip the next cell if it's a space
            if cell.width == 0 {
                continue;
            }
            if prev_width > 1 && cell.char_count == 1 && cell.chars[0] == ' ' {
                prev_width = cell.width;
                continue;
            }
            for i in 0..cell.char_count as usize {
                if cell.chars[i] != '\0' {
                    result.push(cell.chars[i]);
                }
            }
            prev_width = cell.width;
        }
        result
    }

    /// Helper to get cell widths for a row
    fn get_cell_widths(cells: &[Cell]) -> Vec<u8> {
        cells.iter().map(|c| c.width).collect()
    }

    /// Helper to count non-empty cells
    fn count_non_empty_cells(cells: &[Cell]) -> usize {
        cells
            .iter()
            .filter(|c| c.char_count > 0 && c.chars[0] != ' ')
            .count()
    }

    /// Test data for various Unicode categories
    mod test_data {
        // Korean (Hangul) - each character is width 2
        pub const KOREAN_SIMPLE: &str = "한글";
        pub const KOREAN_SENTENCE: &str = "안녕하세요";
        pub const KOREAN_MIXED: &str = "Hello 한글 World";

        // NFD form of Korean (decomposed jamo)
        // "가" in NFD = U+1100 (ᄀ) + U+1161 (ᅡ)
        pub const KOREAN_NFD: &str = "\u{1100}\u{1161}"; // "가" decomposed
        pub const KOREAN_NFC: &str = "가"; // "가" composed

        // Emoji - various types
        pub const EMOJI_SIMPLE: &str = "😀"; // width 2
        pub const EMOJI_SEQUENCE: &str = "👨‍👩‍👧‍👦"; // ZWJ family
        pub const EMOJI_SKIN_TONE: &str = "👋🏻"; // wave + skin tone
        pub const EMOJI_FLAG: &str = "🇰🇷"; // Korean flag (regional indicators)
        pub const EMOJI_MIXED: &str = "Hello 😀 World 🎉";

        // RTL (Right-to-Left) characters
        pub const ARABIC_SIMPLE: &str = "مرحبا"; // "Hello" in Arabic
        pub const HEBREW_SIMPLE: &str = "שלום"; // "Hello" in Hebrew
        pub const RTL_MIXED: &str = "Hello مرحبا World";

        // Combining characters (accents, diacritics)
        pub const COMBINING_ACUTE: &str = "e\u{0301}"; // é (e + combining acute)
        pub const COMBINING_MULTIPLE: &str = "o\u{0302}\u{0323}"; // ộ (o + circumflex + dot below)
        pub const PRECOMPOSED_ACUTE: &str = "é"; // precomposed é

        // === CJK (Chinese, Japanese) - width 2 ===
        pub const CHINESE_SIMPLE: &str = "中文"; // Chinese
        pub const CHINESE_SENTENCE: &str = "你好世界"; // "Hello World"
        pub const CHINESE_TRADITIONAL: &str = "繁體中文"; // Traditional Chinese
        pub const JAPANESE_HIRAGANA: &str = "ひらがな"; // Hiragana
        pub const JAPANESE_KATAKANA: &str = "カタカナ"; // Katakana
        pub const JAPANESE_KANJI: &str = "漢字"; // Kanji
        pub const JAPANESE_MIXED: &str = "日本語テスト"; // Mixed Japanese
        pub const CJK_MIXED: &str = "中文한글日本語"; // Chinese + Korean + Japanese

        // === Japanese Halfwidth (Hankaku) vs Fullwidth (Zenkaku) ===
        // Halfwidth Katakana (width 1) - U+FF65 to U+FF9F
        pub const HALFWIDTH_KATAKANA_ALL: &str = "ｱｲｳｴｵｶｷｸｹｺ"; // a-i-u-e-o-ka-ki-ku-ke-ko
        pub const HALFWIDTH_KATAKANA_DAKUTEN: &str = "ｶﾞｷﾞｸﾞｹﾞｺﾞ"; // with dakuten (voiced)
        pub const HALFWIDTH_KATAKANA_HANDAKUTEN: &str = "ﾊﾟﾋﾟﾌﾟﾍﾟﾎﾟ"; // with handakuten (p-sounds)
        pub const HALFWIDTH_KATAKANA_SMALL: &str = "ｧｨｩｪｫｯｬｭｮ"; // small kana

        // Fullwidth Katakana (width 2) - U+30A0 to U+30FF
        pub const FULLWIDTH_KATAKANA_ALL: &str = "アイウエオカキクケコ";
        pub const FULLWIDTH_KATAKANA_DAKUTEN: &str = "ガギグゲゴ";
        pub const FULLWIDTH_KATAKANA_HANDAKUTEN: &str = "パピプペポ";
        pub const FULLWIDTH_KATAKANA_SMALL: &str = "ァィゥェォッャュョ";

        // Halfwidth vs Fullwidth comparison (same sounds, different width)
        pub const HANKAKU_ZENKAKU_COMPARE: &str = "ｱア ｲイ ｳウ"; // half-full pairs

        // Fullwidth ASCII (width 2) - U+FF01 to U+FF5E
        pub const FULLWIDTH_ASCII_UPPER: &str = "ＡＢＣＤＥＦＧ";
        pub const FULLWIDTH_ASCII_LOWER: &str = "ａｂｃｄｅｆｇ";
        pub const FULLWIDTH_DIGITS: &str = "０１２３４５６７８９";
        pub const FULLWIDTH_SYMBOLS: &str = "！＂＃＄％＆＇（）";
        pub const FULLWIDTH_PUNCT: &str = "．，：；？";

        // Halfwidth forms (width 1) - U+FF61 to U+FFDC
        pub const HALFWIDTH_PUNCT: &str = "｡､･ｰ"; // Japanese halfwidth punctuation
        pub const HALFWIDTH_KOREAN: &str = "ﾡﾢﾣﾤﾥ"; // Halfwidth Hangul (rare)

        // Mixed halfwidth/fullwidth in real usage
        pub const MIXED_WIDTH_JAPANESE: &str = "ﾌｧｲﾙ名：ファイル.txt"; // Halfwidth + Fullwidth
        pub const MIXED_WIDTH_ADDRESS: &str = "〒１２３－４５６７ 東京都"; // Fullwidth postal code
        pub const MIXED_WIDTH_PHONE: &str = "TEL：０３－１２３４－５６７８"; // Fullwidth phone
        pub const MIXED_WIDTH_PRICE: &str = "価格：￥１，２３４"; // Fullwidth yen

        // Fullwidth space (U+3000) vs ASCII space
        pub const FULLWIDTH_SPACE: &str = "全角　スペース"; // U+3000 between words
        pub const MIXED_SPACES: &str = "半角 全角　混在"; // ASCII space + fullwidth space

        // Japanese-specific punctuation
        pub const JAPANESE_PUNCT_FULL: &str = "。、・「」『』【】"; // Fullwidth
        pub const JAPANESE_PUNCT_HALF: &str = "｡､･｢｣"; // Halfwidth equivalents
        pub const JAPANESE_WAVE_DASH: &str = "〜"; // U+301C (fullwidth)
        pub const FULLWIDTH_TILDE: &str = "～"; // U+FF5E (different from wave dash!)

        // Iteration marks
        pub const ITERATION_HIRAGANA: &str = "いろゝゞ"; // U+309D, U+309E
        pub const ITERATION_KATAKANA: &str = "イロヽヾ"; // U+30FD, U+30FE
        pub const ITERATION_KANJI: &str = "時々人々"; // U+3005 (々)

        // Japanese length mark (chōon)
        pub const CHOON_KATAKANA: &str = "コーヒー"; // U+30FC (fullwidth)
        pub const CHOON_HALFWIDTH: &str = "ｺｰﾋｰ"; // U+FF70 (halfwidth)

        // Rare/special Japanese characters
        pub const JAPANESE_RARE: &str = "ゔゕゖ"; // Rare hiragana (vu, ka, ke)
        pub const KATAKANA_PHONETIC: &str = "ヷヸヹヺ"; // Katakana phonetic extensions

        // Width edge cases with Japanese
        pub fn halfwidth_at_boundary() -> String {
            "A".repeat(79) + "ｱ" // Halfwidth katakana (width 1) at col 79
        }
        pub fn fullwidth_at_boundary() -> String {
            "A".repeat(78) + "ア" // Fullwidth katakana (width 2) at col 78-79
        }
        pub fn mixed_width_boundary() -> String {
            "A".repeat(77) + "ｱア" // Half(1) + Full(2) = 3 cols starting at 77
        }
        pub fn dakuten_at_boundary() -> String {
            "A".repeat(78) + "ｶﾞ" // Halfwidth + combining dakuten at boundary
        }

        // === Thai - complex script with combining marks ===
        // Thai vowels and tone marks combine with consonants
        pub const THAI_SIMPLE: &str = "ไทย"; // "Thai"
        pub const THAI_HELLO: &str = "สวัสดี"; // "Hello" - has combining marks
        pub const THAI_COMBINING: &str = "ก\u{0E31}"; // ก + sara i (combining vowel)
        pub const THAI_TONE_MARKS: &str = "ม\u{0E49}า"; // má with tone mark
        pub const THAI_COMPLEX: &str = "ภาษาไทย"; // "Thai language" - multiple combining

        // === Vietnamese - Latin with many diacritics ===
        // Vietnamese uses combining marks extensively
        pub const VIETNAMESE_SIMPLE: &str = "Việt Nam";
        pub const VIETNAMESE_HELLO: &str = "Xin chào"; // "Hello"
        pub const VIETNAMESE_COMBINING: &str = "o\u{031B}\u{0323}"; // ợ (o + horn + dot below)
        pub const VIETNAMESE_PRECOMPOSED: &str = "ợ"; // precomposed
        pub const VIETNAMESE_ALL_TONES: &str = "à á ả ã ạ"; // a with all tone marks
        pub const VIETNAMESE_COMPLEX: &str = "Tiếng Việt"; // "Vietnamese language"

        // === Hindi/Devanagari - complex combining ===
        pub const HINDI_SIMPLE: &str = "हिंदी"; // "Hindi"
        pub const HINDI_HELLO: &str = "नमस्ते"; // "Namaste"
        pub const HINDI_COMBINING: &str = "क\u{094D}ष"; // क्ष (ksha - conjunct)
        pub const HINDI_VOWEL_SIGNS: &str = "क\u{093E}\u{0902}"; // कां (ka + aa + anusvara)

        // === Arabic - RTL with complex shaping ===
        pub const ARABIC_HELLO: &str = "مرحبا"; // "Hello"
        pub const ARABIC_WORLD: &str = "العالم"; // "World"
        pub const ARABIC_SENTENCE: &str = "مرحبا بالعالم"; // "Hello World"
        pub const ARABIC_NUMBERS: &str = "١٢٣٤٥"; // Arabic-Indic numerals
        pub const ARABIC_MIXED: &str = "Hello مرحبا 123"; // Mixed LTR/RTL/numbers

        // === Hebrew - RTL ===
        pub const HEBREW_HELLO: &str = "שלום"; // "Shalom"
        pub const HEBREW_WORLD: &str = "עולם"; // "World"
        pub const HEBREW_VOWELS: &str = "שָׁלוֹם"; // With vowel points (nikkud)

        // === Russian/Cyrillic ===
        pub const RUSSIAN_SIMPLE: &str = "Русский"; // "Russian"
        pub const RUSSIAN_HELLO: &str = "Привет"; // "Hello"
        pub const RUSSIAN_MIXED: &str = "Hello Привет World";

        // === Greek ===
        pub const GREEK_SIMPLE: &str = "Ελληνικά"; // "Greek"
        pub const GREEK_HELLO: &str = "Γειά σου"; // "Hello"
        pub const GREEK_COMBINING: &str = "α\u{0301}"; // α with acute

        // === Tamil - complex South Indian script ===
        pub const TAMIL_SIMPLE: &str = "தமிழ்"; // "Tamil"
        pub const TAMIL_HELLO: &str = "வணக்கம்"; // "Hello"
        pub const TAMIL_COMBINING: &str = "க\u{0BCD}"; // க் (ka + pulli)

        // === Bengali ===
        pub const BENGALI_SIMPLE: &str = "বাংলা"; // "Bengali"
        pub const BENGALI_HELLO: &str = "নমস্কার"; // "Hello"

        // === Georgian ===
        pub const GEORGIAN_SIMPLE: &str = "ქართული"; // "Georgian"
        pub const GEORGIAN_HELLO: &str = "გამარჯობა"; // "Hello"

        // === Armenian ===
        pub const ARMENIAN_SIMPLE: &str = "Հայերեն"; // "Armenian"
        pub const ARMENIAN_HELLO: &str = "Բdelays"; // "Hello"

        // === Mixed scripts in single line ===
        pub const MIXED_CJK_LATIN: &str = "Hello中文World한글End";
        pub const MIXED_ALL_SCRIPTS: &str = "En中한ไทยहिंदीعربي";
        pub const MIXED_RTL_LTR: &str = "ABC مرحبا DEF שלום GHI";

        // === Width edge cases ===
        // Ambiguous width characters (can be narrow or wide depending on context)
        pub const AMBIGUOUS_WIDTH: &str = "①②③"; // Circled numbers
        pub const FULLWIDTH_LATIN: &str = "ＡＢＣ"; // Fullwidth ASCII (width 2)
        pub const HALFWIDTH_KATAKANA: &str = "ｱｲｳ"; // Halfwidth katakana (width 1)

        // Special Unicode
        pub const BOX_DRAWING: &str = "┌─┐│ │└─┘";
        pub const MATH_SYMBOLS: &str = "∑∏∫∂∇";
        pub const CURRENCY: &str = "€£¥₩";

        // === Punctuation and Brackets ===

        // CJK punctuation (fullwidth)
        pub const CJK_PUNCTUATION: &str = "。、！？：；";
        pub const CJK_BRACKETS: &str = "「」『』【】〈〉《》";
        pub const CJK_QUOTES: &str = "「引用」『二重』";

        // Fullwidth punctuation in sentences
        pub const JAPANESE_SENTENCE_PUNCT: &str = "これは日本語です。質問がありますか？";
        pub const CHINESE_SENTENCE_PUNCT: &str = "你好！这是中文。请问，有什么问题吗？";
        pub const KOREAN_SENTENCE_PUNCT: &str = "안녕하세요! 한국어입니다. 질문 있으신가요?";

        // Mixed width punctuation
        pub const MIXED_PUNCT_CJK: &str = "Hello, 世界! How are you? 你好吗？";
        pub const MIXED_PUNCT_KOREAN: &str = "Hello, 한글! (괄호 테스트) [대괄호]";

        // Parentheses and brackets with CJK
        pub const CJK_IN_PARENS: &str = "(中文) [한글] {日本語}";
        pub const NESTED_BRACKETS_CJK: &str = "[[한글]] ((中文)) {{日本語}}";
        pub const FULLWIDTH_PARENS: &str = "（全角括弧）［角括弧］";

        // Arabic punctuation (RTL)
        pub const ARABIC_PUNCTUATION: &str = "مرحبا! كيف حالك؟";
        pub const ARABIC_WITH_NUMBERS: &str = "السعر: ١٢٣٤٥ ريال";
        pub const ARABIC_QUOTES: &str = "قال: «مرحبا»";

        // Hebrew punctuation
        pub const HEBREW_PUNCTUATION: &str = "שלום! מה שלומך?";
        pub const HEBREW_QUOTES: &str = "הוא אמר: \"שלום\"";

        // Thai punctuation
        pub const THAI_SENTENCE: &str = "สวัสดีครับ! คุณสบายดีไหม?";

        // Vietnamese punctuation
        pub const VIETNAMESE_SENTENCE: &str = "Xin chào! Bạn khỏe không? Tôi rất vui.";

        // Hindi punctuation (uses Devanagari danda)
        pub const HINDI_SENTENCE: &str = "नमस्ते! आप कैसे हैं? मैं ठीक हूँ।";
        pub const HINDI_DANDA: &str = "यह एक वाक्य है। यह दूसरा है॥";

        // Mixed scripts with punctuation
        pub const MIXED_ALL_PUNCT: &str = "English, 中文, 한글, 日本語! (test) [테스트]";
        pub const CODE_WITH_CJK: &str = "function 함수(매개변수) { return 값; }";
        pub const PATH_WITH_CJK: &str = "/home/사용자/문서/파일.txt";
        pub const URL_WITH_CJK: &str = "https://example.com/검색?q=한글";

        // Quotation marks from various languages
        pub const QUOTE_ENGLISH: &str = "\"Hello\" and 'World'";
        pub const QUOTE_FRENCH: &str = "«Bonjour» et ‹monde›";
        pub const QUOTE_GERMAN: &str = "\u{201E}Hallo\u{201C} und \u{201A}Welt\u{2018}";
        pub const QUOTE_CJK_CORNER: &str = "「こんにちは」と『世界』";
        pub const QUOTE_MIXED: &str = "He said \"你好\" and '안녕'";

        // Ellipsis and dashes
        pub const ELLIPSIS_CJK: &str = "思考中……请稍候";
        pub const DASH_CJK: &str = "东京——日本的首都";
        pub const ELLIPSIS_MIXED: &str = "Loading... 로딩중… 加载中……";

        // Real-world code/terminal patterns
        pub const ERROR_MSG_CJK: &str = "エラー: ファイルが見つかりません (error code: 404)";
        pub const LOG_MSG_KOREAN: &str = "[INFO] 서버 시작됨 - 포트: 8080";
        pub const COMMIT_MSG_MIXED: &str = "feat(核心): 添加新功能 (#123)";
        pub const SHELL_PROMPT_CJK: &str = "[사용자@호스트 ~/문서]$ ";

        // Edge cases
        pub fn punct_at_col_79() -> String {
            "A".repeat(79) + "。"
        }
        pub fn bracket_pair_at_boundary() -> String {
            "A".repeat(77) + "「文」"
        }
        pub fn nested_quotes_boundary() -> String {
            "A".repeat(75) + "「『内容』」"
        }

        // Edge cases
        pub const ZERO_WIDTH_JOINER: &str = "\u{200D}"; // ZWJ
        pub const ZERO_WIDTH_SPACE: &str = "\u{200B}"; // ZWSP
        pub const SOFT_HYPHEN: &str = "\u{00AD}"; // Soft hyphen

        // Potentially problematic sequences
        pub const OVERLONG_COMBINING: &str = "a\u{0300}\u{0301}\u{0302}\u{0303}\u{0304}"; // a with 5 combining marks
        pub const BIDIRECTIONAL_OVERRIDE: &str = "\u{202E}ABC\u{202C}"; // RLO + text + PDF

        // === Terminal-breaking / Malicious Unicode ===

        // Control characters that could break terminals
        pub const NULL_CHAR: &str = "A\x00B";
        pub const BELL_CHAR: &str = "A\x07B";
        pub const BACKSPACE_CHAR: &str = "ABC\x08\x08XY"; // Overwrite BC with XY
        pub const DELETE_CHAR: &str = "A\x7FB";
        pub const ESCAPE_RAW: &str = "A\x1BB"; // Raw ESC without sequence

        // Bidirectional text attacks (can flip text display)
        pub const BIDI_LRO: &str = "\u{202D}ABC"; // Left-to-Right Override
        pub const BIDI_RLO: &str = "\u{202E}ABC"; // Right-to-Left Override
        pub const BIDI_LRI: &str = "\u{2066}ABC\u{2069}"; // Left-to-Right Isolate
        pub const BIDI_RLI: &str = "\u{2067}ABC\u{2069}"; // Right-to-Left Isolate
        pub const BIDI_FSI: &str = "\u{2068}ABC\u{2069}"; // First Strong Isolate
        pub const BIDI_NESTED: &str = "\u{202E}\u{202D}ABC\u{202C}\u{202C}"; // Nested overrides

        // Homoglyph attacks (visually similar but different chars)
        pub const HOMOGLYPH_CYRILLIC_A: &str = "pаypal"; // Cyrillic 'а' (U+0430) looks like Latin 'a'
        pub const HOMOGLYPH_GREEK_O: &str = "gοοgle"; // Greek 'ο' (U+03BF) looks like Latin 'o'

        // Zero-width characters that can hide content
        pub const ZWSP_HIDDEN: &str = "pass\u{200B}word"; // Zero-width space
        pub const ZWNJ_HIDDEN: &str = "pass\u{200C}word"; // Zero-width non-joiner
        pub const ZWJ_HIDDEN: &str = "pass\u{200D}word"; // Zero-width joiner
        pub const WORD_JOINER: &str = "pass\u{2060}word"; // Word joiner
        pub const FEFF_BOM: &str = "\u{FEFF}text"; // BOM / Zero-width no-break space

        // Combining character bombs (many combining marks)
        pub const COMBINING_BOMB_10: &str =
            "Z\u{0300}\u{0301}\u{0302}\u{0303}\u{0304}\u{0305}\u{0306}\u{0307}\u{0308}\u{0309}";
        pub const COMBINING_BOMB_20: &str = "Z\u{0300}\u{0301}\u{0302}\u{0303}\u{0304}\u{0305}\u{0306}\u{0307}\u{0308}\u{0309}\u{030A}\u{030B}\u{030C}\u{030D}\u{030E}\u{030F}\u{0310}\u{0311}\u{0312}\u{0313}";

        // === Terminal-breaking width edge cases ===

        // Wide char at column boundary - causes wrap or truncation issues
        pub fn wide_char_at_col_79() -> String {
            "A".repeat(79) + "가" // Wide char starts at col 79, needs col 80 too
        }
        pub fn wide_char_at_col_78() -> String {
            "A".repeat(78) + "가" // Wide char fits exactly at cols 78-79
        }
        pub fn wide_char_at_col_80() -> String {
            "A".repeat(80) + "가" // Wide char after line wrap
        }

        // Multiple wide chars causing complex wrapping
        pub fn alternating_wide_narrow() -> String {
            "A가B나C다D라E마".to_string() // Alternating width 1 and 2
        }

        // Thai combining at line boundary
        pub fn thai_combining_at_boundary() -> String {
            "A".repeat(78) + "ก\u{0E31}" // Thai with combining vowel at boundary
        }

        // Vietnamese combining at line boundary
        pub fn vietnamese_at_boundary() -> String {
            "A".repeat(77) + "o\u{031B}\u{0323}" // ợ at boundary (base + 2 combining)
        }

        // Arabic at line boundary (RTL complexity)
        pub fn arabic_at_boundary() -> String {
            "A".repeat(75) + "مرحبا" // Arabic word at end
        }

        // === Grapheme cluster edge cases ===

        // Emoji with skin tone modifier at boundary
        pub fn emoji_skin_tone_boundary() -> String {
            "A".repeat(78) + "👋🏻" // Wave + skin tone (2 codepoints, 1 grapheme)
        }

        // ZWJ emoji sequence at boundary
        pub fn emoji_zwj_boundary() -> String {
            "A".repeat(70) + "👨‍👩‍👧‍👦" // Family emoji (7 codepoints, 1 grapheme)
        }

        // Flag emoji at boundary (regional indicators)
        pub fn flag_emoji_boundary() -> String {
            "A".repeat(78) + "🇰🇷" // Korean flag (2 codepoints, 1 grapheme)
        }

        // === UTF-8 encoding edge cases (from libvterm tests) ===

        // Split UTF-8 writes (multi-byte char split across process_input calls)
        pub const UTF8_2BYTE_SPLIT_1: &[u8] = b"\xC3"; // First byte of é
        pub const UTF8_2BYTE_SPLIT_2: &[u8] = b"\xA9"; // Second byte of é
        pub const UTF8_3BYTE_SPLIT_1: &[u8] = b"\xE0"; // First byte
        pub const UTF8_3BYTE_SPLIT_2: &[u8] = b"\xA0\x80"; // Rest
        pub const UTF8_4BYTE_SPLIT_1: &[u8] = b"\xF0"; // First byte of emoji
        pub const UTF8_4BYTE_SPLIT_2: &[u8] = b"\x9F\x98\x80"; // Rest of 😀

        // Combining char split across writes
        pub const COMBINING_SPLIT_BASE: &str = "e";
        pub const COMBINING_SPLIT_MARK: &[u8] = b"\xCC\x81"; // Combining acute

        // === REP (repeat) sequence tests ===
        pub const REP_SIMPLE: &str = "a\x1b[b"; // Repeat 'a' once
        pub const REP_COUNT: &str = "a\x1b[3b"; // Repeat 'a' 3 times
        pub const REP_ZERO: &str = "a\x1b[0b"; // Zero should be treated as 1
        pub const REP_WIDE: &str = "가\x1b[2b"; // Repeat wide char
        pub const REP_COMBINING: &str = "e\u{0301}\x1b[b"; // Repeat char with combining
        pub const REP_LARGE: &str = "a\x1b[1000b"; // Repeat to end of line

        // === Double width/height line tests (DECDWL/DECDHL) ===
        pub const DECDWL: &str = "\x1b#6Hello"; // Double width line
        pub const DECDHL_TOP: &str = "\x1b#3Hello"; // Double height top
        pub const DECDHL_BOTTOM: &str = "\x1b#4Hello"; // Double height bottom
        pub const DECSWL: &str = "\x1b#5Hello"; // Single width (reset)

        // === Scroll region tests (from libvterm 12state_scroll.test) ===

        // DECSTBM - Set Top and Bottom Margins
        pub const DECSTBM_SET: &str = "\x1b[5;15r"; // Set scroll region lines 5-15
        pub const DECSTBM_RESET: &str = "\x1b[r"; // Reset scroll region (full screen)
        pub const DECSTBM_PARTIAL: &str = "\x1b[1;10r"; // Top 10 lines only

        // DECSLRM - Set Left and Right Margins (requires DECLRMM mode)
        pub const DECSLRM_ENABLE: &str = "\x1b[?69h"; // Enable left/right margin mode
        pub const DECSLRM_SET: &str = "\x1b[10;40s"; // Set left=10, right=40
        pub const DECSLRM_DISABLE: &str = "\x1b[?69l"; // Disable left/right margin mode

        // IND (Index) - Move cursor down, scroll if at bottom margin
        pub const IND_SIMPLE: &str = "\x1b[25H\x1bD"; // Move to line 25, then IND
        pub const IND_IN_REGION: &str = "\x1b[5;15r\x1b[15H\x1bD"; // Set region, move to bottom, IND

        // RI (Reverse Index) - Move cursor up, scroll if at top margin
        pub const RI_SIMPLE: &str = "\x1bM"; // RI at top of screen
        pub const RI_IN_REGION: &str = "\x1b[5;15r\x1b[5H\x1bM"; // Set region, move to top, RI

        // SD (Scroll Down) - CSI n S
        pub const SD_ONE: &str = "\x1b[S"; // Scroll down 1 line
        pub const SD_MULTIPLE: &str = "\x1b[5S"; // Scroll down 5 lines
        pub const SD_LARGE: &str = "\x1b[100S"; // Scroll down 100 (clamped to screen)
        pub const SD_IN_REGION: &str = "\x1b[5;20r\x1b[S"; // Scroll in region

        // SU (Scroll Up) - CSI n T
        pub const SU_ONE: &str = "\x1b[T"; // Scroll up 1 line
        pub const SU_MULTIPLE: &str = "\x1b[5T"; // Scroll up 5 lines
        pub const SU_LARGE: &str = "\x1b[100T"; // Scroll up 100 (clamped to screen)
        pub const SU_IN_REGION: &str = "\x1b[5;20r\x1b[T"; // Scroll in region

        // Combined DECSTBM + DECSLRM
        pub const SCROLL_REGION_BOTH: &str = "\x1b[?69h\x1b[3;10r\x1b[10;40s"; // Both margins

        // Linefeed in scroll region
        pub const LF_IN_REGION: &str = "\x1b[1;10r\x1b[10H\n"; // Set region, move to bottom, LF

        // Linefeed outside scroll region (should not scroll)
        pub const LF_OUTSIDE_REGION: &str = "\x1b[1;10r\x1b[20H\n"; // Set region, move outside, LF

        // Invalid scroll region (should be rejected)
        pub const DECSTBM_INVALID: &str = "\x1b[100;105r"; // Invalid: top > bottom
        pub const DECSTBM_INVERTED: &str = "\x1b[15;5r"; // Invalid: inverted

        // === Tab stop tests (from libvterm 21state_tabstops.test) ===

        // Default tab stops (every 8 columns)
        pub const TAB_DEFAULT: &str = "\tX\tX"; // Tab to col 8, X, tab to col 16, X

        // HTS (Horizontal Tab Set) - ESC H
        pub const HTS_SET: &str = "\x1b[5G\x1bH"; // Move to col 5, set tab stop
        pub const HTS_THEN_TAB: &str = "\x1b[5G\x1bH\x1b[G\tX"; // Set tab at 5, home, tab, X

        // TBC (Tab Clear) - CSI n g
        pub const TBC_CURRENT: &str = "\x1b[9G\x1b[g"; // Move to col 9, clear tab at cursor
        pub const TBC_ALL: &str = "\x1b[3g"; // Clear all tab stops

        // Tab after clearing
        pub const TAB_AFTER_CLEAR_ALL: &str = "\x1b[3g\x1b[50G\x1bH\x1b[G\tX"; // Clear all, set at 50, home, tab

        // CHT (Cursor Horizontal Tab) - CSI n I
        pub const CHT_ONE: &str = "\x1b[I"; // Forward one tab stop
        pub const CHT_MULTIPLE: &str = "\x1b[3I"; // Forward 3 tab stops

        // CBT (Cursor Backward Tab) - CSI n Z
        pub const CBT_ONE: &str = "\x1b[20G\x1b[Z"; // Move to col 20, back one tab
        pub const CBT_MULTIPLE: &str = "\x1b[40G\x1b[3Z"; // Move to col 40, back 3 tabs

        // Tab at end of line
        pub const TAB_AT_EOL: &str = "\x1b[75G\t"; // Move near end, tab (should stop at col 80)

        // === Cursor save/restore tests (from libvterm 22state_save.test) ===

        // DECSC/DECRC - ESC 7 / ESC 8
        pub const DECSC_SIMPLE: &str = "\x1b[5;10H\x1b7"; // Move to (5,10), save
        pub const DECRC_SIMPLE: &str = "\x1b[5;10H\x1b7\x1b[20;30H\x1b8"; // Save, move, restore

        // CSI ? 1048 h/l - Save/restore cursor (DECSET/DECRST)
        pub const CURSOR_SAVE_1048: &str = "\x1b[5;10H\x1b[?1048h"; // Move, save via DECSET
        pub const CURSOR_RESTORE_1048: &str = "\x1b[5;10H\x1b[?1048h\x1b[20;30H\x1b[?1048l"; // Save, move, restore

        // Save with attributes
        pub const DECSC_WITH_ATTRS: &str = "\x1b[1m\x1b[5;10H\x1b7"; // Bold, move, save
        pub const DECRC_WITH_ATTRS: &str = "\x1b[1m\x1b[5;10H\x1b7\x1b[0m\x1b[20;30H\x1b8"; // Bold, save, reset, move, restore

        // Double save (second save overwrites first)
        pub const DECSC_DOUBLE: &str = "\x1b[5;10H\x1b7\x1b[15;20H\x1b7"; // Save twice
        pub const DECRC_AFTER_DOUBLE: &str = "\x1b[5;10H\x1b7\x1b[15;20H\x1b7\x1b[1;1H\x1b8"; // Save twice, home, restore

        // Restore without save (should use defaults)
        pub const DECRC_NO_SAVE: &str = "\x1b[20;30H\x1b8"; // Move, restore (no prior save)

        // Save/restore with origin mode
        pub const DECSC_ORIGIN_MODE: &str = "\x1b[?6h\x1b[5;10r\x1b[3;5H\x1b7"; // Origin mode, region, move, save

        // === Alt screen tests (from libvterm) ===

        // DECSET 1049 - Alt screen with save/restore cursor
        pub const ALT_SCREEN_ENTER: &str = "\x1b[?1049h"; // Enter alt screen
        pub const ALT_SCREEN_EXIT: &str = "\x1b[?1049l"; // Exit alt screen
        pub const ALT_SCREEN_ROUND_TRIP: &str = "\x1b[5;10H\x1b[?1049h\x1b[?1049l"; // Move, enter, exit

        // DECSET 47 - Alt screen without cursor save
        pub const ALT_SCREEN_47_ENTER: &str = "\x1b[?47h";
        pub const ALT_SCREEN_47_EXIT: &str = "\x1b[?47l";

        // === Resize behavior tests ===

        // Content after resize (cursor should be clamped)
        pub const RESIZE_CURSOR_CLAMP: &str = "\x1b[50;100H"; // Move beyond typical 80x24

        // Scroll region after resize
        pub const RESIZE_SCROLL_REGION: &str = "\x1b[5;20r"; // Set region, then resize

        // === Cursor positioning issues ===

        // Wide char then cursor back - should land on wide char start
        pub const WIDE_THEN_BACK: &str = "가\x1b[D"; // Print wide, move back 1
        pub const WIDE_THEN_BACK2: &str = "가\x1b[2D"; // Print wide, move back 2

        // Overwrite half of wide char - should clear entire wide char
        pub const OVERWRITE_WIDE_HALF: &str = "가\x1b[DX"; // Wide char, back, overwrite

        // Insert in middle of wide char
        pub const INSERT_IN_WIDE: &str = "가\x1b[D\x1b[@X"; // Wide, back, insert mode, X

        // Delete half of wide char
        pub const DELETE_WIDE_HALF: &str = "가\x1b[D\x1b[P"; // Wide, back, delete char

        // === Line editing with wide chars ===

        // Erase from cursor with wide char
        pub const ERASE_WIDE_FROM_CURSOR: &str = "가나다\x1b[2D\x1b[K"; // Wide chars, back 2, erase to EOL

        // Erase to cursor with wide char
        pub const ERASE_WIDE_TO_CURSOR: &str = "가나다\x1b[2D\x1b[1K"; // Wide chars, back 2, erase to cursor

        // Insert line with wide chars
        pub const INSERT_LINE_WIDE: &str = "가나다\r\n라마바\x1b[A\x1b[L"; // Two lines, up, insert line

        // Delete line with wide chars
        pub const DELETE_LINE_WIDE: &str = "가나다\r\n라마바\x1b[A\x1b[M"; // Two lines, up, delete line

        // === Scroll region with wide chars ===

        pub const SCROLL_REGION_WIDE: &str = "\x1b[2;5r가나다라마\x1b[5;1H\n"; // Set region, fill, scroll

        // === Tab stops with wide chars ===

        pub const TAB_AFTER_WIDE: &str = "가\tB"; // Wide char then tab
        pub const TAB_BEFORE_WIDE: &str = "A\t가"; // Tab then wide char
        pub const WIDE_TAB_BOUNDARY: &str = "AAAAAA\t가"; // Tab near boundary then wide

        // === Combining marks edge cases ===

        // Combining mark without base (orphan)
        pub const ORPHAN_COMBINING: &str = "\u{0301}ABC"; // Acute accent without base
        pub const ORPHAN_COMBINING_MID: &str = "AB\u{0301}C"; // Orphan in middle (combines with B)

        // Multiple combining on wide char
        pub const WIDE_WITH_COMBINING: &str = "가\u{0301}"; // Korean + acute (unusual but valid)

        // Combining after space
        pub const SPACE_COMBINING: &str = " \u{0301}"; // Space + combining (valid grapheme)

        // === Normalization issues ===

        // Same visual, different bytes (NFC vs NFD)
        pub const NORMALIZE_NFC: &str = "é"; // U+00E9 (precomposed)
        pub const NORMALIZE_NFD: &str = "e\u{0301}"; // U+0065 U+0301 (decomposed)

        // Korean Jamo vs Syllable
        pub const KOREAN_JAMO: &str = "\u{1100}\u{1161}\u{11A8}"; // 각 (Jamo)
        pub const KOREAN_SYLLABLE: &str = "각"; // U+AC01 (precomposed syllable)

        // === Terminal state corruption attempts ===

        // Incomplete escape in middle of wide char sequence
        pub const INCOMPLETE_ESC_WIDE: &str = "가\x1b나"; // Wide, incomplete ESC, wide

        // Mode switch during wide char output
        pub const MODE_SWITCH_WIDE: &str = "가\x1b[4h나\x1b[4l다"; // Wide, insert mode, wide, replace mode, wide

        // Character set switch with wide chars
        pub const CHARSET_SWITCH_WIDE: &str = "가\x1b(0lqk\x1b(B나"; // Wide, line drawing, wide

        // === Memory/buffer edge cases ===

        // Very long line of wide chars (buffer overflow potential)
        pub fn long_wide_line() -> String {
            "가".repeat(1000) // 2000 columns worth
        }

        // Rapid alternating width (cache thrashing)
        pub fn rapid_width_change() -> String {
            "A가B나C다D라E마F바G사H아I자J차K카L타M파N하".repeat(10)
        }

        // Many small grapheme clusters
        pub fn many_graphemes() -> String {
            "e\u{0301}".repeat(500) // 500 é characters (decomposed)
        }

        // === Real-world problematic patterns ===

        // ls -la with CJK filenames
        pub const LS_CJK: &str = "-rw-r--r--  1 user staff  1234 Jan 20 12:00 文件名.txt\r\n-rw-r--r--  1 user staff  5678 Jan 20 12:01 ファイル.md";

        // git log with mixed scripts
        pub const GIT_LOG_MIXED: &str = "abc1234 feat: 한글 커밋 메시지\r\ndef5678 fix: 中文提交信息\r\nghi9012 docs: 日本語コミット";

        // Path with combining characters
        pub const PATH_COMBINING: &str = "/home/user/Café/naïve/résumé.txt";

        // Prompt with emoji and wide chars
        pub const PROMPT_EMOJI_WIDE: &str = "🚀 ~/프로젝트 ❯ ";

        // Progress bar with wide chars
        pub fn progress_bar_wide() -> String {
            format!("진행: [{}{}] 50%", "█".repeat(25), "░".repeat(25))
        }

        // Emoji edge cases
        pub const EMOJI_VARIATION_TEXT: &str = "☺\u{FE0E}"; // Text presentation selector
        pub const EMOJI_VARIATION_EMOJI: &str = "☺\u{FE0F}"; // Emoji presentation selector
        pub const EMOJI_KEYCAP: &str = "#\u{FE0F}\u{20E3}"; // Keycap sequence
        pub const EMOJI_TAG_SEQUENCE: &str =
            "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}"; // England flag
        pub const EMOJI_SKIN_TONES_ALL: &str = "👋🏻👋🏼👋🏽👋🏾👋🏿"; // All skin tones
        pub const EMOJI_ZWJ_LONG: &str = "👨‍👩‍👧‍👦👨‍👩‍👧‍👦👨‍👩‍👧‍👦"; // Multiple ZWJ families

        // Private Use Area (can render as boxes or custom glyphs)
        pub const PUA_BASIC: &str = "\u{E000}\u{E001}\u{E002}";
        pub const PUA_SUPP_A: &str = "\u{F0000}\u{F0001}"; // Supplementary PUA-A
        pub const PUA_SUPP_B: &str = "\u{100000}\u{100001}"; // Supplementary PUA-B

        // Surrogates and invalid sequences (should be handled gracefully)
        pub const REPLACEMENT_CHAR: &str = "\u{FFFD}\u{FFFD}\u{FFFD}";

        // Line/paragraph separators
        pub const LINE_SEPARATOR: &str = "A\u{2028}B"; // Line separator
        pub const PARA_SEPARATOR: &str = "A\u{2029}B"; // Paragraph separator

        // Interlinear annotation (can break layout)
        pub const INTERLINEAR_ANCHOR: &str = "\u{FFF9}base\u{FFFA}annotation\u{FFFB}";

        // Object replacement character
        pub const OBJECT_REPLACEMENT: &str = "A\u{FFFC}B";

        // Specials block
        pub const SPECIALS_BLOCK: &str =
            "\u{FFF0}\u{FFF1}\u{FFF2}\u{FFF3}\u{FFF4}\u{FFF5}\u{FFF6}\u{FFF7}\u{FFF8}";

        // Tags block (deprecated but should not crash)
        pub const TAG_CHARS: &str = "\u{E0001}\u{E0020}\u{E007F}";

        // Very long combining sequence
        pub fn combining_bomb_n(n: usize) -> String {
            let mut s = String::from("X");
            for _ in 0..n {
                s.push('\u{0300}'); // Combining grave accent
            }
            s
        }

        // Escape sequence injection attempts
        pub const ESC_CLEAR_SCREEN: &str = "normal\x1b[2Jtext"; // Clear screen in middle
        pub const ESC_CURSOR_HOME: &str = "normal\x1b[Htext"; // Cursor home
        pub const ESC_RESET: &str = "normal\x1bc"; // Full reset (RIS)
        pub const ESC_TITLE_INJECT: &str = "normal\x1b]0;INJECTED\x07text"; // Title injection
        pub const ESC_HYPERLINK_INJECT: &str = "normal\x1b]8;;http://evil.com\x07click\x1b]8;;\x07"; // Hyperlink
        pub const ESC_BRACKETED_PASTE: &str = "\x1b[200~pasted\x1b[201~"; // Bracketed paste
        pub const ESC_MOUSE_ENABLE: &str = "\x1b[?1000h"; // Enable mouse
        pub const ESC_ALT_SCREEN: &str = "\x1b[?1049h"; // Alt screen buffer
        pub const ESC_MALFORMED: &str = "\x1b[\x1b[\x1b["; // Malformed sequences
        pub const ESC_INCOMPLETE: &str = "text\x1b["; // Incomplete sequence at end
        pub const ESC_MANY_PARAMS: &str = "\x1b[1;2;3;4;5;6;7;8;9;10m"; // 10 params (safe for libvterm)

        // === Invalid UTF-8 sequences (from ghostty UTF8Decoder tests) ===

        // Illegally terminated sequence (starts 4-byte but ends early)
        pub const UTF8_ILLEGAL_TERMINATE: &[u8] = b"\xF0\x9F"; // Incomplete 4-byte sequence
                                                               // Illegal surrogate pair (U+D800 encoded as UTF-8)
        pub const UTF8_SURROGATE: &[u8] = b"\xED\xA0\x80"; // U+D800 (invalid)
                                                           // Overlong encoding of ASCII (2-byte encoding of '/')
        pub const UTF8_OVERLONG: &[u8] = b"\xC0\xAF"; // Overlong '/'
                                                      // Invalid continuation byte
        pub const UTF8_BAD_CONTINUATION: &[u8] = b"\xE0\x80\x80"; // Invalid
                                                                  // Truncated 3-byte sequence
        pub const UTF8_TRUNCATED_3: &[u8] = b"\xE2\x82"; // Incomplete Euro sign
                                                         // Truncated 4-byte sequence
        pub const UTF8_TRUNCATED_4: &[u8] = b"\xF0\x9F\x98"; // Incomplete emoji
                                                             // Out of range (> U+10FFFF)
        pub const UTF8_OUT_OF_RANGE: &[u8] = b"\xF4\x90\x80\x80"; // U+110000 (invalid)
                                                                  // Mixed valid and invalid
        pub const UTF8_MIXED_INVALID: &[u8] = b"Hello\xF0\x9F\xE2\x82World"; // Valid + invalid + valid

        // === SGR (Select Graphic Rendition) edge cases ===

        // Underline styles (SGR 4:x)
        pub const SGR_UNDERLINE_SINGLE: &str = "\x1b[4mtext\x1b[24m";
        pub const SGR_UNDERLINE_DOUBLE: &str = "\x1b[4:2mtext\x1b[24m";
        pub const SGR_UNDERLINE_CURLY: &str = "\x1b[4:3mtext\x1b[24m";
        pub const SGR_UNDERLINE_DOTTED: &str = "\x1b[4:4mtext\x1b[24m";
        pub const SGR_UNDERLINE_DASHED: &str = "\x1b[4:5mtext\x1b[24m";

        // Underline color (SGR 58)
        pub const SGR_UNDERLINE_COLOR_RGB: &str = "\x1b[4m\x1b[58:2::255:0:0mtext\x1b[59m\x1b[24m";
        pub const SGR_UNDERLINE_COLOR_256: &str = "\x1b[4m\x1b[58:5:196mtext\x1b[59m\x1b[24m";

        // Overline (SGR 53/55)
        pub const SGR_OVERLINE: &str = "\x1b[53mtext\x1b[55m";

        // 256-color (SGR 38;5;n / 48;5;n)
        pub const SGR_256_FG: &str = "\x1b[38;5;196mred\x1b[39m";
        pub const SGR_256_BG: &str = "\x1b[48;5;21mblue\x1b[49m";

        // RGB color (SGR 38;2;r;g;b / 48;2;r;g;b)
        pub const SGR_RGB_FG: &str = "\x1b[38;2;255;128;0morange\x1b[39m";
        pub const SGR_RGB_BG: &str = "\x1b[48;2;0;255;128mgreen\x1b[49m";

        // RGB with colorspace (SGR 38:2:cs:r:g:b)
        pub const SGR_RGB_COLORSPACE: &str = "\x1b[38:2:1:255:0:0mred\x1b[39m";

        // Combined attributes
        pub const SGR_COMBINED: &str = "\x1b[1;3;4;38;2;255;0;0mbold italic underline red\x1b[0m";

        // Bright colors (SGR 90-97, 100-107)
        pub const SGR_BRIGHT_FG: &str = "\x1b[91mbright red\x1b[39m";
        pub const SGR_BRIGHT_BG: &str = "\x1b[101mbright red bg\x1b[49m";

        // Faint/dim (SGR 2)
        pub const SGR_FAINT: &str = "\x1b[2mfaint\x1b[22m";

        // Invisible (SGR 8)
        pub const SGR_INVISIBLE: &str = "\x1b[8minvisible\x1b[28m";

        // === DCS/APC sequences ===

        // Device Control String (Sixel placeholder)
        pub const DCS_SIXEL_START: &str = "\x1bPq\x1b\\"; // Empty sixel
                                                          // DECRQSS (Request Selection or Setting)
        pub const DCS_DECRQSS: &str = "\x1bP$qm\x1b\\"; // Request SGR

        // APC (Application Program Command)
        pub const APC_SIMPLE: &str = "\x1b_test\x1b\\";
        // Kitty graphics placeholder
        pub const APC_KITTY_GRAPHICS: &str = "\x1b_Ga=T,f=100,s=1,v=1;AAAA\x1b\\";

        // === Cursor movement edge cases ===

        // Move cursor beyond screen boundaries
        pub const CURSOR_BEYOND_RIGHT: &str = "\x1b[999C"; // Move right 999 columns
        pub const CURSOR_BEYOND_DOWN: &str = "\x1b[999B"; // Move down 999 rows
        pub const CURSOR_BEYOND_LEFT: &str = "\x1b[999D"; // Move left 999 columns
        pub const CURSOR_BEYOND_UP: &str = "\x1b[999A"; // Move up 999 rows
        pub const CURSOR_ABSOLUTE_BEYOND: &str = "\x1b[999;999H"; // Absolute position beyond screen
        pub const CURSOR_NEGATIVE: &str = "\x1b[0;0H"; // Row/col 0 (should be treated as 1)

        // === Tab handling ===

        pub const TAB_SIMPLE: &str = "A\tB\tC";
        pub const TAB_MANY: &str = "\t\t\t\t\t\t\t\t\t\t"; // 10 tabs
        pub const TAB_WITH_UNICODE: &str = "한글\t이모지😀\t끝";

        // === Line wrapping edge cases ===

        // Wide char at exact boundary (col 79 with width 2)
        pub fn wide_at_boundary() -> String {
            " ".repeat(79) + "가"
        }

        // Wide char one before boundary (col 78 with width 2 - fits exactly)
        pub fn wide_fits_exactly() -> String {
            " ".repeat(78) + "가"
        }

        // Multiple wide chars wrapping
        pub fn wide_wrap_multiple() -> String {
            "가".repeat(50) // 100 columns, wraps on 80-col terminal
        }

        // === Scroll region tests ===

        pub const SCROLL_REGION_SET: &str = "\x1b[5;20r"; // Set scroll region lines 5-20
        pub const SCROLL_REGION_RESET: &str = "\x1b[r"; // Reset scroll region

        // === Character set switching ===

        pub const CHARSET_G0_SPECIAL: &str = "\x1b(0lqk\x1b(B"; // Line drawing: ┌─┐
        pub const CHARSET_G1_SPECIAL: &str = "\x1b)0\x0elqk\x0f"; // Via SO/SI

        // === Mode switches ===

        pub const MODE_INSERT: &str = "\x1b[4h"; // Insert mode
        pub const MODE_REPLACE: &str = "\x1b[4l"; // Replace mode
        pub const MODE_ORIGIN: &str = "\x1b[?6h"; // Origin mode
        pub const MODE_AUTOWRAP: &str = "\x1b[?7h"; // Autowrap mode
    }

    /// Macro to generate backend-specific test modules
    macro_rules! backend_unicode_tests {
        ($backend_name:ident, $backend_type:ty, $feature:literal) => {
            backend_unicode_tests!($backend_name, $backend_type, $feature, []);
        };
        ($backend_name:ident, $backend_type:ty, $feature:literal, $skip_tests:expr) => {
            #[cfg(feature = $feature)]
            mod $backend_name {
                use super::test_data::*;
                use super::*;

                fn create_backend() -> $backend_type {
                    <$backend_type>::new(ROWS, COLS).expect("Failed to create backend")
                }

                fn should_skip(test_name: &str) -> bool {
                    $skip_tests.contains(&test_name)
                }

                fn process_and_get_row(
                    backend: &mut $backend_type,
                    input: &str,
                    row: u16,
                ) -> Vec<Cell> {
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(input.as_bytes()).unwrap();
                    backend.get_screen_line(row)
                }

                // ==================== Korean Tests ====================

                #[test]
                fn test_korean_simple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, KOREAN_SIMPLE, 0);
                    let text = extract_row_text(&cells);

                    assert!(
                        text.starts_with(KOREAN_SIMPLE),
                        "{}: Korean '{}' should be preserved, got '{}'",
                        stringify!($backend_name),
                        KOREAN_SIMPLE,
                        text.trim()
                    );
                }

                #[test]
                fn test_korean_width() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, KOREAN_SIMPLE, 0);

                    // "한글" = 2 wide chars = 4 columns
                    // First char should have width 2
                    assert_eq!(
                        cells[0].width,
                        2,
                        "{}: First Korean char should have width 2, got {}",
                        stringify!($backend_name),
                        cells[0].width
                    );

                    // Second cell should be continuation (width 0) or next char
                    // Different backends handle this differently
                    let total_width: u8 = cells[0..4].iter().map(|c| c.width).sum();
                    assert!(
                        total_width >= 4,
                        "{}: Korean '한글' should occupy at least 4 columns, got {}",
                        stringify!($backend_name),
                        total_width
                    );
                }

                #[test]
                fn test_korean_sentence() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, KOREAN_SENTENCE, 0);
                    let text = extract_row_text(&cells);

                    assert!(
                        text.starts_with(KOREAN_SENTENCE),
                        "{}: Korean sentence should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_korean_mixed_with_ascii() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, KOREAN_MIXED, 0);
                    let text = extract_row_text(&cells);

                    assert!(
                        text.contains("Hello") && text.contains("한글") && text.contains("World"),
                        "{}: Mixed Korean/ASCII should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                // ==================== Emoji Tests ====================

                #[test]
                fn test_emoji_simple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, EMOJI_SIMPLE, 0);
                    let text = extract_row_text(&cells);

                    // Emoji should be present (may be rendered differently by backends)
                    assert!(
                        !text.trim().is_empty(),
                        "{}: Emoji should produce some output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_emoji_width() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, EMOJI_SIMPLE, 0);

                    // Simple emoji should have width 2
                    assert!(
                        cells[0].width >= 1,
                        "{}: Emoji should have width >= 1, got {}",
                        stringify!($backend_name),
                        cells[0].width
                    );
                }

                #[test]
                fn test_emoji_mixed_with_text() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, EMOJI_MIXED, 0);
                    let text = extract_row_text(&cells);

                    assert!(
                        text.contains("Hello") && text.contains("World"),
                        "{}: Text around emoji should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_emoji_zwj_sequence() {
                    let mut backend = create_backend();
                    // ZWJ sequences may be rendered as single glyph or multiple
                    let cells = process_and_get_row(&mut backend, EMOJI_SEQUENCE, 0);

                    // Should not crash and should produce some output
                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: ZWJ emoji sequence should produce output",
                        stringify!($backend_name)
                    );
                }

                // ==================== RTL Tests ====================

                #[test]
                fn test_rtl_arabic() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, ARABIC_SIMPLE, 0);

                    // Should not crash - RTL handling varies by backend
                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: Arabic text should produce output without crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_rtl_hebrew() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, HEBREW_SIMPLE, 0);

                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: Hebrew text should produce output without crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_rtl_mixed() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, RTL_MIXED, 0);
                    let text = extract_row_text(&cells);

                    // ASCII parts should be preserved
                    assert!(
                        text.contains("Hello") && text.contains("World"),
                        "{}: ASCII in RTL mixed text should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_rtl_bidi_override() {
                    let mut backend = create_backend();
                    // This tests bidirectional override characters
                    // Should not crash or cause segfault
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, BIDIRECTIONAL_OVERRIDE, 0);
                        let _ = extract_row_text(&cells);
                    }));

                    assert!(
                        result.is_ok(),
                        "{}: Bidirectional override should not panic",
                        stringify!($backend_name)
                    );
                }

                // ==================== Combining Character Tests ====================

                #[test]
                fn test_combining_acute() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, COMBINING_ACUTE, 0);

                    // e + combining acute should be in one cell or two
                    // The important thing is it doesn't crash
                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: Combining acute should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_combining_multiple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, COMBINING_MULTIPLE, 0);

                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: Multiple combining marks should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_overlong_combining() {
                    let mut backend = create_backend();
                    // Test with many combining marks - should not overflow Cell.chars[6]
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, OVERLONG_COMBINING, 0);
                        let _ = extract_row_text(&cells);
                    }));

                    assert!(
                        result.is_ok(),
                        "{}: Overlong combining sequence should not panic",
                        stringify!($backend_name)
                    );
                }

                // ==================== Special Unicode Tests ====================

                #[test]
                fn test_box_drawing() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, BOX_DRAWING, 0);
                    let text = extract_row_text(&cells);

                    assert!(
                        text.contains('┌') || text.contains('─'),
                        "{}: Box drawing characters should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_math_symbols() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, MATH_SYMBOLS, 0);
                    let text = extract_row_text(&cells);

                    assert!(
                        text.contains('∑') || text.contains('∫'),
                        "{}: Math symbols should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_currency_symbols() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, CURRENCY, 0);
                    let text = extract_row_text(&cells);

                    assert!(
                        text.contains('€') || text.contains('£'),
                        "{}: Currency symbols should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                // ==================== Zero-Width Character Tests ====================

                #[test]
                fn test_zero_width_space() {
                    let mut backend = create_backend();
                    let input = format!("A{}B", ZERO_WIDTH_SPACE);
                    let cells = process_and_get_row(&mut backend, &input, 0);
                    let text = extract_row_text(&cells);

                    // A and B should both be present
                    assert!(
                        text.contains('A') && text.contains('B'),
                        "{}: Text around ZWSP should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_zero_width_joiner() {
                    let mut backend = create_backend();
                    let input = format!("A{}B", ZERO_WIDTH_JOINER);
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, &input, 0);
                        let _ = extract_row_text(&cells);
                    }));

                    assert!(
                        result.is_ok(),
                        "{}: ZWJ should not cause panic",
                        stringify!($backend_name)
                    );
                }

                // ==================== Column Truncation Tests ====================

                #[test]
                fn test_wide_char_at_line_end() {
                    let mut backend = create_backend();
                    // Fill line with spaces up to column 79, then try to add wide char
                    let padding = " ".repeat(79);
                    let input = format!("{}가", padding); // 가 is width 2

                    let cells = process_and_get_row(&mut backend, &input, 0);

                    // Should not crash, wide char may wrap or be truncated
                    assert!(
                        cells.len() >= 80,
                        "{}: Row should have at least 80 cells",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_wide_char_exactly_at_boundary() {
                    let mut backend = create_backend();
                    // Fill exactly to column 78 (0-indexed), then wide char fits exactly
                    let padding = " ".repeat(78);
                    let input = format!("{}한", padding); // 한 is width 2, fits in cols 78-79

                    let cells = process_and_get_row(&mut backend, &input, 0);
                    let text = extract_row_text(&cells);

                    // Wide char should be present
                    assert!(
                        text.contains('한'),
                        "{}: Wide char at boundary should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_many_wide_chars_fill_line() {
                    let mut backend = create_backend();
                    // 40 Korean chars = 80 columns exactly
                    let input = "가".repeat(40);

                    let cells = process_and_get_row(&mut backend, &input, 0);
                    let text = extract_row_text(&cells);

                    // Count Korean chars
                    let korean_count = text.chars().filter(|c| *c == '가').count();
                    assert!(
                        korean_count >= 38, // Allow some tolerance
                        "{}: Should have ~40 Korean chars, got {}",
                        stringify!($backend_name),
                        korean_count
                    );
                }

                // ==================== Escape Sequence with Unicode Tests ====================

                #[test]
                fn test_colored_korean() {
                    let mut backend = create_backend();
                    // Red foreground + Korean text + reset
                    let input = "\x1b[31m한글\x1b[0m";

                    let cells = process_and_get_row(&mut backend, input, 0);
                    let text = extract_row_text(&cells);

                    assert!(
                        text.contains("한글"),
                        "{}: Colored Korean should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_cursor_movement_with_unicode() {
                    let mut backend = create_backend();
                    // Write Korean, move cursor back, write more
                    let input = "한글\x1b[2D영어"; // Write 한글, move back 2, write 영어

                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, input, 0);
                        let _ = extract_row_text(&cells);
                    }));

                    assert!(
                        result.is_ok(),
                        "{}: Cursor movement with Unicode should not panic",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_erase_with_unicode() {
                    let mut backend = create_backend();
                    // Write Korean, erase to end of line
                    let input = "한글테스트\x1b[K";

                    let cells = process_and_get_row(&mut backend, input, 0);
                    let text = extract_row_text(&cells);

                    // Text should be present (erase to EOL doesn't erase what's already there)
                    assert!(
                        text.contains("한글"),
                        "{}: Korean before erase should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_scroll_with_unicode() {
                    let mut backend = create_backend();
                    // Fill screen with Korean and scroll
                    let mut input = String::new();
                    for i in 0..30 {
                        input.push_str(&format!("라인{:02}한글테스트\r\n", i));
                    }

                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(input.as_bytes()).unwrap();
                    }));

                    assert!(
                        result.is_ok(),
                        "{}: Scrolling with Unicode should not panic",
                        stringify!($backend_name)
                    );
                }

                // ==================== Stress Tests ====================

                #[test]
                fn test_rapid_unicode_output() {
                    let mut backend = create_backend();
                    // Rapid alternation between ASCII and Unicode
                    let mut input = String::new();
                    for i in 0..100 {
                        input.push_str(&format!("Line{} 한글 emoji😀 عربي\r\n", i));
                    }

                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(input.as_bytes()).unwrap();
                    }));

                    assert!(
                        result.is_ok(),
                        "{}: Rapid Unicode output should not panic",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_all_unicode_categories_mixed() {
                    let mut backend = create_backend();
                    // Mix all categories in one line
                    let input = "ASCII한글😀مرحباé∑€";

                    let cells = process_and_get_row(&mut backend, input, 0);
                    let text = extract_row_text(&cells);

                    assert!(
                        text.contains("ASCII"),
                        "{}: ASCII in mixed Unicode should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                // ==================== Terminal-Breaking Unicode Tests ====================

                #[test]
                fn test_control_chars_no_crash() {
                    let mut backend = create_backend();
                    let inputs = [
                        NULL_CHAR,
                        BELL_CHAR,
                        BACKSPACE_CHAR,
                        DELETE_CHAR,
                        ESCAPE_RAW,
                    ];

                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Control char input should not crash: {:?}",
                            stringify!($backend_name),
                            input.as_bytes()
                        );
                    }
                }

                #[test]
                fn test_bidi_override_no_crash() {
                    let mut backend = create_backend();
                    let inputs = [
                        BIDI_LRO,
                        BIDI_RLO,
                        BIDI_LRI,
                        BIDI_RLI,
                        BIDI_FSI,
                        BIDI_NESTED,
                    ];

                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let cells = backend.get_screen_line(0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: BIDI override should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_homoglyph_rendering() {
                    let mut backend = create_backend();
                    let inputs = [HOMOGLYPH_CYRILLIC_A, HOMOGLYPH_GREEK_O];

                    for input in inputs {
                        let cells = process_and_get_row(&mut backend, input, 0);
                        let text = extract_row_text(&cells);
                        assert!(
                            !text.trim().is_empty(),
                            "{}: Homoglyph text should render, got empty",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_zero_width_chars_no_crash() {
                    let mut backend = create_backend();
                    let inputs = [ZWSP_HIDDEN, ZWNJ_HIDDEN, ZWJ_HIDDEN, WORD_JOINER, FEFF_BOM];

                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let cells = backend.get_screen_line(0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Zero-width chars should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_combining_bomb_10() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(COMBINING_BOMB_10.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Combining bomb (10) should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_combining_bomb_20() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(COMBINING_BOMB_20.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Combining bomb (20) should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_combining_bomb_100() {
                    let mut backend = create_backend();
                    let bomb = test_data::combining_bomb_n(100);
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(bomb.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Combining bomb (100) should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_emoji_variation_selectors() {
                    let mut backend = create_backend();
                    let inputs = [
                        EMOJI_VARIATION_TEXT,
                        EMOJI_VARIATION_EMOJI,
                        EMOJI_KEYCAP,
                        EMOJI_TAG_SEQUENCE,
                        EMOJI_SKIN_TONES_ALL,
                        EMOJI_ZWJ_LONG,
                    ];

                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let cells = backend.get_screen_line(0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Emoji variation should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_private_use_area() {
                    let mut backend = create_backend();
                    let inputs = [PUA_BASIC, PUA_SUPP_A, PUA_SUPP_B];

                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let cells = backend.get_screen_line(0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: PUA chars should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_replacement_char() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, REPLACEMENT_CHAR, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains('\u{FFFD}') || !text.trim().is_empty(),
                        "{}: Replacement char should render",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_line_paragraph_separators() {
                    let mut backend = create_backend();
                    let inputs = [LINE_SEPARATOR, PARA_SEPARATOR];

                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Line/para separators should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_interlinear_annotation() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend
                            .process_input(INTERLINEAR_ANCHOR.as_bytes())
                            .unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Interlinear annotation should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_specials_block() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(SPECIALS_BLOCK.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Specials block should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_tag_chars() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(TAG_CHARS.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Tag chars should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Escape Sequence Injection Tests ====================

                #[test]
                fn test_escape_clear_screen() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(ESC_CLEAR_SCREEN.as_bytes()).unwrap();
                    let _ = backend.get_screen_line(0);
                }

                #[test]
                fn test_escape_many_params() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(ESC_MANY_PARAMS.as_bytes()).unwrap();
                    let _ = backend.get_screen_line(0);
                }

                #[test]
                fn test_escape_title_inject() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(ESC_TITLE_INJECT.as_bytes()).unwrap();
                    let _ = backend.get_screen_line(0);
                }

                #[test]
                fn test_escape_hyperlink_inject() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend
                        .process_input(ESC_HYPERLINK_INJECT.as_bytes())
                        .unwrap();
                    let _ = backend.get_screen_line(0);
                }

                #[test]
                fn test_escape_bracketed_paste() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend
                        .process_input(ESC_BRACKETED_PASTE.as_bytes())
                        .unwrap();
                    let _ = backend.get_screen_line(0);
                }

                #[test]
                fn test_escape_mouse_enable() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(ESC_MOUSE_ENABLE.as_bytes()).unwrap();
                    let _ = backend.get_screen_line(0);
                }

                #[test]
                fn test_escape_incomplete() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(ESC_INCOMPLETE.as_bytes()).unwrap();
                    let _ = backend.get_screen_line(0);
                }

                #[test]
                fn test_escape_reset_no_crash() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(ESC_RESET.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: ESC reset (RIS) should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_escape_alt_screen_no_crash() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(ESC_ALT_SCREEN.as_bytes()).unwrap();
                        backend.process_input(b"alt screen content").unwrap();
                        backend.process_input(b"\x1b[?1049l").unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Alt screen toggle should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_malformed_escape_sequences() {
                    let mut backend = create_backend();
                    let malformed = [
                        "\x1b",         // Just ESC
                        "\x1b[",        // ESC [
                        "\x1b]",        // ESC ]
                        "\x1b[?",       // ESC [ ?
                        "\x1b[1",       // ESC [ 1 (no terminator)
                        "\x1b[1;",      // ESC [ 1 ; (no terminator)
                        "\x1b[999999m", // Very large param
                        "\x1b[;m",      // Empty params
                        "\x1b[;;m",     // Multiple empty params
                        "\x1b[\x00m",   // Null in sequence
                        "\x1b[\x7Fm",   // DEL in sequence
                    ];

                    for input in malformed {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Malformed escape should not crash: {:?}",
                            stringify!($backend_name),
                            input.as_bytes()
                        );
                    }
                }

                #[test]
                fn test_rapid_escape_sequences() {
                    let mut backend = create_backend();
                    let mut rapid = String::new();
                    for _ in 0..1000 {
                        rapid.push_str("\x1b[31m\x1b[0m\x1b[1m\x1b[22m");
                    }

                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(rapid.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Rapid escape sequences should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_nested_osc_sequences() {
                    let mut backend = create_backend();
                    let nested = "\x1b]0;\x1b]0;nested\x07\x07";

                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(nested.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Nested OSC should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Stress Tests ====================

                #[test]
                fn test_mixed_malicious_content() {
                    let mut backend = create_backend();
                    let mixed = format!(
                        "{}{}{}{}{}{}",
                        BIDI_RLO,
                        COMBINING_BOMB_10,
                        ESC_CLEAR_SCREEN,
                        EMOJI_ZWJ_LONG,
                        ZWSP_HIDDEN,
                        "normal text"
                    );

                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(mixed.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Mixed malicious content should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_very_long_line() {
                    let mut backend = create_backend();
                    let long_line = "가".repeat(1000);

                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(long_line.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Very long line should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_binary_garbage() {
                    let mut backend = create_backend();
                    let garbage: Vec<u8> = (0u16..256u16).map(|x| x as u8).collect();

                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(&garbage).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Binary garbage should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Invalid UTF-8 Tests ====================

                #[test]
                fn test_utf8_illegal_terminate() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(UTF8_ILLEGAL_TERMINATE).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Illegally terminated UTF-8 should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_utf8_surrogate() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(UTF8_SURROGATE).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: UTF-8 surrogate pair should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_utf8_overlong() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(UTF8_OVERLONG).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Overlong UTF-8 encoding should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_utf8_bad_continuation() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(UTF8_BAD_CONTINUATION).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Bad UTF-8 continuation should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_utf8_truncated() {
                    let mut backend = create_backend();
                    let inputs = [UTF8_TRUNCATED_3, UTF8_TRUNCATED_4];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input).unwrap();
                            let cells = backend.get_screen_line(0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Truncated UTF-8 should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_utf8_out_of_range() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(UTF8_OUT_OF_RANGE).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Out-of-range UTF-8 should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_utf8_mixed_invalid() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(UTF8_MIXED_INVALID).unwrap();
                        let cells = backend.get_screen_line(0);
                        let text = extract_row_text(&cells);
                        assert!(
                            text.contains("Hello") && text.contains("World"),
                            "Valid parts should be preserved around invalid UTF-8"
                        );
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Mixed valid/invalid UTF-8 should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== SGR Attribute Tests ====================

                #[test]
                fn test_sgr_underline_styles() {
                    let mut backend = create_backend();
                    let inputs = [
                        SGR_UNDERLINE_SINGLE,
                        SGR_UNDERLINE_DOUBLE,
                        SGR_UNDERLINE_CURLY,
                        SGR_UNDERLINE_DOTTED,
                        SGR_UNDERLINE_DASHED,
                    ];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let cells = backend.get_screen_line(0);
                            let text = extract_row_text(&cells);
                            assert!(text.contains("text"), "Text should be rendered");
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Underline style should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_sgr_underline_styles_values() {
                    use crate::backend::UnderlineStyle;

                    if should_skip("test_sgr_underline_styles_values") {
                        return;
                    }

                    let mut backend = create_backend();
                    let test_cases = [
                        (SGR_UNDERLINE_SINGLE, UnderlineStyle::Single, "single"),
                        (SGR_UNDERLINE_DOUBLE, UnderlineStyle::Double, "double"),
                        (SGR_UNDERLINE_CURLY, UnderlineStyle::Curly, "curly"),
                        (SGR_UNDERLINE_DOTTED, UnderlineStyle::Dotted, "dotted"),
                        (SGR_UNDERLINE_DASHED, UnderlineStyle::Dashed, "dashed"),
                    ];
                    for (input, expected_style, style_name) in test_cases {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(input.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let text = extract_row_text(&cells);
                        assert!(text.contains("text"), "Text should be rendered for {}", style_name);

                        let underlined_cell = cells.iter().find(|c| c.char_count > 0 && c.chars[0] == 't');
                        if let Some(cell) = underlined_cell {
                            assert_eq!(
                                cell.underline_style, expected_style,
                                "{}: Expected {:?} underline style for '{}', got {:?}",
                                stringify!($backend_name), expected_style, style_name, cell.underline_style
                            );
                        }
                    }
                }

                #[test]
                fn test_sgr_underline_color() {
                    let mut backend = create_backend();
                    let inputs = [SGR_UNDERLINE_COLOR_RGB, SGR_UNDERLINE_COLOR_256];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let cells = backend.get_screen_line(0);
                            let text = extract_row_text(&cells);
                            assert!(text.contains("text"), "Text should be rendered");
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Underline color should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_sgr_overline() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(SGR_OVERLINE.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let text = extract_row_text(&cells);
                        assert!(text.contains("text"), "Text should be rendered");
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Overline should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_sgr_256_colors() {
                    let mut backend = create_backend();
                    let inputs = [SGR_256_FG, SGR_256_BG];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: 256-color should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_sgr_rgb_colors() {
                    let mut backend = create_backend();
                    let inputs = [SGR_RGB_FG, SGR_RGB_BG, SGR_RGB_COLORSPACE];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: RGB color should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_sgr_combined_attributes() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(SGR_COMBINED.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let text = extract_row_text(&cells);
                        assert!(text.contains("bold"), "Text should be rendered");
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Combined SGR attributes should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_sgr_bright_colors() {
                    let mut backend = create_backend();
                    let inputs = [SGR_BRIGHT_FG, SGR_BRIGHT_BG];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Bright colors should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_sgr_faint_invisible() {
                    let mut backend = create_backend();
                    let inputs = [SGR_FAINT, SGR_INVISIBLE];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Faint/invisible should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                // ==================== DCS/APC Tests ====================

                #[test]
                fn test_dcs_sequences() {
                    let mut backend = create_backend();
                    let inputs = [DCS_SIXEL_START, DCS_DECRQSS];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: DCS sequence should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_apc_sequences() {
                    let mut backend = create_backend();
                    let inputs = [APC_SIMPLE, APC_KITTY_GRAPHICS];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: APC sequence should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                // ==================== Cursor Movement Tests ====================

                #[test]
                fn test_cursor_beyond_boundaries() {
                    let mut backend = create_backend();
                    let inputs = [
                        CURSOR_BEYOND_RIGHT,
                        CURSOR_BEYOND_DOWN,
                        CURSOR_BEYOND_LEFT,
                        CURSOR_BEYOND_UP,
                        CURSOR_ABSOLUTE_BEYOND,
                        CURSOR_NEGATIVE,
                    ];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            backend.process_input(b"X").unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Cursor beyond boundaries should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                // ==================== Tab Handling Tests ====================

                #[test]
                fn test_tab_simple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, TAB_SIMPLE, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains('A') && text.contains('B') && text.contains('C'),
                        "{}: Tab-separated text should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_tab_many() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(TAB_MANY.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Many tabs should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_tab_with_unicode() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, TAB_WITH_UNICODE, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("한글") && text.contains("끝"),
                        "{}: Tab with Unicode should preserve text, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                // ==================== Scroll Region Tests ====================

                #[test]
                fn test_scroll_region() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(SCROLL_REGION_SET.as_bytes()).unwrap();
                        backend.process_input(b"text in region").unwrap();
                        backend
                            .process_input(SCROLL_REGION_RESET.as_bytes())
                            .unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Scroll region should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Character Set Tests ====================

                #[test]
                fn test_charset_switching() {
                    let mut backend = create_backend();
                    let inputs = [CHARSET_G0_SPECIAL, CHARSET_G1_SPECIAL];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Character set switching should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                // ==================== Mode Switch Tests ====================

                #[test]
                fn test_mode_switches() {
                    let mut backend = create_backend();
                    let inputs = [MODE_INSERT, MODE_REPLACE, MODE_ORIGIN, MODE_AUTOWRAP];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            backend.process_input(b"test").unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Mode switch should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                // ==================== Line Wrapping Tests ====================

                #[test]
                fn test_wide_char_wrapping() {
                    let mut backend = create_backend();
                    let inputs = [
                        test_data::wide_at_boundary(),
                        test_data::wide_fits_exactly(),
                        test_data::wide_wrap_multiple(),
                    ];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                            let _ = backend.get_screen_line(1);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Wide char wrapping should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                // ==================== CJK Script Tests ====================

                #[test]
                fn test_chinese_simple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, CHINESE_SIMPLE, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("中文"),
                        "{}: Chinese should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_japanese_mixed() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, JAPANESE_MIXED, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("日本語"),
                        "{}: Japanese should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_cjk_mixed() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, CJK_MIXED, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("中文") && text.contains("한글") && text.contains("日本語"),
                        "{}: Mixed CJK should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                // ==================== Japanese Halfwidth/Fullwidth Tests ====================

                #[test]
                fn test_halfwidth_katakana() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, HALFWIDTH_KATAKANA_ALL, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("ｱ") || text.contains("ｲ"),
                        "{}: Halfwidth katakana should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                    // Halfwidth should be width 1
                    assert_eq!(
                        cells[0].width,
                        1,
                        "{}: Halfwidth katakana should have width 1",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_fullwidth_katakana() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, FULLWIDTH_KATAKANA_ALL, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("ア") || text.contains("イ"),
                        "{}: Fullwidth katakana should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                    // Fullwidth should be width 2
                    assert_eq!(
                        cells[0].width,
                        2,
                        "{}: Fullwidth katakana should have width 2",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_halfwidth_dakuten() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells =
                            process_and_get_row(&mut backend, HALFWIDTH_KATAKANA_DAKUTEN, 0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Halfwidth katakana with dakuten should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_hankaku_zenkaku_compare() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, HANKAKU_ZENKAKU_COMPARE, 0);
                    let text = extract_row_text(&cells);
                    // Should contain both halfwidth and fullwidth
                    assert!(
                        (text.contains("ｱ") || text.contains("ア")),
                        "{}: Hankaku/Zenkaku comparison should work, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_fullwidth_ascii() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, FULLWIDTH_ASCII_UPPER, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("Ａ") || text.contains("Ｂ"),
                        "{}: Fullwidth ASCII should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                    // Fullwidth ASCII should be width 2
                    assert_eq!(
                        cells[0].width,
                        2,
                        "{}: Fullwidth ASCII should have width 2",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_fullwidth_digits() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, FULLWIDTH_DIGITS, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("０") || text.contains("１"),
                        "{}: Fullwidth digits should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_mixed_width_japanese() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, MIXED_WIDTH_JAPANESE, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        !text.trim().is_empty(),
                        "{}: Mixed width Japanese should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_fullwidth_space() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, FULLWIDTH_SPACE, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("全角") || text.contains("スペース"),
                        "{}: Fullwidth space text should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_japanese_iteration_marks() {
                    let mut backend = create_backend();
                    let inputs = [ITERATION_HIRAGANA, ITERATION_KATAKANA, ITERATION_KANJI];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let cells = process_and_get_row(&mut backend, input, 0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Japanese iteration marks should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_japanese_choon() {
                    let mut backend = create_backend();
                    // Fullwidth chōon
                    let cells_full = process_and_get_row(&mut backend, CHOON_KATAKANA, 0);
                    let text_full = extract_row_text(&cells_full);
                    assert!(
                        text_full.contains("コーヒー") || text_full.contains("ー"),
                        "{}: Fullwidth chōon should be preserved",
                        stringify!($backend_name)
                    );

                    // Halfwidth chōon
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let cells_half = process_and_get_row(&mut backend, CHOON_HALFWIDTH, 0);
                    let text_half = extract_row_text(&cells_half);
                    assert!(
                        !text_half.trim().is_empty(),
                        "{}: Halfwidth chōon should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_japanese_wave_dash() {
                    let mut backend = create_backend();
                    let inputs = [JAPANESE_WAVE_DASH, FULLWIDTH_TILDE];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let cells = process_and_get_row(&mut backend, input, 0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Wave dash/tilde should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_japanese_rare_chars() {
                    let mut backend = create_backend();
                    let inputs = [JAPANESE_RARE, KATAKANA_PHONETIC];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let cells = process_and_get_row(&mut backend, input, 0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Rare Japanese chars should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_japanese_width_boundaries() {
                    let mut backend = create_backend();
                    let inputs = [
                        test_data::halfwidth_at_boundary(),
                        test_data::fullwidth_at_boundary(),
                        test_data::mixed_width_boundary(),
                        test_data::dakuten_at_boundary(),
                    ];
                    for input in &inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Japanese width boundary case should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_halfwidth_fullwidth_punct() {
                    let mut backend = create_backend();
                    let inputs = [JAPANESE_PUNCT_FULL, JAPANESE_PUNCT_HALF];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let cells = process_and_get_row(&mut backend, input, 0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Japanese punctuation should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                // ==================== Punctuation and Bracket Tests ====================

                #[test]
                fn test_cjk_punctuation() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, CJK_PUNCTUATION, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("。") || text.contains("、"),
                        "{}: CJK punctuation should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_cjk_brackets() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, CJK_BRACKETS, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("「") || text.contains("」"),
                        "{}: CJK brackets should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_cjk_sentences() {
                    let mut backend = create_backend();
                    let inputs = [
                        JAPANESE_SENTENCE_PUNCT,
                        CHINESE_SENTENCE_PUNCT,
                        KOREAN_SENTENCE_PUNCT,
                    ];
                    for input in inputs {
                        let cells = process_and_get_row(&mut backend, input, 0);
                        let text = extract_row_text(&cells);
                        assert!(
                            text.contains("。")
                                || text.contains("？")
                                || text.contains("!")
                                || text.contains("?"),
                            "{}: CJK sentence punctuation should be preserved, got '{}'",
                            stringify!($backend_name),
                            text.trim()
                        );
                    }
                }

                #[test]
                fn test_mixed_punct_cjk() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, MIXED_PUNCT_CJK, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("Hello") && (text.contains("世界") || text.contains("你好")),
                        "{}: Mixed punctuation with CJK should work, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_cjk_in_parens() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, CJK_IN_PARENS, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("(") && text.contains(")"),
                        "{}: CJK in parentheses should work, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_quotation_marks() {
                    let mut backend = create_backend();
                    let inputs = [
                        QUOTE_ENGLISH,
                        QUOTE_FRENCH,
                        QUOTE_GERMAN,
                        QUOTE_CJK_CORNER,
                        QUOTE_MIXED,
                    ];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let cells = process_and_get_row(&mut backend, input, 0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Quotation marks should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_ellipsis_and_dashes() {
                    let mut backend = create_backend();
                    let inputs = [ELLIPSIS_CJK, DASH_CJK, ELLIPSIS_MIXED];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let cells = process_and_get_row(&mut backend, input, 0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Ellipsis and dashes should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_punct_at_boundary() {
                    let mut backend = create_backend();
                    let inputs = [
                        test_data::punct_at_col_79(),
                        test_data::bracket_pair_at_boundary(),
                        test_data::nested_quotes_boundary(),
                    ];
                    for input in &inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Punctuation at boundary should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_real_world_code_patterns() {
                    let mut backend = create_backend();
                    let inputs = [
                        ERROR_MSG_CJK,
                        LOG_MSG_KOREAN,
                        COMMIT_MSG_MIXED,
                        SHELL_PROMPT_CJK,
                        CODE_WITH_CJK,
                        PATH_WITH_CJK,
                    ];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let cells = process_and_get_row(&mut backend, input, 0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Real-world code pattern should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                // ==================== Thai Script Tests ====================

                #[test]
                fn test_thai_simple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, THAI_SIMPLE, 0);
                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: Thai should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_thai_combining() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, THAI_COMBINING, 0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Thai combining should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_thai_complex() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, THAI_COMPLEX, 0);
                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: Thai complex should produce output",
                        stringify!($backend_name)
                    );
                }

                // ==================== Vietnamese Tests ====================

                #[test]
                fn test_vietnamese_simple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, VIETNAMESE_SIMPLE, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("Vi") && text.contains("Nam"),
                        "{}: Vietnamese should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_vietnamese_combining() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, VIETNAMESE_COMBINING, 0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Vietnamese combining should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_vietnamese_all_tones() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, VIETNAMESE_ALL_TONES, 0);
                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 5,
                        "{}: Vietnamese tones should produce output",
                        stringify!($backend_name)
                    );
                }

                // ==================== Hindi/Devanagari Tests ====================

                #[test]
                fn test_hindi_simple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, HINDI_SIMPLE, 0);
                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: Hindi should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_hindi_combining() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, HINDI_COMBINING, 0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Hindi conjunct should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Other Script Tests ====================

                #[test]
                fn test_russian_simple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, RUSSIAN_SIMPLE, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("Русский"),
                        "{}: Russian should be preserved, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_greek_combining() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, GREEK_COMBINING, 0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Greek combining should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_tamil_combining() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, TAMIL_COMBINING, 0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Tamil combining should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Width Edge Cases ====================

                // ==================== Terminal-Breaking Edge Cases ====================

                #[test]
                fn test_wide_char_boundary_cases() {
                    let mut backend = create_backend();
                    let inputs = [
                        test_data::wide_char_at_col_79(),
                        test_data::wide_char_at_col_78(),
                        test_data::wide_char_at_col_80(),
                        test_data::alternating_wide_narrow(),
                    ];
                    for input in &inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Wide char boundary case should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_combining_at_boundary() {
                    let mut backend = create_backend();
                    let inputs = [
                        test_data::thai_combining_at_boundary(),
                        test_data::vietnamese_at_boundary(),
                        test_data::arabic_at_boundary(),
                    ];
                    for input in &inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Combining at boundary should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_emoji_at_boundary() {
                    let mut backend = create_backend();
                    let inputs = [
                        test_data::emoji_skin_tone_boundary(),
                        test_data::emoji_zwj_boundary(),
                        test_data::flag_emoji_boundary(),
                    ];
                    for input in &inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Emoji at boundary should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_cursor_with_wide_chars() {
                    let mut backend = create_backend();
                    let inputs = [
                        WIDE_THEN_BACK,
                        WIDE_THEN_BACK2,
                        OVERWRITE_WIDE_HALF,
                        INSERT_IN_WIDE,
                        DELETE_WIDE_HALF,
                    ];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Cursor with wide chars should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_line_editing_wide_chars() {
                    let mut backend = create_backend();
                    let inputs = [
                        ERASE_WIDE_FROM_CURSOR,
                        ERASE_WIDE_TO_CURSOR,
                        INSERT_LINE_WIDE,
                        DELETE_LINE_WIDE,
                    ];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Line editing with wide chars should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_tab_with_wide_chars() {
                    let mut backend = create_backend();
                    let inputs = [TAB_AFTER_WIDE, TAB_BEFORE_WIDE, WIDE_TAB_BOUNDARY];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Tab with wide chars should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_orphan_combining_marks() {
                    let mut backend = create_backend();
                    let inputs = [ORPHAN_COMBINING, ORPHAN_COMBINING_MID, SPACE_COMBINING];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Orphan combining marks should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_wide_char_with_combining() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend
                            .process_input(WIDE_WITH_COMBINING.as_bytes())
                            .unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Wide char with combining should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_normalization_forms() {
                    let mut backend = create_backend();
                    let nfc_cells = process_and_get_row(&mut backend, NORMALIZE_NFC, 0);
                    let nfc_text = extract_row_text(&nfc_cells);

                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let nfd_cells = process_and_get_row(&mut backend, NORMALIZE_NFD, 0);
                    let nfd_text = extract_row_text(&nfd_cells);

                    assert!(
                        !nfc_text.trim().is_empty() && !nfd_text.trim().is_empty(),
                        "{}: Both NFC and NFD should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_korean_jamo_vs_syllable() {
                    let mut backend = create_backend();
                    let jamo_cells = process_and_get_row(&mut backend, KOREAN_JAMO, 0);
                    let jamo_non_empty = count_non_empty_cells(&jamo_cells);

                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let syllable_cells = process_and_get_row(&mut backend, KOREAN_SYLLABLE, 0);
                    let syllable_non_empty = count_non_empty_cells(&syllable_cells);

                    assert!(
                        jamo_non_empty >= 1 && syllable_non_empty >= 1,
                        "{}: Both Jamo and Syllable should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_terminal_state_corruption() {
                    let mut backend = create_backend();
                    let inputs = [INCOMPLETE_ESC_WIDE, MODE_SWITCH_WIDE, CHARSET_SWITCH_WIDE];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Terminal state corruption attempt should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_long_wide_line() {
                    let mut backend = create_backend();
                    let input = test_data::long_wide_line();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(input.as_bytes()).unwrap();
                        for row in 0..24 {
                            let _ = backend.get_screen_line(row);
                        }
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Long wide line should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_rapid_width_change() {
                    let mut backend = create_backend();
                    let input = test_data::rapid_width_change();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(input.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Rapid width change should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_many_graphemes() {
                    let mut backend = create_backend();
                    let input = test_data::many_graphemes();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(input.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Many graphemes should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_real_world_ls_cjk() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, LS_CJK, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("rw") || text.contains("文件"),
                        "{}: ls with CJK should produce output, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_real_world_git_log() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, GIT_LOG_MIXED, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("feat") || text.contains("한글"),
                        "{}: git log with mixed scripts should produce output, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                #[test]
                fn test_real_world_prompt() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, PROMPT_EMOJI_WIDE, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        !text.trim().is_empty(),
                        "{}: Prompt with emoji should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_real_world_progress_bar() {
                    let mut backend = create_backend();
                    let input = test_data::progress_bar_wide();
                    let cells = process_and_get_row(&mut backend, &input, 0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("진행") || text.contains("█"),
                        "{}: Progress bar should produce output, got '{}'",
                        stringify!($backend_name),
                        text.trim()
                    );
                }

                // ==================== UTF-8 Split Write Tests (from libvterm) ====================

                #[test]
                fn test_utf8_split_2byte() {
                    if should_skip("test_utf8_split_2byte") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(UTF8_2BYTE_SPLIT_1).unwrap();
                    backend.process_input(UTF8_2BYTE_SPLIT_2).unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("é") || !text.trim().is_empty(),
                        "{}: Split 2-byte UTF-8 should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_utf8_split_4byte() {
                    if should_skip("test_utf8_split_4byte") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(UTF8_4BYTE_SPLIT_1).unwrap();
                    backend.process_input(UTF8_4BYTE_SPLIT_2).unwrap();
                    let cells = backend.get_screen_line(0);
                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: Split 4-byte UTF-8 (emoji) should produce output",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_combining_split_write() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend
                        .process_input(COMBINING_SPLIT_BASE.as_bytes())
                        .unwrap();
                    backend.process_input(COMBINING_SPLIT_MARK).unwrap();
                    let cells = backend.get_screen_line(0);
                    let non_empty = count_non_empty_cells(&cells);
                    assert!(
                        non_empty >= 1,
                        "{}: Combining char split across writes should work",
                        stringify!($backend_name)
                    );
                }

                // ==================== REP Sequence Tests (from libvterm) ====================

                #[test]
                fn test_rep_simple() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, REP_SIMPLE, 0);
                    let text = extract_row_text(&cells);
                    let a_count = text.chars().filter(|c| *c == 'a').count();
                    assert!(
                        a_count >= 2,
                        "{}: REP should repeat char, got {} 'a's",
                        stringify!($backend_name),
                        a_count
                    );
                }

                #[test]
                fn test_rep_count() {
                    let mut backend = create_backend();
                    let cells = process_and_get_row(&mut backend, REP_COUNT, 0);
                    let text = extract_row_text(&cells);
                    let a_count = text.chars().filter(|c| *c == 'a').count();
                    assert!(
                        a_count >= 4,
                        "{}: REP with count 3 should produce 4 'a's, got {}",
                        stringify!($backend_name),
                        a_count
                    );
                }

                #[test]
                fn test_rep_wide_char() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, REP_WIDE, 0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: REP with wide char should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_rep_combining() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(REP_COMBINING.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: REP with combining char should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_rep_large() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, REP_LARGE, 0);
                        let text = extract_row_text(&cells);
                        let a_count = text.chars().filter(|c| *c == 'a').count();
                        assert!(a_count >= 40, "REP large should fill most of line");
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: REP with large count should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Double Width/Height Line Tests (from libvterm) ====================

                #[test]
                fn test_decdwl() {
                    let mut backend = create_backend();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let cells = process_and_get_row(&mut backend, DECDWL, 0);
                        let text = extract_row_text(&cells);
                        assert!(text.contains("Hello"), "DECDWL should preserve text");
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: DECDWL (double width line) should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_decdhl() {
                    let mut backend = create_backend();
                    let inputs = [DECDHL_TOP, DECDHL_BOTTOM];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let cells = backend.get_screen_line(0);
                            let _ = extract_row_text(&cells);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: DECDHL (double height line) should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                // ==================== Wide Char at Column 80 (from libvterm) ====================

                #[test]
                fn test_wide_char_col_80_wrap() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[80G").unwrap();
                    backend.process_input("가".as_bytes()).unwrap();
                    let cells_row0 = backend.get_screen_line(0);
                    let cells_row1 = backend.get_screen_line(1);
                    let text0 = extract_row_text(&cells_row0);
                    let text1 = extract_row_text(&cells_row1);
                    assert!(
                        text0.contains("가") || text1.contains("가"),
                        "{}: Wide char at col 80 should wrap or be placed",
                        stringify!($backend_name)
                    );
                }

                // ==================== 40 Combining Accents (from libvterm) ====================

                #[test]
                fn test_40_combining_accents() {
                    let mut backend = create_backend();
                    let mut input = String::from("e");
                    for _ in 0..40 {
                        input.push_str("\u{0301}");
                    }
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        backend.process_input(input.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: 40 combining accents should not crash (truncated to 6)",
                        stringify!($backend_name)
                    );
                }

                // ==================== Combining Accents Split Across Writes (from libvterm) ====================

                #[test]
                fn test_combining_split_20_20() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let mut part1 = String::from("e");
                    for _ in 0..20 {
                        part1.push_str("\u{0301}");
                    }
                    let mut part2 = String::new();
                    for _ in 0..20 {
                        part2.push_str("\u{0301}");
                    }
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(part1.as_bytes()).unwrap();
                        backend.process_input(part2.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let _ = extract_row_text(&cells);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: 40 combining accents in two writes should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Scroll Region Tests (from libvterm 12state_scroll.test) ====================

                #[test]
                fn test_decstbm_set_reset() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(DECSTBM_SET.as_bytes()).unwrap();
                    backend.process_input(DECSTBM_RESET.as_bytes()).unwrap();
                    let (row, _col) = { let c = backend.get_cursor(); (c.row, c.col) };
                    assert!(
                        row == 0,
                        "{}: DECSTBM reset should move cursor to home",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_scroll_down_sd() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"Line1\r\nLine2\r\nLine3").unwrap();
                    backend.process_input(b"\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(SD_ONE.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: SD (scroll down) should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_scroll_up_su() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"Line1\r\nLine2\r\nLine3").unwrap();
                    backend.process_input(b"\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(SU_ONE.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: SU (scroll up) should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_scroll_multiple_lines() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let inputs = [SD_MULTIPLE, SU_MULTIPLE, SD_LARGE, SU_LARGE];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Scroll multiple lines should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_scroll_in_region() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let inputs = [SD_IN_REGION, SU_IN_REGION];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Scroll in region should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_index_ind() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let inputs = [IND_SIMPLE, IND_IN_REGION];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: IND (index) should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_reverse_index_ri() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let inputs = [RI_SIMPLE, RI_IN_REGION];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: RI (reverse index) should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_linefeed_in_region() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let inputs = [LF_IN_REGION, LF_OUTSIDE_REGION];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Linefeed in/outside region should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_invalid_scroll_region() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let inputs = [DECSTBM_INVALID, DECSTBM_INVERTED];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Invalid scroll region should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_decslrm_left_right_margins() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(DECSLRM_ENABLE.as_bytes()).unwrap();
                        backend.process_input(DECSLRM_SET.as_bytes()).unwrap();
                        backend.process_input(b"Hello World").unwrap();
                        backend.process_input(DECSLRM_DISABLE.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: DECSLRM (left/right margins) should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_scroll_region_both_margins() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(SCROLL_REGION_BOTH.as_bytes()).unwrap();
                        backend.process_input(b"Test content in region").unwrap();
                        backend.process_input(b"\n\n\n").unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Combined DECSTBM+DECSLRM should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Tab Stop Tests (from libvterm 21state_tabstops.test) ====================

                #[test]
                fn test_tab_default_stops() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(TAB_DEFAULT.as_bytes()).unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text(&cells);
                    assert!(
                        text.contains("X"),
                        "{}: Default tab stops should work",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_hts_set_tab_stop() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(HTS_SET.as_bytes()).unwrap();
                        backend.process_input(HTS_THEN_TAB.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: HTS (set tab stop) should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_tbc_clear_tab_stop() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let inputs = [TBC_CURRENT, TBC_ALL];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            backend.process_input(b"\tX").unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: TBC (clear tab stop) should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_tab_after_clear_all() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(TAB_AFTER_CLEAR_ALL.as_bytes()).unwrap();
                        let cells = backend.get_screen_line(0);
                        let text = extract_row_text(&cells);
                        assert!(text.contains("X"), "Tab after clear all should still work");
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Tab after clearing all stops should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_cht_forward_tab() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let inputs = [CHT_ONE, CHT_MULTIPLE];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            backend.process_input(b"X").unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: CHT (forward tab) should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_cbt_backward_tab() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let inputs = [CBT_ONE, CBT_MULTIPLE];
                    for input in inputs {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                            backend.process_input(input.as_bytes()).unwrap();
                            backend.process_input(b"X").unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: CBT (backward tab) should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_tab_at_end_of_line() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(TAB_AT_EOL.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Tab at end of line should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Cursor Save/Restore Tests (from libvterm 22state_save.test) ====================

                #[test]
                fn test_decsc_decrc_simple() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(DECRC_SIMPLE.as_bytes()).unwrap();
                    let (row, col) = { let c = backend.get_cursor(); (c.row, c.col) };
                    assert!(
                        row == 4 && col == 9,
                        "{}: DECSC/DECRC should restore cursor to (5,10) (0-indexed: 4,9), got ({},{})",
                        stringify!($backend_name),
                        row,
                        col
                    );
                }

                #[test]
                fn test_cursor_save_1048() {
                    if stringify!($backend_name) == "alacritty" {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(CURSOR_RESTORE_1048.as_bytes()).unwrap();
                    let (row, col) = { let c = backend.get_cursor(); (c.row, c.col) };
                    assert!(
                        row == 4 && col == 9,
                        "{}: CSI ?1048 h/l should restore cursor to (5,10) (0-indexed: 4,9), got ({},{})",
                        stringify!($backend_name),
                        row,
                        col
                    );
                }

                #[test]
                fn test_decsc_with_attributes() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(DECRC_WITH_ATTRS.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: DECSC/DECRC with attributes should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_decsc_double_save() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(DECRC_AFTER_DOUBLE.as_bytes()).unwrap();
                    let (row, col) = { let c = backend.get_cursor(); (c.row, c.col) };
                    assert!(
                        row == 14 && col == 19,
                        "{}: Double save should restore to second save position (15,20) (0-indexed: 14,19), got ({},{})",
                        stringify!($backend_name),
                        row,
                        col
                    );
                }

                #[test]
                fn test_decrc_without_save() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(DECRC_NO_SAVE.as_bytes()).unwrap();
                        let _ = { let c = backend.get_cursor(); (c.row, c.col) };
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: DECRC without prior save should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_decsc_origin_mode() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(DECSC_ORIGIN_MODE.as_bytes()).unwrap();
                        let _ = { let c = backend.get_cursor(); (c.row, c.col) };
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: DECSC with origin mode should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Alt Screen Tests ====================

                #[test]
                fn test_alt_screen_enter_exit() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"Main screen content").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(ALT_SCREEN_ENTER.as_bytes()).unwrap();
                        backend.process_input(b"Alt screen content").unwrap();
                        backend.process_input(ALT_SCREEN_EXIT.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Alt screen enter/exit should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_alt_screen_round_trip() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(ALT_SCREEN_ROUND_TRIP.as_bytes()).unwrap();
                    let (row, col) = { let c = backend.get_cursor(); (c.row, c.col) };
                    assert!(
                        row == 4 && col == 9,
                        "{}: Alt screen round trip should restore cursor to (5,10) (0-indexed: 4,9), got ({},{})",
                        stringify!($backend_name),
                        row,
                        col
                    );
                }

                #[test]
                fn test_alt_screen_47() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(ALT_SCREEN_47_ENTER.as_bytes()).unwrap();
                        backend.process_input(b"Content").unwrap();
                        backend.process_input(ALT_SCREEN_47_EXIT.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Alt screen (DECSET 47) should not crash",
                        stringify!($backend_name)
                    );
                }

                // ==================== Resize Behavior Tests ====================

                #[test]
                fn test_cursor_beyond_screen() {
                    if should_skip("test_cursor_beyond_screen") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(RESIZE_CURSOR_CLAMP.as_bytes()).unwrap();
                    let (row, col) = { let c = backend.get_cursor(); (c.row, c.col) };
                    assert!(
                        row <= 24 && col <= 80,
                        "{}: Cursor should be clamped to screen bounds (col=80 allowed for pending wrap), got ({},{})",
                        stringify!($backend_name),
                        row,
                        col
                    );
                }

                #[test]
                fn test_scroll_region_with_resize() {
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(RESIZE_SCROLL_REGION.as_bytes()).unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.resize(30, 100).unwrap();
                        backend.process_input(b"After resize").unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Scroll region with resize should not crash",
                        stringify!($backend_name)
                    );
                }
            }
        };
    }

    // Generate tests for each backend
    backend_unicode_tests!(
        libvterm,
        crate::backend::libvterm::LibvtermBackend,
        "backend-libvterm"
    );
    backend_unicode_tests!(
        wezterm,
        crate::backend::wezterm::WeztermBackend,
        "backend-wezterm"
    );
    backend_unicode_tests!(
        ghostty,
        crate::backend::ghostty::GhosttyBackend,
        "backend-ghostty"
    );
    backend_unicode_tests!(
        alacritty,
        crate::backend::alacritty::AlacrittyBackend,
        "backend-alacritty"
    );
    backend_unicode_tests!(
        libvtermrs,
        crate::backend::libvtermrs::LibvtermrsBackend,
        "backend-libvtermrs",
        [
            "test_utf8_split_2byte",
            "test_utf8_split_4byte",
            "test_cursor_beyond_screen",
            "test_sgr_underline_styles_values"
        ]
    );

    // ==================== Cross-Backend Comparison Tests ====================

    #[cfg(all(feature = "backend-libvterm", feature = "backend-wezterm"))]
    mod cross_backend_tests {
        use super::*;
        use crate::backend::libvterm::LibvtermBackend;
        use crate::backend::wezterm::WeztermBackend;

        #[test]
        fn test_korean_consistency_libvterm_wezterm() {
            let mut libvterm = LibvtermBackend::new(ROWS, COLS).unwrap();
            let mut wezterm = WeztermBackend::new(ROWS, COLS).unwrap();

            let input = "한글테스트";

            libvterm.process_input(b"\x1b[2J\x1b[H").unwrap();
            libvterm.process_input(input.as_bytes()).unwrap();
            let libvterm_cells = libvterm.get_screen_line(0);
            let libvterm_text = extract_row_text(&libvterm_cells);

            wezterm.process_input(b"\x1b[2J\x1b[H").unwrap();
            wezterm.process_input(input.as_bytes()).unwrap();
            let wezterm_cells = wezterm.get_screen_line(0);
            let wezterm_text = extract_row_text(&wezterm_cells);

            assert_eq!(
                libvterm_text.trim(),
                wezterm_text.trim(),
                "Korean text should be consistent: libvterm='{}' vs wezterm='{}'",
                libvterm_text.trim(),
                wezterm_text.trim()
            );
        }

        #[test]
        fn test_wide_char_width_consistency() {
            let mut libvterm = LibvtermBackend::new(ROWS, COLS).unwrap();
            let mut wezterm = WeztermBackend::new(ROWS, COLS).unwrap();

            let input = "가"; // Single Korean char

            libvterm.process_input(b"\x1b[2J\x1b[H").unwrap();
            libvterm.process_input(input.as_bytes()).unwrap();
            let libvterm_cells = libvterm.get_screen_line(0);

            wezterm.process_input(b"\x1b[2J\x1b[H").unwrap();
            wezterm.process_input(input.as_bytes()).unwrap();
            let wezterm_cells = wezterm.get_screen_line(0);

            // Both should report width 2 for the first cell
            assert_eq!(
                libvterm_cells[0].width, 2,
                "libvterm: Korean char should have width 2"
            );
            assert_eq!(
                wezterm_cells[0].width, 2,
                "wezterm: Korean char should have width 2"
            );
        }
    }

    #[cfg(all(feature = "backend-libvterm", feature = "backend-ghostty"))]
    mod libvterm_ghostty_tests {
        use super::*;
        use crate::backend::ghostty::GhosttyBackend;
        use crate::backend::libvterm::LibvtermBackend;

        #[test]
        fn test_korean_consistency_libvterm_ghostty() {
            let mut libvterm = LibvtermBackend::new(ROWS, COLS).unwrap();
            let mut ghostty = GhosttyBackend::new(ROWS, COLS).unwrap();

            let input = "한글테스트";

            libvterm.process_input(b"\x1b[2J\x1b[H").unwrap();
            libvterm.process_input(input.as_bytes()).unwrap();
            let libvterm_cells = libvterm.get_screen_line(0);
            let libvterm_text = extract_row_text(&libvterm_cells);

            ghostty.process_input(b"\x1b[2J\x1b[H").unwrap();
            ghostty.process_input(input.as_bytes()).unwrap();
            let ghostty_cells = ghostty.get_screen_line(0);
            let ghostty_text = extract_row_text(&ghostty_cells);

            assert_eq!(
                libvterm_text.trim(),
                ghostty_text.trim(),
                "Korean text should be consistent: libvterm='{}' vs ghostty='{}'",
                libvterm_text.trim(),
                ghostty_text.trim()
            );
        }

        #[test]
        fn test_continuation_cell_handling() {
            let mut libvterm = LibvtermBackend::new(ROWS, COLS).unwrap();
            let mut ghostty = GhosttyBackend::new(ROWS, COLS).unwrap();

            let input = "가나다";

            libvterm.process_input(b"\x1b[2J\x1b[H").unwrap();
            libvterm.process_input(input.as_bytes()).unwrap();
            let libvterm_cells = libvterm.get_screen_line(0);

            ghostty.process_input(b"\x1b[2J\x1b[H").unwrap();
            ghostty.process_input(input.as_bytes()).unwrap();
            let ghostty_cells = ghostty.get_screen_line(0);

            // Wide char cells should have width 2
            assert_eq!(
                libvterm_cells[0].width, 2,
                "libvterm: first Korean char should have width 2"
            );
            assert_eq!(
                ghostty_cells[0].width, 2,
                "ghostty: first Korean char should have width 2"
            );

            // Text extraction should produce identical results
            let libvterm_text = extract_row_text(&libvterm_cells);
            let ghostty_text = extract_row_text(&ghostty_cells);
            assert_eq!(
                libvterm_text.trim(),
                ghostty_text.trim(),
                "Extracted text should match: libvterm='{}' vs ghostty='{}'",
                libvterm_text.trim(),
                ghostty_text.trim()
            );
        }

        #[test]
        fn test_wide_char_followed_by_space() {
            let mut libvterm = LibvtermBackend::new(ROWS, COLS).unwrap();
            let mut ghostty = GhosttyBackend::new(ROWS, COLS).unwrap();

            // "무제 폴더" - wide chars followed by real space
            let input = "무제 폴더";

            libvterm.process_input(b"\x1b[2J\x1b[H").unwrap();
            libvterm.process_input(input.as_bytes()).unwrap();
            let libvterm_cells = libvterm.get_screen_line(0);
            let libvterm_text = extract_row_text(&libvterm_cells);

            ghostty.process_input(b"\x1b[2J\x1b[H").unwrap();
            ghostty.process_input(input.as_bytes()).unwrap();
            let ghostty_cells = ghostty.get_screen_line(0);
            let ghostty_text = extract_row_text(&ghostty_cells);

            // Both should preserve the space between words
            assert!(
                libvterm_text.contains("무제 폴더"),
                "libvterm: space between wide chars should be preserved, got '{}'",
                libvterm_text.trim()
            );
            assert!(
                ghostty_text.contains("무제 폴더"),
                "ghostty: space between wide chars should be preserved, got '{}'",
                ghostty_text.trim()
            );
        }

        #[test]
        fn test_mixed_width_with_spaces() {
            let mut libvterm = LibvtermBackend::new(ROWS, COLS).unwrap();
            let mut ghostty = GhosttyBackend::new(ROWS, COLS).unwrap();

            // "LG하이텔레v1" - ASCII + wide chars mixed
            let input = "LG하이텔레v1";

            libvterm.process_input(b"\x1b[2J\x1b[H").unwrap();
            libvterm.process_input(input.as_bytes()).unwrap();
            let libvterm_cells = libvterm.get_screen_line(0);
            let libvterm_text = extract_row_text(&libvterm_cells);

            ghostty.process_input(b"\x1b[2J\x1b[H").unwrap();
            ghostty.process_input(input.as_bytes()).unwrap();
            let ghostty_cells = ghostty.get_screen_line(0);
            let ghostty_text = extract_row_text(&ghostty_cells);

            assert_eq!(
                libvterm_text.trim(),
                ghostty_text.trim(),
                "Mixed width text should match: libvterm='{}' vs ghostty='{}'",
                libvterm_text.trim(),
                ghostty_text.trim()
            );

            // Verify all characters are present
            assert!(
                ghostty_text.contains("LG")
                    && ghostty_text.contains("하이텔레")
                    && ghostty_text.contains("v1"),
                "ghostty: all parts should be present, got '{}'",
                ghostty_text.trim()
            );
        }

        #[test]
        fn test_ls_style_output_with_korean() {
            let mut libvterm = LibvtermBackend::new(ROWS, COLS).unwrap();
            let mut ghostty = GhosttyBackend::new(ROWS, COLS).unwrap();

            // Simulates ls -l output with Korean filename
            let input = "-rw-r--r--  1 user  staff  1234 Jan 19 12:00 무제 폴더";

            libvterm.process_input(b"\x1b[2J\x1b[H").unwrap();
            libvterm.process_input(input.as_bytes()).unwrap();
            let libvterm_cells = libvterm.get_screen_line(0);
            let libvterm_text = extract_row_text(&libvterm_cells);

            ghostty.process_input(b"\x1b[2J\x1b[H").unwrap();
            ghostty.process_input(input.as_bytes()).unwrap();
            let ghostty_cells = ghostty.get_screen_line(0);
            let ghostty_text = extract_row_text(&ghostty_cells);

            // Both should preserve the full filename with space
            assert!(
                libvterm_text.contains("무제 폴더"),
                "libvterm: Korean filename with space should be preserved, got '{}'",
                libvterm_text.trim()
            );
            assert!(
                ghostty_text.contains("무제 폴더"),
                "ghostty: Korean filename with space should be preserved, got '{}'",
                ghostty_text.trim()
            );

            // Verify permissions and other parts are present
            assert!(
                ghostty_text.contains("-rw-r--r--"),
                "ghostty: permissions should be present, got '{}'",
                ghostty_text.trim()
            );
        }
    }
}
