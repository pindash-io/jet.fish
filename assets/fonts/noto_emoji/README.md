# Noto Color Emoji Subset

A small subset of [Noto Color Emoji](https://github.com/googlefonts/noto-emoji), licensed under the [SIL OFL 1.1](LICENSE.txt). The full font is ~25 MiB; only the emoji the tests shape are kept (COLRv1, SVG table dropped).

Included: 😀 👨 👩 🐻 👁 🗨 ✅ ❄ ❤ ☝ 🇮🇳🇺 🏻 ⃣ + ZWJ.

Source: `NotoColorEmoji.ttf` from
[`google/fonts`](https://github.com/google/fonts/blob/main/ofl/notocoloremoji/NotoColorEmoji%5Bwght%5D.ttf).

```sh
fonttools subset NotoColorEmoji.ttf \
  --output-file=NotoColorEmoji-subset.ttf \
  --unicodes=U+1F600,U+1F468,U+1F469,U+1F43B,U+1F441,U+1F5E8,U+2705,U+2744,U+2764,U+261D,U+1F1EE,U+1F1F3,U+1F1FA,U+1F3FB,U+20E3,U+200D \
  --layout-features='*' --glyph-names --notdef-glyph --notdef-outline \
  --recommended-glyphs --no-hinting --no-desubroutinize --drop-tables+=SVG
```
