/** Words of the settings of cameras. */

export const SETTINGS = {
  loadFailed: 'These settings could not be read',
  names: 'Names',
  namesHelp: 'For cameras that come without one.',
  pattern: 'Name pattern',
  patternHelp: '{building}, {looks_at} and {number} are filled in; {number:2} writes 03. Where one of them is not known, no name is made up.',
  example: (name: string) => `For example: ${name}`,
};
