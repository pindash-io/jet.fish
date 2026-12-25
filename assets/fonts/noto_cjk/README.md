# Noto Sans CJK SC Subset

A small subset of [Noto Sans CJK SC](https://github.com/notofonts/noto-cjk), licensed under the [SIL OFL 1.1](LICENSE.txt). The full font is >16 MiB, impractical to vendor, so only the code points the cell-layout tests shape are kept.

Included glyphs: 中 佞 咏 怺 栐 水 泳 詠 あ ｶ ◌ ⃝.

Source: `NotoSansCJKsc-Regular.otf` from the
[`Sans2.004` release](https://github.com/notofonts/noto-cjk/releases/tag/Sans2.004)
(Language Specific OTFs Simplified Chinese).

```sh
fonttools subset NotoSansCJKsc-Regular.otf \
  --output-file=NotoSansCJKsc-Regular-subset.otf \
  --unicodes=U+4E2D,U+4F5E,U+548F,U+603A,U+6810,U+6C34,U+6CF3,U+8A60,U+3042,U+FF76,U+25CC,U+20DD \
  --layout-features='*' --glyph-names --symbol-cmap --legacy-cmap \
  --notdef-glyph --notdef-outline --recommended-glyphs --name-IDs='*' --no-hinting
```
