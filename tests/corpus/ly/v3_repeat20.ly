\version "2.24.0"
\language "english"

#(set-global-staff-size 20.07501265)
\header {
  title = \markup { \fontsize #24.00000 "repeat20" }
  subtitle = "DS al Coda followed by DS1 al Fine"
  composer = \markup { \fontsize #12.00000 "" }
  poet = \markup { \fontsize #12.00000 "" }
  scoretkTitleFontSize = "24.00000"
  scoretkComposerFontSize = "12.00000"
  scoretkLyricistFontSize = "12.00000"
  subsubtitle = "repeat20"
  instrument = "DS al Coda followed by DS1 al Fine"
  scoretkCreditA = "repeat20"
  scoretkCreditB = "DS al Coda followed by DS1 al Fine"
  scoretkTboxA = "0|1,2,3   1   4,5,6,7,8   5,6"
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
  \tempo 4 = 400 \mark \markup { "segno" }
  c1 ^\markup { "1,2,3   1   4,5,6,7,8   5,6" } ^\markup { "To Coda" } |
  d1 |
  \mark \markup { "D.S. al Coda" } e1 |
  \mark \markup { "coda" } f1 |
  \break
  \mark \markup { "segno1" } g1 |
  \mark \markup { "Fine" } a1 |
  b1 |
  \mark \markup { "D.S.1 al Fine" } c'1 \bar "|."
}

\score {
  <<
    \new Staff = "staffOne" \with { instrumentName = "Piano" shortInstrumentName = "Pno." midiInstrument = "acoustic grand" } <<
      \new Voice = "staffOneVoiceOne" { \staffOneVoiceOne }
    >>
  >>
  \layout { }
}
