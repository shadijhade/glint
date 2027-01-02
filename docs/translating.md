# Translating Glint

Glint's interface is written in English, and each language's translation is a gettext catalog in
[`locales/`](../locales):

| Catalog | Language |
| --- | --- |
| `zh-CN.po` | Chinese (Simplified), the first ([#9](https://github.com/shadijhade/glint/issues/9)) |
| `de.po` | German |
| `ar.po` | Arabic, written right to left: the window mirrors itself for it |
| `ru.po` | Russian, begun by macxrus ([#30](https://github.com/shadijhade/glint/issues/30)) |
| `es.po` | Spanish, translated by Trsitamskull ([#30](https://github.com/shadijhade/glint/issues/30)) |
| `tr.po` | Turkish, translated by alkank ([#50](https://github.com/shadijhade/glint/issues/50)) |
| `pl.po` | Polish, translated by uxandai ([#30](https://github.com/shadijhade/glint/issues/30)) |
| `pt-BR.po` | Portuguese (Brazil), translated by PortgasDev ([#30](https://github.com/shadijhade/glint/issues/30)) |
| `he.po` | Hebrew, written right to left as Arabic is, translated by Amlaach ([#65](https://github.com/shadijhade/glint/issues/65)) |
| `vi.po` | Vietnamese, asked for by congcaoca ([#68](https://github.com/shadijhade/glint/issues/68)) |
| `uk.po` | Ukrainian, translated by VoronUA1 ([#227](https://github.com/shadijhade/glint/pull/227)) |

Glint shows a language when Windows' display language is that language, or when it's chosen in **Settings →
Appearance → Interface language**. Any text a catalog hasn't translated yet shows in English, so a catalog can be
finished a piece at a time. The German, Arabic, Russian, Ukrainian and Vietnamese catalogs are
complete first drafts: corrections from people who speak them are welcome. The installer, the Microsoft Store page
and the website are in English only.

## Translating

1. **Get the catalog up to date with the code.** Fork and clone the repository, then run
   `node scripts/i18n.mjs update zh-CN` (Node 22 or newer). It adds the texts that came in since the catalog was
   last updated. Where an English text changed, it keeps your old translation as a *fuzzy* guess. It moves the
   texts the code no longer has to the end of the file as obsolete (`#~`).
2. **Translate `locales/zh-CN.po`** in [Poedit](https://poedit.net/), any other PO editor, or a text editor.
   Each entry is the English (`msgid`) and your translation (`msgstr`). The `#:` lines say which source files use
   it, and `#.` lines are notes for you.
3. **See it in Glint.** You don't need to build Glint. Quit Glint (from its tray icon too), then start it with
   your file:

   ```powershell
   $env:GLINT_LANGUAGE = "D:\src\glint\locales\zh-CN.po"; & "$env:LOCALAPPDATA\Glint\Glint.exe"
   ```

   That's the setup program's Glint. Glint reads the file at start in place of the catalog built into it, so you
   see your latest work. Start it again to see later changes. Leave **Interface language** in Settings at
   **System** meanwhile: a language chosen there goes before the file. A `.po` file left beside `Glint.exe` isn't
   read, and the file's name has to be a language this version of Glint has: a new one
   [goes into the code first](#adding-a-language).
4. **Check it**: `node scripts/i18n.mjs status zh-CN` shows how much is translated and lists any translation
   Glint can't use (see the rules below). Glint shows the English for those until they're fixed.
5. **Send a pull request** with the `.po` file.

## Rules

- **Keep the placeholders.** `{name}`, `{n}`, `{count}`… are filled in by Glint, `%1` by Windows, and `%` in the
  Type column's words is the file's extension in capitals ("% image" reads "PNG image"). Keep every one the
  English has, in whatever order your language needs, and add none. A translation that loses or adds one is left
  out, and the English shows instead.
- **Counts are two texts:** "{n} file" (for 1) and "{n} files" (for any other number), or two whole sentences
  such as "{n} day ago" and "{n} days ago". In Chinese both are usually the same: "{n} 个文件". The text for 1,
  noted "a count of one: {n} is 1", may leave `{n}` out ("eine Datei", "ملف واحد", "منذ يوم").
- **Arabic counts have four more forms.** In `ar.po`, each count's "{n} files" is followed by entries of the same
  English with a `msgctxt`. Glint picks the form by CLDR's rules for the number:

  | `msgctxt` | Numbers | Example |
  | --- | --- | --- |
  | `zero` | 0 | لا ملفات |
  | `two` | 2 | ملفان |
  | `few` | 3 to 10, 103 to 110… | {n} ملفات |
  | `many` | 11 to 99, 111 to 199… | {n} ملفًا |

  The entry without a context is "other": 100 to 102, 200 to 202…, and any form left empty. `zero` and `two` may
  leave `{n}` out. Poedit shows the context beside each one. `update` adds these entries to every count.
- **Russian counts have two more forms,** given the same way in `ru.po`:

  | `msgctxt` | Numbers | Example |
  | --- | --- | --- |
  | `one` | 21, 31, 101…, but not 11 or 111 | {n} файл |
  | `few` | 2 to 4, 22 to 24…, but not 12 to 14 | {n} файла |

  The entry without a context is for the rest: 0, 5 to 20, 25 to 30… ({n} файлов). 1 has the text for 1, so `one`
  differs from it only where that text speaks of a single thing: "Открыть {n} папку в новой вкладке" for 1, "…в
  новых вкладках" for 21.
- **Ukrainian counts have two more forms,** given the same way in `uk.po`:

  | `msgctxt` | Numbers | Example |
  | --- | --- | --- |
  | `one` | 21, 31, 101…, but not 11 or 111 | {n} файл |
  | `few` | 2 to 4, 22 to 24…, but not 12 to 14 | {n} файли |

  The entry without a context is for 0, 5 to 20, 25 to 30… ({n} файлів). 1 has the text for 1 ({n} файл).
- **Polish counts have one more form,** given the same way in `pl.po`:

  | `msgctxt` | Numbers | Example |
  | --- | --- | --- |
  | `few` | 2 to 4, 22 to 24…, but not 12 to 14 | {n} pliki |

  The entry without a context is for the rest: 0, 5 to 21, 25 to 31… ({n} plików). 1 has the text for 1 ({n} plik).
- **Hebrew counts have one more form,** given the same way in `he.po`:

  | `msgctxt` | Numbers | Example |
  | --- | --- | --- |
  | `two` | 2 | יומיים |

  The entry without a context is for the rest: 0, 3 and up ({n} ימים). 1 has the text for 1 (יום). `two` may leave
  `{n}` out.
- **`{0}`, `{1}` are the keys of a command** ("Cut ({0})" shows "Cut (Ctrl+X)"), as they are in Glint's settings. Put
  them where your language puts them, and keep them in brackets or after a "·" where the English has them there: that
  part goes when a person has taken the command's keys away. Anywhere else the command's name in quotes stands in their
  place then.
- **Use Windows' own words** where Windows has them: 此电脑, 回收站, 快速访问, 桌面, 文档, 下载, 图片, 音乐, 视频,
  文件资源管理器 (Dieser PC, Papierkorb, Schnellzugriff; هذا الكمبيوتر، سلة المحذوفات، الوصول السريع; Этот компьютер,
  Корзина, Быстрый доступ). People read Glint next to File Explorer.
- **Label, tag and comment are three different things,** and "marks" is all of them. A label is the one colored
  label a file can have, and tags are any number of free words. Give each its own word.
- **Leave the search box's words in English:** `ext:`, `tag:`, `size:`, `label:`… are what people type. Glint
  already reads them typed with a Chinese keyboard's `：` and `，`.
- **Keys keep their English names.** Glint's menus say "Ctrl" in every language, so write "Ctrl+Enter", not
  "Strg+Enter".
- **Fuzzy entries aren't used.** When you've checked one, remove its `fuzzy` mark (Poedit: "Needs work" off).
- **A few texts are fragments** ("on", "to", "By") that sit between other words. Translate them for their place,
  shown in the source file named in `#:`.
- **Counted words come in whole.** `{what}`, `{items}`, `{files}` and the like arrive already worded for their
  number ("3 Elemente", "عنصران", "3 个项目"), so build the sentence around them as they are. German can't put them
  where the noun would change its case, as after "von" ("von 3 Elementen"): put them after a colon ("Kopieren
  rückgängig gemacht: {what}"), or use "für". Arabic can't put them right after a noun or a preposition, where two
  would need the genitive ("عنصرين"): name what's counted and give the count in brackets ("علامات العناصر
  ({what})"), or make the count the subject of a passive verb ("نُقل {what} إلى «{dest}»"). Russian nouns change
  their case too, so its sentences put the counted words, and names such as `{folder}`, after a colon
  ("Перемещено: {what}").
- **Arabic and Hebrew menu paths step with "←"** ("الإعدادات ← الأدوات", "הגדרות ← כלים"): between words read from the
  right, "→" points back to where the path starts.
- **An Arabic or Hebrew text may begin with a Latin word or a name** ("Glint متوقف", "«{name}» موجود"): Glint has it
  read from the right. It also keeps a number before its unit ("16 KB"), a sign at the edge of its Latin word
  (".gitignore", "Ctrl+=") and a Hebrew prefix's hyphen beside the prefix ("ב-Glint"). Only a colon that belongs to a
  Latin word ("label:") needs your help, as it could be the sentence's: put a left-to-right mark (U+200E, which is
  never seen) after it.
- **The joins are punctuation.** "{line}, {part}", "{line} · {part}", "{line} {part}" and "{line} / {part}" set
  the parts of one line side by side. Give them your language's marks, as Arabic's "{line}، {part}". Chinese
  writes "{line}，{part}", and whole sentences follow each other with no space: "{line}{part}".

## In the code

- Every text the window shows is `t!("English text")`. Use `t!("Delete {name}?", name = file)` for a text with
  placeholders. The English is the key.
- Text written in a table and translated where it's shown (a column's label, a known folder's name) is
  `english!("…")` where it's written. The view shows it with `i18n::translate(text)`.
- Counts go through `glint_model::format::plural(n, "file")`, with the noun written as text right there. The
  extractor turns it into "{n} file" and "{n} files". A count inside a sentence, and a noun whose plural isn't
  the word and an "s", go through `plural_sentence(n, "{n} day ago", "{n} days ago", &[])` with both sentences
  written right there, so each language says the whole sentence its way ("vor 3 Tagen").
- The parts of one line are joined with `i18n::join(&parts, Separator::Dot)`, or drawn with `kit::set_apart` when
  they look different, so each language puts its own separator between them. A " · " or ", " written in the code
  stays English. A sentence with a value in it is one `t!` with a placeholder, not two texts put side by side.
  The join is glint-model's, so glint-core sets its own lines apart with `glint_model::i18n::join`.
- An accessible name made of a label and its value, "Size: 2 KB", goes through `kit::label_and_value`, so each
  language puts its own words between the two.
- `kit::isolate`, `kit::rtl_line` and `kit::ltr_unit` put direction controls around drawn text, so an Arabic line
  shows in its order. An accessible name made of that text goes through `kit::spoken`, which takes them out again.
- A line is read from the side of its first letter. `t!`, `plural_sentence` and `i18n::join` put a right-to-left mark
  before an Arabic one that begins with a Latin word (`i18n::from_its_side`), and hold a sign at the edge of a Latin
  value, as the colon of "C:" (`i18n::put`). A line made in any other way has neither, so make it with one of them.
- A comment that starts `// For translators:` just above a text goes to the translators with it. Just above a
  table, it goes with every text in the table.
- `node scripts/i18n.mjs extract --verbose` writes [`locales/glint.pot`](../locales/glint.pot), every text in the
  code, and lists the calls that translate a text from a variable. Each of those texts needs `english!` or `t!`
  where it's written. Run `node scripts/i18n.mjs update` before a release so the catalogs carry the new texts.
- `GLINT_LANGUAGE=qps-ploc` shows every text accented, a third longer and in brackets: `[Ďéĺéťé ··]`. A text that
  stays plain skips the catalog. A text that lost its `]` is cut off where a longer language would be.
- `GLINT_LANGUAGE=en` (or `zh-CN`, `de`, `ar`, `ru`, `es`, `tr`, `pl`, `pt-BR`, `he`, `vi`, `uk`) picks a language whatever
  Windows speaks, as long as none is chosen in Settings. The e2e run pins `en`, because its checks find controls by
  their English names.
- Arabic and Hebrew mirror the window: views lay out with the kit's start/end helpers and ask `i18n::is_rtl()` where
  they must. The view tests check them mirrored (`testing::set_rtl`).
- `glint_model::i18n::speaking(Language::ZhHans, || …)` runs code in another language on that thread only. Ctrl+K
  makes its commands again in English that way, so their English names find them in any language, and tests
  check a view in another language without changing the one the other tests read.

## How it works

`crates/glint-model/build.rs` compiles each `locales/<code>.po` into a table sorted by its English, so Glint reads
nothing at start, and a lookup is a binary search over static text. It leaves out an entry no one has
translated, a fuzzy one, and one it can't use. It warns about the ones it can't use, and
`every_translation_in_locales_is_used` fails on them. `crates/glint-model/src/i18n.rs` picks the language: the
one chosen in Settings, else `GLINT_LANGUAGE`, else the first of Windows' display languages that has a catalog,
and English counts as one. Chinese (Traditional), `zh-TW` and `zh-HK`, has no catalog yet, so it shows English,
not Simplified. A count's other forms are keyed `few\u{4}{n} files` in the same table, and `count_form` says which
form a number takes.

A language chosen in Settings is spoken at once. `t!` looks a text up each time a view draws, so most of Glint
follows by itself. What keeps a text from one draw to the next has to make it anew: a box's placeholder
(`kit::text_box` does that), a line kept with a key (the language is part of the key), a menu that Windows holds.
`cx.observe_global::<i18n::Spoken>` says when. `crates/glint-ui/src/language_tests.rs` changes the language of an
open window and compares it, words and places, with a window made in that language.

### Adding a language

`node scripts/i18n.mjs update fr` starts `locales/fr.po`. Then:

1. Give it a `Language` in i18n.rs: its code in `code` and `from_code`, its table in `catalog`, its byte in
   `from_byte`, its own name for itself in `own_name`, and its place in `OFFERED`, the list in Settings.
2. Add it to build.rs's `KNOWN`.
3. If it's written right to left, add it to `is_rtl`, and to build.rs's `RIGHT_TO_LEFT`. If it's written in characters
   that another language draws in its own way (Traditional Chinese, Japanese), add it to `text_locale`.
4. If its counts have more forms than one and other (Polish, Czech…), add them:
   - its rules in `count_form`;
   - its forms in `COUNT_FORMS` in scripts/lib/i18n.mjs, each with its note for the translators.

   CLDR's names are `zero`, `one`, `two`, `few` and `many`. 1 always has the text for 1, so `one` is only for a
   language where other numbers take that form too.
5. Add the new `Language` to the per-language layout, palette, and accessibility test lists (`crates/glint-kit/src/i18n.rs`, `crates/glint-views/src/components/` under `copy_queue`, `menus/view/fit.rs`, `palette`, `preview`, `status_bar`, `crates/glint-views/src/dialogs/password.rs`, and `crates/glint-ui/src/a11y_tests.rs`).
