\version "2.26.0"

\header {
  title = "Five-Finger Study"
  subtitle = "Contrary motion, C major"
  composer = "Synthetic example"
  tagline = ##f
}

upper = \relative c' {
  \clef treble
  \key c \major
  \time 2/4
  \tempo 4 = 60
  c16-1\mf d-2 e-3 f-4 g-5 f-4 e-3 d-2 |
  c4-1 r4 |
  c16-1 d-2 e-3 f-4 g8-5 f16-4 e-3 |
  d8-2 c-1 r4 |
}

lower = \relative c {
  \clef bass
  \key c \major
  \time 2/4
  c16-5 b-4 a-3 g-2 f-1 g-2 a-3 b-4 |
  c4-5 r4 |
  c16-5 b-4 a-3 g-2 f8-1 g16-2 a-3 |
  b8-4 c-5 r4 |
}

\score {
  \new PianoStaff <<
    \new Staff = "upper" \upper
    \new Staff = "lower" \lower
  >>
  \layout { }
  \midi { }
}
