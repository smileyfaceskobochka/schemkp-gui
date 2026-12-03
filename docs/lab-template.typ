// Шаблон отчёта по лабораторной работе (Typst 0.13+).
//
// Оформление взято из labs/style/lab-style.typ.
//
// Использование:
//   #import "/labs/style/lab-template.typ": lab, tabcap
//   #show: lab.with(
//     student: "Иванов И. И.",
//     checker: "Петров П. П.",
//     role: "преподаватель",
//     subject: "Операционные системы",
//     theme: "Название работы",
//     num: 1,
//   )
//   = Введение
//   ...
//
// Несколько исполнителей передаются массивом:
//   student: ("Иванов И. И.", "Петров П. П.")
//
// Подпись таблицы:
//   #tabcap(1, [Название таблицы])
//   #table(...)

// --- константы оформления --------------------------------------------------

#let serif = "Liberation Serif"
#let mono = "DejaVu Sans Mono"
#let blue = rgb("#0000ff")
#let red = rgb("#c00000")
#let ph(x) = text(fill: red, x)

#let red-line = 1.25cm
#let page-margin = (top: 20mm, bottom: 20mm, left: 30mm, right: 15mm)

// Номер группы — фиксированный, а не вычисляемый из текущей даты:
// группа не меняется при переходе на следующий курс.
#let default-group = "ИВТб-3301-05-00"

// --- вспомогательные элементы ---------------------------------------------

#let underline(width: 30mm) = box(
  width: width,
  height: 0.4pt,
  fill: luma(0),
  inset: 0pt,
)

// Поле подписи: таблица из двух колонок.
// Слева — линия для подписи и «(подпись)», справа — Ф.И.О.
#let sigfield(name) = grid(
  columns: (30mm, 1fr),
  column-gutter: 2mm,
  row-gutter: 5pt,
  align: (center + horizon, left + horizon),
  box(width: 100%, height: 0.5pt, fill: luma(0), inset: 0pt),
  [/#name/],
  text(size: 8pt)[(подпись)],
  [],
)

// Подпись таблицы: «Таблица N — ...» над таблицей.
#let tabcap(number, body) = block(
  above: 0.9em,
  below: 0.35em,
  width: 100%,
  sticky: true,
)[
  #set text(size: 12pt)
  *Таблица #number* --- #body
]

// --- заголовки -------------------------------------------------------------

#let heading-typography(it) = block(
  above: 1.5em,
  below: 1em,
  sticky: true,
)[
  #set text(weight: "bold", size: 14pt)
  #pad(left: red-line, it)
]

// --- подписи к рисункам ----------------------------------------------------

// Подпись рисунка: «Рисунок N — ...» по центру, без абзацного отступа (ГОСТ 7.32).
#let figure-caption(it) = block(
  above: 0.3em,
  below: 0.9em,
  width: 100%,
  sticky: true,
)[
  #v(0.35em)
  #set text(size: 12pt)
  #set par(first-line-indent: 0pt)
  #align(center)[*Рисунок #counter(figure).get().first()* --- #it.body]
]

// --- сам шаблон ------------------------------------------------------------

#let lab(
  student: none,
  checker: none,
  role: "преподаватель",
  subject: ph("Название дисциплины"),
  theme: none,
  num: ph("N"),
  group: default-group,
  year: datetime.today().year(),
  city: "Киров",
  body,
) = {
  let students = if student == none {
    (ph("Фамилия И.О."),)
  } else if type(student) == array {
    student
  } else {
    (student,)
  }
  let performer = if students.len() > 1 {
    "Выполнили студенты"
  } else {
    "Выполнил студент"
  }

  // Строки таблицы подписей: слева подпись, справа поле для ФИО.
  let sig-rows = ()
  for (i, s) in students.enumerate() {
    sig-rows.push(if i == 0 { [#performer гр. #group] } else { [] })
    sig-rows.push([])
    sig-rows.push(sigfield(s))
  }
  sig-rows.push([Проверил #role])
  sig-rows.push([])
  sig-rows.push(sigfield(if checker == none { ph("Фамилия И.О.") } else { checker }))
  sig-rows.push([Работа защищена])
  sig-rows.push([])
  sig-rows.push([«#underline(width: 5mm) / #underline(width: 30mm)» #year г.])

  set document(
    title: "Отчёт по лабораторной работе",
    author: if type(student) == str { student } else { "" },
  )

  // --- титульный лист ------------------------------------------------------
  // Отдельный `page` изолирует поля и отключает нумерацию только на титуле.
  page(
    paper: "a4",
    margin: page-margin,
    numbering: none,
    header: none,
    footer: none,
  )[
    #set text(font: serif, size: 12pt, lang: "ru", hyphenate: false)

    #align(center)[
      #text(weight: "bold")[
        МИНИСТЕРСТВО НАУКИ И ВЫСШЕГО ОБРАЗОВАНИЯ \
        РОССИЙСКОЙ ФЕДЕРАЦИИ
      ]
      #v(1em)
      ФЕДЕРАЛЬНОЕ ГОСУДАРСТВЕННОЕ БЮДЖЕТНОЕ ОБРАЗОВАТЕЛЬНОЕ УЧРЕЖДЕНИЕ
      ВЫСШЕГО ОБРАЗОВАНИЯ \
      «ВЯТСКИЙ ГОСУДАРСТВЕННЫЙ УНИВЕРСИТЕТ»
      #v(1em)
      Институт математики и информационных систем \
      #v(1em)
      Факультет автоматики и вычислительной техники \
      #v(1em)
      Кафедра электронных вычислительных машин
    ]

    #v(10mm)

    #align(right)[
      #text(size: 10pt)[
        Дата сдачи на проверку: \
        «#underline(width: 5mm) / #underline(width: 20mm)» #year г. \
        Проверено: \
        «#underline(width: 5mm) / #underline(width: 20mm)» #year г.
      ]
    ]

    #v(1fr)

    #align(center)[
      #text(size: 14pt)[
        Отчёт по программному обеспечению \
        по дисциплине \
        «#subject» \
        #if theme != none [
          #v(0.5em)
          #text(weight: "bold")[#theme]
        ]
      ]
    ]

    #v(20mm)

    #grid(
      columns: (1fr, 8mm, 70mm),
      row-gutter: 7mm,
      align: (left + top, center + top, left + top),
      ..sig-rows,
    )

    #v(1fr)

    #align(center)[#city \ #year]
  ]

  // --- основной текст ------------------------------------------------------
  // Нумерация сквозная: титульный лист считается страницей 1, но не нумеруется.
  set page(
    paper: "a4",
    margin: page-margin,
    numbering: "1",
    number-align: center,
  )
  set text(font: serif, size: 14pt, lang: "ru")
  // ГОСТ: интервал 1,5 (21 pt при кегле 14 pt) и между строками, и между
  // абзацами; дополнительного интервала между абзацами нет — абзацы
  // разделяются только красной строкой.
  set par(
    first-line-indent: (amount: red-line, all: true),
    justify: true,
    spacing: 0.85em,
    leading: 0.85em,
  )

  // Заголовки: все уровни одинакового кегля, полужирные.
  show heading.where(level: 1): heading-typography
  show heading.where(level: 2): heading-typography
  show heading.where(level: 3): heading-typography

  // Подписи к рисункам: «Рисунок N — ...», по центру.
  show figure.caption: figure-caption

  // Блоки кода.
  show raw: set text(font: mono, size: 10pt)
  show raw.where(block: true): it => block(
    width: 100%,
    fill: luma(245),
    inset: 8pt,
    radius: 3pt,
    above: 0.7em,
    below: 0.7em,
    it,
  )

  // Ссылки.
  show link: set text(fill: blue)

  // Списки: маркер «--» и нумерация «1.».
  // ГОСТ: пункты без дополнительного интервала, с абзацным отступом.
  set list(indent: red-line, marker: [--], spacing: 0.85em, body-indent: 0.6em)
  set enum(indent: red-line, numbering: "1.", spacing: 0.85em, body-indent: 0.6em)

  // Выключные формулы.
  show math.equation.where(block: true): set block(above: 0.9em, below: 0.9em)

  // Таблицы.
  set table(
    stroke: 0.4pt + luma(120),
    inset: 5pt,
    align: center + horizon,
  )

  body
}
