// A killed full-screen program leaves xterm in the alternate screen, with no scrollback and the wheel sent as arrow keys.
export const PROGRAM_MODES_OFF =
  "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?1016l\x1b[?1004l\x1b[?2004l\x1b[?1l" +
  // xterm saves a cursor per screen and `?1049l` restores one even on the normal screen, so ESC 7 saves where it is.
  "\x1b7\x1b[?1049l\x1b[?25h\x1b[0m";
