# Hitomoji (H1) Language

H1 は、すべての識別子と命令を英数字1文字に凝縮した、ミニマリズム指向のコンパイル型言語です。
ソースを **C にトランスパイルし、C コンパイラでネイティブバイナリを生成する** 方式を採用しています。

言語仕様はこの README にまとめています。

---

## プロジェクト構成

```
hitomoji-programming-language/
├── test.h1, test2.h1    サンプル H1 ソース
└── transpile/           Rust → C トランスパイラ + ビルドツール (Cargo プロジェクト)
```

---

## クイックスタート

事前に Rust ツールチェイン (cargo) と C コンパイラ (`cc`, または `$CC` で指定) が必要です。

```sh
cd transpile

# 1. AST と意味解析結果を確認
cargo run -- check ../test2.h1

# 2. C ソースを生成して stdout に表示
cargo run -- emit ../test2.h1

# 3. C にトランスパイル → cc でコンパイル → 実行ファイル生成
cargo run -- build ../test2.h1 -o fact
./fact            # => 120
```

---

## 言語仕様

### 基本思想

- **1 Character, 1 Meaning**: 変数、関数、型、命令はすべて1文字で表現する
- **Fast Parsing**: 1文字見るだけで次の状態を確定できる高速な字句解析
- **Strict Typing**: コンパイル型として型安全性を確保しつつ、記述量は最小限に

### 識別子

- **小文字 (`a-z`)**: ユーザー定義の変数名・関数名
- **大文字 (`A-Z`)**: システム予約命令
- **数字 (`0-9`)**: 数値リテラル

### 命令セット (大文字1文字)

| 命令 | 名称     | 例                       | 役割                   |
|------|----------|--------------------------|------------------------|
| `F`  | Function | `F f:i(n:i){...}`        | 関数定義               |
| `I`  | If       | `I (cond) {...}`         | 条件分岐               |
| `E`  | Else     | `E {...}`                | `I` に続く否定分岐     |
| `W`  | While    | `W (cond) {...}`         | ループ                 |
| `R`  | Return   | `R 値`                   | 関数からの戻り値       |
| `O`  | Output   | `O 値`                   | 標準出力               |
| `G`  | Get      | `G n:i`                  | 標準入力 (宣言+読込み) |
| `C`  | Cast     | `C 値:型`                | 明示的型変換 (式)      |

### 型 (`:` の直後の小文字1文字)

| コード | 型      | C 対応       |
|--------|---------|--------------|
| `i`    | Integer | `int64_t`    |
| `f`    | Float   | `double`     |
| `b`    | Bool    | `bool`       |
| `s`    | String  | `const char*`|
| `v`    | Void    | `void`       |

### 演算子

- 算術: `+` `-` `*` `/`
- 比較: `<` `>` `==`
- 優先順位: `*`/`/` > `+`/`-` > `<`/`>`/`==` (左結合)

### スコープとエントリーポイント

- 変数は初登場時に `:型` を付けて宣言する (例: `a:i = 5`)
- 関数内で宣言された変数はローカル、関数の外はグローバル
- `F m:v ()` 関数を定義すると、それが C の `main` として扱われる
- 関数外のトップレベル文がある場合、合成 `main` 内で先頭に配置される

### サンプル

#### 階乗 (再帰)

```h1
F f:i (n:i) {
  I (n < 2) {
    R 1
  } E {
    R n * f(n - 1)
  }
}

F m:v () {
  a:i = 5
  O f(a)
}
```

→ `120` を出力。

#### ループと入力

```h1
F m:v () {
  G n:i
  i:i = 0
  W (i < n) {
    O i
    i = i + 1
  }
}
```

→ 標準入力で受け取った `n` に対し `0` 〜 `n-1` を出力。

---

## 実装状況

| 機能                          | 状況                        |
|-------------------------------|-----------------------------|
| Tokenizer                     | ✅ `==`, `G`, `C` 含む完成   |
| Parser                        | ✅ 全仕様                    |
| Semantic 解析                 | ✅ 全仕様                    |
| Codegen → C                   | ✅ 完成                      |
| `s` (String) 型のリテラル     | 🚫 未対応 (型宣言のみ)       |
| `G n:b` / `G n:s`             | 🚫 codegen で `#error`       |
| エラー位置情報の伝搬          | tokenizer/parser のみ        |
| **テスト**                    | **84 件 (ユニット + 統合)**  |

### Rust 実装の構成 (`transpile/`)

```
src/
├── lib.rs        モジュール公開
├── main.rs       CLI エントリ (subcommand)
├── error.rs      LexError / ParseError / SemanticError (thiserror)
├── token.rs      Token, TokenKind, Span
├── tokenizer.rs  字句解析
├── ast.rs        AST (enum + struct)
├── parser.rs     再帰下降 + Pratt 式パーサ
├── semantic.rs   スコープスタック + 型推論
└── codegen.rs    C コード生成
tests/
├── common/mod.rs          フィクスチャローダ共有
├── tokenizer.rs           統合テスト (字句)
├── parser.rs              統合テスト (構文)
├── semantic.rs            統合テスト (意味)
├── codegen.rs             生成 C を cc でコンパイル＋実行＋出力比較
└── fixtures/*.h1          テスト用 H1 ソース
```

外部依存は `thiserror` のみ。

---

## CLI リファレンス

```
h1c check <file.h1>             トークン列、AST、意味解析結果を表示
h1c emit  <file.h1>             生成された C ソースを stdout に出力
h1c build <file.h1> [-o name]   C を生成し $CC でコンパイル (デフォルト: cc, 出力: a.out)
```

C コンパイラの切替は環境変数で:

```sh
CC=clang cargo run -- build my.h1 -o my
```

---

## 開発

```sh
cd transpile

# テスト (ユニット + 統合)
cargo test

# Lint (clippy clean を維持)
cargo clippy --all-targets -- -D warnings

# 統合テストは cc を呼ぶため、cc が無い環境では自動スキップされる
```

---

## 設計メモ

- **AST**: Rust 慣用に従い `enum + struct` で表現。`TypeRef` も enum 化して不正型を型システムで弾く
- **数値リテラル**: 字句解析時点で `Int(i64)` と `Float(f64)` を分離
- **エラー**: フェーズ別に `thiserror` で階層化、`?` 連結
- **型推論**: codegen でも軽量な再推論を行う。AST に型注釈を載せる大規模 refactor を避けた割り切り
- **main 包み**: `m:v` が無い場合は合成 main、ある場合は m が main。bare `R` は main 内では `return 0;` に変換
- **前方宣言**: 全ユーザ関数の prototype を main より前に出力 → 相互再帰対応

---

## ロードマップ

- [ ] `s` (String) 型 + 文字列リテラルのサポート
- [ ] semantic エラーへの位置情報伝搬
- [ ] `build` への最適化フラグ (`-O2` 等) と debug シンボル切替
- [ ] エラー時のソース該当行表示
