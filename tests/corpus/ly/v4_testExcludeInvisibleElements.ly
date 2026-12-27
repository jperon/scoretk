\version "2.24.0"
\language "english"

\header {
  title = \markup { \bold "Invisible elements test" }
  workTitle = "Invisible elements test"
  subsubtitle = "Invisible elements test"
  scoretkCreditA = "Invisible elements test"
}

\paper {
  paper-width = 210.05800\mm
  paper-height = 296.92600\mm
  left-margin = 15.00000\mm
  right-margin = 15.00000\mm
  top-margin = 15.00000\mm
  bottom-margin = 15.00000\mm
}

staffOneVoiceOne = \fixed c' {
  \clef treble \numericTimeSignature \time 4/4
  c4 \fermata c4 \fermata d4-. d4 |
  c4 ^\markup { "Visible text" } c4 c4 c4 |
  \tempo 4 = 80 d4 d4 d4 d4 |
  c4\reverseturn c4\turn c4 c4 |
  \break
  \set Staff.midiMinimumVolume = #0.385827
  \set Staff.midiMaximumVolume = #0.385827 e4 _\p \< e4 e4
  \set Staff.midiMinimumVolume = #0.755906
  \set Staff.midiMaximumVolume = #0.755906 e4 _\f \! |
  e4 \< e4 e4 e4 \! |
  c4 \sustainOn \=5( d4 e4 f4 \=5) |
  c4 \sustainOff \sustainOn \=6( d4 e4 f4 \=6) |
  \ottava 1 f'4 \sustainOff f'4 f'4 f'4 |
  \ottava 0 \once \override OttavaBracket.transparent = ##t \ottava 1 f'4 f'4
  f'4 f'4 |
  \break
  \ottava 0 c4 \glissando a4 c4 \glissando a4 |
  <c e g>4\arpeggio <c e g>4\arpeggio r4 a4~-4 |
  a4 r4 r4 a4~ |
  a4 r4 r4 a4~-4 |
  a4 r4 r2 |
  \break
  \key e \major \time 3/4
  R2. |
  \key af \major \time 4/4
  \once \override Rest.transparent = ##t R1 \bar "|."
}

\score {
  <<
    \new Staff = "staffOne" \with { instrumentName = "Piano" shortInstrumentName = "Pno." midiInstrument = "acoustic grand" } <<
      \new Voice = "staffOneVoiceOne" { \staffOneVoiceOne }
    >>
  >>
  \layout { }
}
