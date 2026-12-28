# Hitomoji (H1) Language

> [!IMPORTANT]
> H1 is currently a **joke programming language**. It is not intended for production use.
>
> H1 は現時点では **ジョーク言語** です。実用を目的としたものではありません。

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

# 最適化 + デバッグシンボル付きでビルド
cargo run -- build ../test2.h1 -o fact -O2 -g
```

---

## 言語仕様

### 基本思想

- **1 Character, 1 Meaning**: 変数、関数、型、命令はすべて1文字で表現する
- **Fast Parsing**: 1文字見るだけで次の状態を確定できる高速な字句解析
- **Strict Typing**: コンパイル型として型安全性を確保しつつ、記述量は最小限に

### 識別子

- **小文字 (`a-z`)**: ユーザー定義の変数名・関数名
- **大文字 (`A-Z`)**: システム予約命令と真偽値リテラル (`Y` / `N`)
- **数字 (`0-9`)**: 数値リテラル
- **`"..."`**: 文字列リテラル (後述)

### 命令セット (大文字1文字)

| 命令 | 名称     | 例                       | 役割                   |
|------|----------|--------------------------|------------------------|
| `F`  | Function | `F f:i(n:i){...}`        | 関数定義               |
| `I`  | If       | `I (cond) {...}`         | 条件分岐               |
| `E`  | Else     | `E {...}`                | `I` に続く否定分岐     |
| `W`  | While    | `W (cond) {...}`         | ループ                 |
| `R`  | Return   | `R 値`                   | 関数からの戻り値       |
| `O`  | Output   | `O 値`                   | 標準出力               |
| `G`  | Get      | `G n:i` / `G n:s`        | 標準入力 (宣言+読込み) |
| `C`  | Cast     | `C 値:型`                | 明示的型変換 (式)      |

真偽値リテラルも大文字1文字の予約語です (`F` は Function なので Yes / No)。

| リテラル | 値      |
|----------|---------|
| `Y`      | `true`  |
| `N`      | `false` |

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
- 文字列: `s + s` (連結 → `s`)、`s == s` (内容比較 → `b`)
- 真偽値: `b == b` (→ `b`)
- 優先順位: `*`/`/` > `+`/`-` > `<`/`>`/`==` (左結合)

### 文字列 (`s`)

- リテラルは `"..."`。UTF-8 をそのまま書ける
- エスケープは `\n` `\t` `\r` `\\` `\"` のみ。それ以外 (`\0` を含む) は字句エラー
- リテラル内の生の改行、閉じ `"` の無いリテラルは字句エラー
- 暗黙変換は一切なし:
  - `s` に代入できるのは `s` だけ (`s` から他の型へも不可)
  - `C` によるキャストも `s` には使えない
  - `"a" + 1` や `"a" == 1` は `OperandTypeMismatch`
  - `-` `*` `/` `<` `>` は数値専用
- `v:s` のように初期値を省略すると `""` で初期化される
- `G n:s` は改行までの 1 行を長さ制限なしで読み込む。末尾の `\n` / `\r\n` は除去され、EOF では `""` になる
  - 注意: `G n:i` / `G n:f` は `scanf` で数値だけを読み、行末の改行を残す。直後の `G n:s` はその残りの空行を読む
- メモリ: 連結結果と `G n:s` のバッファはヒープに確保し、解放しない (プロセス終了時に回収)。確保に失敗した場合は stderr にメッセージを出して終了コード 1 で終わる

### 真偽値 (`b`)

- リテラルは `Y` (true) / `N` (false)。比較演算 (`<` `>` `==`) の結果も `b`
- `I` / `W` の条件に書けるのは `b` だけ
- 使える演算は `b == b` のみ。暗黙変換は一切なし:
  - `b` に代入できるのは `b` だけ (`b` から他の型へも不可)
  - `C` によるキャストも `b` には使えない
  - `Y == 1` や `Y == "Y"` は `OperandTypeMismatch`、`Y + 1` や `Y < N` は `ExpectedNumeric`
  - 論理演算子 (かつ・または・否定) は未実装
- `O` は `true` / `false` を出力する
- `t:b` のように初期値を省略すると `N` (false) で初期化される
- `G n:b` は 1 行を読み、`true` / `false` のみ受理する (大文字小文字を区別、前後の空白も不可。末尾の `\n` / `\r\n` は除去)。`O` の出力をそのまま入力に戻せる
  - それ以外の行や EOF は実行時エラー: stderr に `h1: G expected 'true' or 'false', got "1"` (EOF では `got end of input`) を出して終了コード 1 で終わる
  - 注意: `G n:s` と同様、直前の `G n:i` / `G n:f` が残した行末の改行を読むとエラーになる
  - `G n:i` / `G n:f` は今のところ不正な入力を検査しない (別途検討)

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

#### 文字列

```h1
F g:s (n:s) {
  R "Hello, " + n + "!"
}

F m:v () {
  G l:s
  I (l == "") {
    O "no input"
  } E {
    O g(l)
  }
}
```

→ 入力 `H1` に対し `Hello, H1!` を出力。

#### 真偽値

```h1
F n:b (x:i) {
  R x < 0
}

F m:v () {
  d:b = N
  i:i = 0
  W (d == N) {
    i = i + 1
    I (i == 3) {
      d = Y
    }
  }
  O i
  O n(0 - i)
  G g:b
  I (g) {
    O "yes"
  }
}
```

→ `3` と `true` を出力し、入力 `true` なら続けて `yes` を出力。

---

## 実装状況

| 機能                          | 状況                        |
|-------------------------------|-----------------------------|
| Tokenizer                     | ✅ `==`, `G`, `C`, 文字列, `Y`/`N` 含む完成 |
| Parser                        | ✅ 全仕様                    |
| Semantic 解析                 | ✅ 全仕様                    |
| Codegen → C                   | ✅ 完成                      |
| `s` (String) 型 + リテラル    | ✅ 連結・比較・入力含む      |
| `b` (Bool) 型 + リテラル      | ✅ `Y`/`N`・`==`・入力含む (論理演算子は未実装) |
| エラー位置情報の伝搬          | ✅ 全フェーズ (`... at 行:列`) |
| エラー時のソース該当行表示    | ✅ rustc 風 (行 + `^`、端末では赤) |
| `build` の最適化/デバッグフラグ | ✅ `-O0`〜`-O3` `-Os` `-g`  |
| **テスト**                    | **194 件 (ユニット + 統合)** |

### Rust 実装の構成 (`transpile/`)

```
src/
├── lib.rs        モジュール公開
├── main.rs       CLI エントリ (subcommand, build 引数解析)
├── error.rs      LexError / ParseError / SemanticError (thiserror)
├── diagnostic.rs CompileError + ソース行付きエラー表示
├── token.rs      Token, TokenKind, Span
├── tokenizer.rs  字句解析
├── ast.rs        AST (kind enum + span を持つ struct)
├── parser.rs     再帰下降 + Pratt 式パーサ
├── semantic.rs   スコープスタック + 型推論
└── codegen.rs    C コード生成
tests/
├── common/mod.rs          フィクスチャローダ共有
├── tokenizer.rs           統合テスト (字句)
├── parser.rs              統合テスト (構文)
├── semantic.rs            統合テスト (意味)
├── codegen.rs             生成 C を cc でコンパイル＋実行＋出力比較
├── cli.rs                 h1c バイナリのエラー表示・build フラグ
└── fixtures/*.h1          テスト用 H1 ソース
```

外部依存は `thiserror` のみ。

---

## CLI リファレンス

```
h1c check <file.h1>             トークン列、AST、意味解析結果を表示
h1c emit  <file.h1>             生成された C ソースを stdout に出力
h1c build <file.h1> [-o name] [-O0|-O1|-O2|-O3|-Os] [-g]
                                C を生成し $CC でコンパイル (デフォルト: cc, 出力: a.out)
```

`build` のオプションは順不同で指定できます:

| オプション | 意味 |
|------------|------|
| `-o name`  | 出力ファイル名 (デフォルト `a.out`) |
| `-O0` `-O1` `-O2` `-O3` `-Os` | C コンパイラの最適化レベル。未指定ならコンパイラ既定。複数指定時は最後が有効 |
| `-g`       | デバッグシンボルを付与 (`lldb` / `gdb` は生成 C の行を指す) |

上記以外の `-O…` (例: `-O4`, `-Ofast`) や未知のオプションはエラーになります。

ソースに誤りがあると、該当行を示して終了コード 1 で終わります:

```
error: variable 'm' is not declared
 --> tests/fixtures/invalid_undefined_var.h1:1:3
  |
1 | O m
  |   ^
```

端末に出力するときは `error: ...` の行と `^` が赤字になります。リダイレクト時や環境変数 `NO_COLOR` を設定したときは色なしです。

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
- **位置情報**: `Expr` / `Stmt` は `{ kind, span }` の struct。span はエラーを 1 点で示すのに最適な位置 (二項演算は演算子、呼び出しは関数名、文は先頭トークン) で、規約は `ast.rs` 冒頭に記載。`LexError` / `ParseError` / `SemanticError` はすべて `{ kind, span }`。列は文字 (Unicode スカラー値) 単位で数える
- **エラー表示**: CLI はフロントエンドのエラーを `CompileError` にまとめ、該当行と `^` を rustc 風に表示する。キャレットはタブをそのまま残し、全角文字を 2 桁として揃える (外部依存なしの簡易判定)
- **main 包み**: `m:v` が無い場合は合成 main、ある場合は m が main。bare `R` は main 内では `return 0;` に変換
- **前方宣言**: 全ユーザ関数の prototype を main より前に出力 → 相互再帰対応
- **文字列ランタイム**: `h1_concat` / `h1_read_line` / `h1_read_bool` は使われた場合だけ `static` 関数として生成 C に埋め込む。`<stdlib.h>` / `<string.h>` も必要な時だけ include するため、文字列を使わないプログラムの出力は変わらない
- **C 文字列リテラル化**: 非 ASCII・制御文字は 3 桁 8 進エスケープ、`?` は `\?` (トライグラフ回避)

---

## ロードマップ

- [x] `s` (String) 型 + 文字列リテラルのサポート
- [x] semantic エラーへの位置情報伝搬
- [x] `build` への最適化フラグ (`-O2` 等) と debug シンボル切替
- [x] エラー時のソース該当行表示
- [x] `b` (Bool) 型のリテラル (`Y` / `N`)・`b == b`・`G n:b`
- [ ] 論理演算子 (かつ・または・否定)
