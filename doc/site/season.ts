// The season's decorations show from December 1 to January 6, by the visitor's own date.
export function isChristmas(date: Date = new Date()): boolean {
  const month = date.getMonth();
  return month === 11 || (month === 0 && date.getDate() <= 6);
}
