# Noto Sans Subset

A small subset of [Noto Sans](https://github.com/notofonts/latin-greek-cyrillic), licensed under the [SIL OFL 1.1](LICENSE.txt). Covers the combining marks and superscript/subscript digits the Lilex subset lacks.

Included glyphs: ̈ ̠ ⁿ ₁ ₂ ₙ.

Source: `NotoSans-Regular.ttf` from
[`notofonts/latin-greek-cyrillic`](https://github.com/notofonts/latin-greek-cyrillic).

```sh
fonttools subset NotoSans-Regular.ttf \
  --output-file=NotoSans-Regular-subset.ttf \
  --unicodes=U+0308,U+0320,U+207F,U+2081,U+2082,U+2099 \
  --layout-features='*' --glyph-names --symbol-cmap --legacy-cmap \
  --notdef-glyph --notdef-outline --recommended-glyphs --name-IDs='*' --no-hinting
```
