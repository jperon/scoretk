\version "2.24.0"
\language "english"

#(set-global-staff-size 20.07501265)
\header {
  title = \markup { \bold \fontsize #24.00000 "Instrument Change" }
  workTitle = "Instrument Change"
  composer = \markup { \fontsize #12.00000 "" }
  poet = \markup { \fontsize #12.00000 "" }
  scoretkTitleFontSize = "24.00000"
  scoretkComposerFontSize = "12.00000"
  scoretkLyricistFontSize = "12.00000"
  subsubtitle = "Instrument Change"
  scoretkCreditA = "Instrument Change"
}

\paper {
  paper-width = 210.05800\mm
  paper-height = 296.92600\mm
  left-margin = 10.00000\mm
  right-margin = 10.00000\mm
  top-margin = 10.00000\mm
  bottom-margin = 20.00000\mm
}

staffOneVoiceOne = \fixed c' {
  \clef treble \numericTimeSignature \time 4/4
  c'2 c'2 |
  c'2 ^\markup { "Instrument" } c'2 |
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 \bar "|."
}

staffTwoVoiceOne = \fixed c' {
  \clef treble \numericTimeSignature \time 4/4
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 |
  c'2 c'2 \bar "|."
}

\score {
  <<
    \new Staff = "staffOne" \with { instrumentName = "Flute" shortInstrumentName = "Fl." midiInstrument = "flute" } <<
      \new Voice = "staffOneVoiceOne" { \staffOneVoiceOne }
    >>
    \new Staff = "staffTwo" \with { instrumentName = "Oboe" shortInstrumentName = "Ob." midiInstrument = "oboe" } <<
      \new Voice = "staffTwoVoiceOne" { \staffTwoVoiceOne }
    >>
  >>
  \layout { }
}
