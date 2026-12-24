export type CodeLanguage = "shell" | "python" | "javascript" | "ini" | "sql";

const COMMENT_PATTERN: Record<CodeLanguage, string> = {
    shell: "#.*",
    python: "#.*",
    ini: "#.*",
    javascript: "//.*",
    sql: "--.*",
};

const KEYWORDS: Record<CodeLanguage, ReadonlySet<string>> = {
    shell: new Set(["export", "aws", "rclone"]),
    python: new Set(["import", "from", "as", "for", "in", "print", "def", "return", "if", "elif", "else", "while", "class", "try", "except", "finally", "raise", "with", "lambda", "not", "and", "or", "is", "None", "True", "False", "async", "await", "yield", "pass", "break", "continue"]),
    javascript: new Set(["import", "from", "const", "await", "new", "for", "of", "console", "let", "var", "function", "async", "export", "default", "return", "if", "else", "while", "class", "extends", "try", "catch", "finally", "throw", "typeof", "in", "null", "undefined", "true", "false", "this", "switch", "case", "break", "continue"]),
    ini: new Set(),
    sql: new Set(
        "select from where and or not null is in as on join left right inner outer full cross lateral group by order having limit offset distinct union all insert into values update set delete returning create alter drop table index view schema extension concurrently primary key foreign references unique default constraint with recursive case when then else end exists between like ilike asc desc begin commit rollback explain analyze vacuum grant revoke to true false using if add column cascade".split(" "),
    ),
};

const LANGUAGE_BY_EXTENSION: Record<string, CodeLanguage> = {
    js: "javascript",
    mjs: "javascript",
    cjs: "javascript",
    ts: "javascript",
    json: "javascript",
    py: "python",
    sh: "shell",
};

export function languageOf(path: string): CodeLanguage {
    return LANGUAGE_BY_EXTENSION[path.slice(path.lastIndexOf(".") + 1)] ?? "ini";
}

const STRING_PATTERN = `"(?:[^"\\\\\\n]|\\\\.)*"|'(?:[^'\\\\\\n]|\\\\.)*'|\`(?:[^\`\\\\]|\\\\.)*\``;

function escapeHtml(text: string): string {
    return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

function wrap(className: string, text: string): string {
    return `<span class="${className}">${text}</span>`;
}

export function highlightCode(code: string, language: CodeLanguage): string {
    const keywords = KEYWORDS[language];
    const pattern = new RegExp(
        `(${COMMENT_PATTERN[language]})|(${STRING_PATTERN})|(\\b\\d+(?:\\.\\d+)?\\b)|([A-Za-z_][\\w]*)`,
        "gm",
    );
    return escapeHtml(code).replace(
        pattern,
        (match: string, comment?: string, string?: string, number?: string, word?: string, offset = 0, source = "") => {
            if (comment) return wrap("syn-comment", match);
            if (string) return wrap("syn-string", match);
            if (number) return wrap("syn-number", match);
            if (word && keywords.has(language === "sql" ? word.toLowerCase() : word)) return wrap("syn-keyword", match);
            return word && /^[ \t]*=(?!=)/.test(source.slice(offset + match.length)) ? wrap("syn-key", match) : match;
        },
    );
}
