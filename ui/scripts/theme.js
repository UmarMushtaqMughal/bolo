/** Light or dark, as set in the interface part of the settings. */
export function dress({ theme }) {
  if (theme === "system") {
    delete document.documentElement.dataset.theme;
  } else {
    document.documentElement.dataset.theme = theme;
  }
}
