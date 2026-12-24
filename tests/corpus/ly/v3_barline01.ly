\version "2.24.0"
\language "english"

#(set-global-staff-size 20.07501265)
\header {
  title = \markup { \fontsize #24.00000 "" }
  composer = \markup { \fontsize #12.00000 "" }
  poet = \markup { \fontsize #12.00000 "" }
  scoretkTitleFontSize = "24.00000"
  scoretkComposerFontSize = "12.00000"
  scoretkLyricistFontSize = "12.00000"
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
  c'1 |
  d'1 |
  \break
  R1 |
  R1 |
  \break
  e'1 |
  f'1 |
  \break
  e'1 |
  f'1 \bar "|."
  \break
}

staffTwoVoiceOne = \fixed c' {
  \clef treble \numericTimeSignature \time 4/4
  e'1 |
  f'1 |
  \break
  e'1 |
  f'1 |
  \break
  R1 |
  R1 |
  \break
  c'1 |
  c'1 \bar "|."
  \break
}

staffThreeVoiceOne = \fixed c' {
  \clef treble \numericTimeSignature \time 4/4
  c'1 |
  d'1 |
  \break
  e'1 |
  f'1 |
  \break
  e'1 |
  d'1 |
  \break
  R1 |
  R1 \bar "|."
  \break
}

\score {
  <<
    \new Staff = "staffOne" \with { instrumentName = "Flute 1" shortInstrumentName = "Fl. 1" midiInstrument = "flute" } <<
      \new Voice = "staffOneVoiceOne" { \staffOneVoiceOne }
    >>
    \new Staff = "staffTwo" \with { instrumentName = "Flute 2" shortInstrumentName = "Fl. 2" midiInstrument = "flute" } <<
      \new Voice = "staffTwoVoiceOne" { \staffTwoVoiceOne }
    >>
    \new Staff = "staffThree" \with { instrumentName = "Flute 3" shortInstrumentName = "Fl. 3" midiInstrument = "flute" } <<
      \new Voice = "staffThreeVoiceOne" { \staffThreeVoiceOne }
    >>
  >>
  \layout { }
}
